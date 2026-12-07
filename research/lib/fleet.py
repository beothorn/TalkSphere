"""Synthetic peer fleets for the research simulations.

Time runs in 5-minute slots (12 per hour, 288 per day). A peer is online or offline in each slot. The generator is a
two-state chain whose rates follow each peer's local daily routine and whose online sessions have a decreasing hazard
(long sessions tend to continue, as measured in real P2P networks). Peers can leave for good and lose stored data.
Everything is seeded, so every table in the reports can be regenerated exactly.

This is a model, not a measurement of real people: the reports state which conclusions depend on it.
"""
import numpy as np

SLOTS_PER_HOUR = 12
SLOTS_PER_DAY = 24 * SLOTS_PER_HOUR
SLOT_SECONDS = 300
HOURS_PER_WEEK = 168

# Each kind: (share of fleet, online target by local hour (weekday), (weekend), mean cycle length in hours,
#             mean lifetime in days, data loss per day)
def _profile(active_hours, active, idle):
    p = np.full(24, idle)
    for h in active_hours:
        p[h % 24] = active
    return p

KINDS = {
    # A phone reachable while the app runs: online a lot in the waking day, little at night, short sessions.
    "phone": dict(share=0.60, weekday=_profile(range(7, 24), 0.55, 0.08), weekend=_profile(range(9, 25), 0.55, 0.10),
                  cycle_h=1.5, life_days=90, loss_per_day=0.005),
    # A desktop or laptop: on in working hours, sometimes in the evening, rarely at night or weekends.
    "desktop": dict(share=0.25, weekday=_profile(range(9, 18), 0.85, 0.06) + _profile(range(18, 23), 0.30, 0.0) * 1.0,
                    weekend=_profile(range(10, 22), 0.25, 0.05), cycle_h=4.0, life_days=200, loss_per_day=0.002),
    # A small server: almost always on, rare outages of a few hours.
    "server": dict(share=0.15, weekday=np.full(24, 0.985), weekend=np.full(24, 0.985), cycle_h=72.0,
                   life_days=1000, loss_per_day=0.0005),
}
TIMEZONES = np.array([-8, -5, -3, 0, 1, 2, 3, 5, 8, 9])


class Fleet:
    """Per-peer parameters; `simulate` produces presence over a time range."""

    def __init__(self, n, seed, kinds=None, departures=True, heterogeneity=0.6, households=0.0, timezones=None):
        rng = np.random.default_rng(seed)
        names = list(KINDS) if kinds is None else list(kinds)
        shares = np.array([KINDS[k]["share"] for k in names], dtype=float)
        self.n = n
        self.kind = rng.choice(len(names), size=n, p=shares / shares.sum())
        self.kind_names = names
        self.tz = rng.choice(TIMEZONES if timezones is None else np.array(timezones), size=n)
        noise = rng.normal(0, heterogeneity, size=n)  # per-peer logit shift: some people are online more
        # Target online probability per UTC hour-of-week.
        self.target = np.zeros((n, HOURS_PER_WEEK))
        self.cycle_slots = np.zeros(n)
        self.life_days = np.zeros(n)
        self.loss_per_day = np.zeros(n)
        for i in range(n):
            k = KINDS[names[self.kind[i]]]
            for how in range(HOURS_PER_WEEK):
                local = how + self.tz[i]
                day = (local // 24) % 7
                hour = local % 24
                base = k["weekend"][hour] if day >= 5 else k["weekday"][hour]
                base = min(max(base, 0.01), 0.995)
                logit = np.log(base / (1 - base)) + noise[i]
                self.target[i, how] = 1 / (1 + np.exp(-logit))
            self.cycle_slots[i] = k["cycle_h"] * SLOTS_PER_HOUR * np.exp(rng.normal(0, 0.3))
            self.life_days[i] = k["life_days"] if departures else 1e12
            self.loss_per_day[i] = k["loss_per_day"]
        # Households: pairs of peers behind one router that also suffer shared outages (correlated failures).
        self.household = -np.ones(n, dtype=int)
        pairs = int(households * n / 2)
        idx = rng.permutation(n)[: 2 * pairs]
        for h in range(pairs):
            self.household[idx[2 * h]] = h
            self.household[idx[2 * h + 1]] = h
        self.households = pairs
        self.seed = seed

    def simulate(self, slots, seed, start_slot=0, depart_at=None):
        """Return (presence uint8 (n, slots), departed_at slot index or inf). Peers start in their stationary state."""
        rng = np.random.default_rng(seed)
        n = self.n
        if depart_at is None:
            depart_at = start_slot + rng.exponential(self.life_days * SLOTS_PER_DAY)
        how = ((start_slot + np.arange(slots)) // SLOTS_PER_HOUR) % HOURS_PER_WEEK
        state = (rng.random(n) < self.target[:, how[0]]).astype(np.uint8)
        age = rng.integers(0, 24, size=n).astype(float)
        out = np.zeros((n, slots), dtype=np.uint8)
        # Shared household outages: each household is cut off ~once a week for ~3 hours.
        hh_down = np.zeros(max(self.households, 1), dtype=int)
        for t in range(slots):
            pi = self.target[:, how[t]]
            mean_on = np.maximum(pi * self.cycle_slots, 1.0)
            mean_off = np.maximum((1 - pi) * self.cycle_slots, 1.0)
            # Decreasing hazard of ending a session (Weibull-like shape ~0.6), normalized to keep the target roughly.
            aging = np.clip(((age + 1) / 6.0) ** -0.4, 0.35, 2.5)
            leave = 1 - np.exp(-aging / mean_on)
            come = 1 - np.exp(-1 / mean_off)
            r = rng.random(n)
            new = np.where(state == 1, (r >= leave), (r < come)).astype(np.uint8)
            age = np.where(new == state, age + 1, 0)
            state = new
            if self.households:
                start = rng.random(self.households) < 1 / (7 * SLOTS_PER_DAY)
                hh_down = np.where(start, 36, np.maximum(hh_down - 1, 0))
                cut = (self.household >= 0) & (hh_down[np.maximum(self.household, 0)] > 0)
                state = np.where(cut, 0, state).astype(np.uint8)
            gone = (start_slot + t) >= depart_at
            out[:, t] = np.where(gone, 0, state)
        return out, depart_at

    def oracle_profile(self, weeks=12, seed=999):
        """The true long-run availability of each peer per hour-of-week, ignoring departure, from a long run."""
        slots = weeks * HOURS_PER_WEEK * SLOTS_PER_HOUR
        pres, _ = self.simulate(slots, seed, depart_at=np.full(self.n, np.inf))
        hours = pres.reshape(self.n, weeks, HOURS_PER_WEEK, SLOTS_PER_HOUR).mean(axis=(1, 3))
        return hours


def observer_downtime(slots, seed, fraction=0.03, mean_hours=4):
    """Mask of slots when the observing node itself was not running (True = observed)."""
    rng = np.random.default_rng(seed)
    seen = np.ones(slots, dtype=bool)
    t = 0
    rate = fraction / (mean_hours * SLOTS_PER_HOUR)
    while t < slots:
        t += int(rng.exponential(1 / rate))
        length = int(rng.exponential(mean_hours * SLOTS_PER_HOUR)) + 1
        seen[t:t + length] = False
        t += length
    return seen
