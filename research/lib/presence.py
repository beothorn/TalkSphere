"""Presence estimators compared in availability/sims/a1. Inputs are observed presence (n, slots) with a mask of
slots when the observer itself was running. Outputs are predicted online probabilities for future slots.

All estimators count only observed slots (censoring), except `naive_hour_of_day`, which reproduces the mistake of
counting the observer's own downtime as the peer being offline.
"""
import numpy as np
from fleet import SLOTS_PER_HOUR, HOURS_PER_WEEK

def _buckets(slots, start, period_hours):
    return ((start + np.arange(slots)) // SLOTS_PER_HOUR) % period_hours

def _sums(obs, seen, start, period, weights=None):
    """Online and observed slot counts per peer and bucket of an hourly period."""
    n, slots = obs.shape
    b = _buckets(slots, start, period)
    w = np.ones(slots) if weights is None else weights
    w = w * seen
    on = np.zeros((n, period)); tot = np.zeros(period)
    for h in range(period):
        m = b == h
        on[:, h] = (obs[:, m] * w[m]).sum(axis=1)
        tot[h] = w[m].sum()
    return on, np.broadcast_to(tot, (n, period)).copy()

def decay_weights(slots, half_life_days):
    if half_life_days is None:
        return np.ones(slots)
    age = slots - 1 - np.arange(slots)
    return 0.5 ** (age / (half_life_days * 288))

def overall(obs, seen, start, prior=0.4, tau=12, weights=None):
    w = (np.ones(obs.shape[1]) if weights is None else weights) * seen
    on = (obs * w).sum(axis=1); tot = w.sum()
    return (on + prior * tau) / (tot + tau)

def hour_of_day(obs, seen, start, tau=12, weights=None, prior=0.4):
    on, tot = _sums(obs, seen, start, 24, weights)
    base = overall(obs, seen, start, prior, weights=weights)[:, None]
    return (on + base * tau) / (tot + tau)

def hour_of_week(obs, seen, start, tau_day=12, tau_week=24, weights=None, prior=0.4):
    on, tot = _sums(obs, seen, start, HOURS_PER_WEEK, weights)
    hod = hour_of_day(obs, seen, start, tau_day, weights, prior)
    parent = hod[:, np.arange(HOURS_PER_WEEK) % 24]
    return (on + parent * tau_week) / (tot + tau_week)

def naive_hour_of_day(obs, seen, start):
    # The censoring mistake: unobserved slots count as offline.
    return hour_of_day(obs * seen, np.ones_like(seen), start)

def expand(profile, start, slots):
    """Per-slot predictions from an hourly profile (24 or 168 buckets)."""
    period = profile.shape[1]
    return profile[:, _buckets(slots, start, period)]

def cycle_rate(obs, seen):
    """Rate (per slot) at which a peer returns to its average: λ_on + λ_off from transitions and exposure."""
    a, b = obs[:, :-1], obs[:, 1:]
    both = seen[:-1] & seen[1:]
    off_events = ((a == 1) & (b == 0) & both).sum(axis=1)
    on_events = ((a == 0) & (b == 1) & both).sum(axis=1)
    on_time = ((a == 1) & both).sum(axis=1)
    off_time = ((a == 0) & both).sum(axis=1)
    lam_off = (off_events + 1) / (on_time + 12)
    lam_on = (on_events + 1) / (off_time + 12)
    return lam_on + lam_off

def relax(profile_slots, current, rate):
    """Blend the current state into the profile with exponential relaxation: p(t) = π(t) + (s0 - π(t)) e^{-rate t}."""
    t = np.arange(1, profile_slots.shape[1] + 1)
    decay = np.exp(-rate[:, None] * t[None, :])
    return profile_slots + (current[:, None] - profile_slots) * decay

def hazard_forward(obs, seen, start, slots, tau=12):
    """Two-state chain with hour-of-day rates (Gamma posterior means shrunk to the peer's overall rates), stepped
    forward from the current state. The 'full' model of the plan without session-age effects."""
    n = obs.shape[0]
    a, b = obs[:, :-1], obs[:, 1:]
    both = seen[:-1] & seen[1:]
    hours = _buckets(obs.shape[1] - 1, start, 24)
    def rates(src, dst):
        ev = np.zeros((n, 24)); ex = np.zeros((n, 24))
        for h in range(24):
            m = (hours == h) & both
            ev[:, h] = ((a[:, m] == src) & (b[:, m] == dst)).sum(axis=1)
            ex[:, h] = (a[:, m] == src).sum(axis=1)
        overall_rate = (ev.sum(1) + 1) / (ex.sum(1) + 12)
        return (ev + overall_rate[:, None] * tau) / (ex + tau)
    lam_off, lam_on = rates(1, 0), rates(0, 1)
    p = obs[:, -1].astype(float)
    out = np.zeros((n, slots))
    fut = _buckets(slots, start + obs.shape[1], 24)
    for t in range(slots):
        h = fut[t]
        leave = 1 - np.exp(-lam_off[:, h]); come = 1 - np.exp(-lam_on[:, h])
        p = p * (1 - leave) + (1 - p) * come
        out[:, t] = p
    return out

def day_type(obs, seen, start, tau=24, weights=None, prior=0.4):
    """48 buckets: hour of day separately for weekdays and weekends (UTC days 5 and 6), shrunk to hour-of-day.
    Returned as a 168-bucket profile for expansion."""
    on, tot = _sums(obs, seen, start, HOURS_PER_WEEK, weights)
    hod = hour_of_day(obs, seen, start, 12, weights, prior)
    week = np.arange(HOURS_PER_WEEK)
    kind = (week // 24 >= 5).astype(int) * 24 + week % 24
    on48 = np.zeros((obs.shape[0], 48)); tot48 = np.zeros((obs.shape[0], 48))
    for b in range(48):
        on48[:, b] = on[:, kind == b].sum(1); tot48[:, b] = tot[:, kind == b].sum(1)
    parent = hod[:, np.arange(48) % 24]
    p48 = (on48 + parent * tau) / (tot48 + tau)
    return p48[:, kind]
