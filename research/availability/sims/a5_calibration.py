"""A5. End to end: learn from 14 days of observation, choose holders for a target, then measure what really happens
over the next 30 days without repair (so the prediction itself is tested).

Hypotheses:
  H1 Predictions from a weekday/weekend hour-of-day profile, a departure rate and a loss rate are calibrated: the
     average predicted availability of chosen sets matches the realized average.
  H2 Choosing to the point estimate meets the target only about half the time (by construction); choosing to the 10 %
     posterior quantile ("90 % confidence") meets it in about 90 % of items, for a modest extra cost.
  H3 Ignoring departures and averaging first (the naive method) misses targets badly.
Uncertainty is modelled simply: per peer, a Beta posterior on its overall availability with an effective sample size of
(observed time / its mean on-off cycle), applied as a logit shift to its whole profile; departure and loss rates are
treated as known population rates (they would be learned from many peers over time).
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import fleet, presence as pr, holders as sel, stats

DAY = fleet.SLOTS_PER_DAY
HIST_DAYS, HORIZON_DAYS = 14, 30
PRICE = {"phone": 1.0, "desktop": 3.0, "server": 10.0}

def logit(x):
    x = np.clip(x, 1e-6, 1 - 1e-6); return np.log(x / (1 - x))

def setup(seed, n=300):
    f = fleet.Fleet(n, seed)
    total = (HIST_DAYS + HORIZON_DAYS) * DAY
    pres, depart = f.simulate(total, seed + 1)
    hist, fut = pres[:, :HIST_DAYS * DAY], pres[:, HIST_DAYS * DAY:]
    seen = fleet.observer_downtime(HIST_DAYS * DAY, seed + 2)
    rng = np.random.default_rng(seed + 3)
    cost = np.array([PRICE[f.kind_names[k]] for k in f.kind]) * np.exp(rng.normal(0, 0.3, n))
    # Estimates from history only.
    hours = HORIZON_DAYS * 24
    start_hour = HIST_DAYS * 24
    prof168 = pr.day_type(hist, seen, 0)                      # (n, 168) weekday/weekend x hour profile
    how = (start_hour + np.arange(hours)) % 168
    p_hour = prof168[:, how]                                   # (n, horizon hours)
    # Effective sample size: observed slots / mean cycle (slots); cycle = 1 / (lam_on + lam_off) * 2 roughly.
    rate = pr.cycle_rate(hist, seen)
    n_eff = np.maximum(seen.sum() * rate / 2, 1.0)
    mean_avail = (hist * seen).sum(1) / seen.sum()
    # Membership now: absent for d slots at the end of history -> P(still a member).
    last_on = np.array([np.max(np.where(hist[i] == 1)[0]) if hist[i].any() else -1 for i in range(n)])
    absent_days = (HIST_DAYS * DAY - 1 - last_on) / DAY
    life = np.array([fleet.KINDS[f.kind_names[k]]["life_days"] for k in f.kind])  # population rates by kind
    loss = np.array([fleet.KINDS[f.kind_names[k]]["loss_per_day"] for k in f.kind])
    # Gap survival from history: fraction of offline gaps longer than d (population), mixed with departure.
    gaps = []
    for i in range(n):
        x = np.diff(np.concatenate([[1], hist[i], [1]]).astype(int))
        starts, ends = np.where(x == -1)[0], np.where(x == 1)[0]
        gaps += list((ends - starts)[: len(ends)] / DAY)
    gaps = np.sort(np.array(gaps))
    def gap_survival(d):
        return max((gaps > d).mean(), 1e-6)
    p_dep = 1 - np.exp(-absent_days / life)
    s_gap = np.array([gap_survival(d) for d in absent_days])
    member_now = s_gap * (1 - p_dep) / (s_gap * (1 - p_dep) + p_dep)
    t_days = (np.arange(hours) + 0.5) / 24
    keep = member_now[:, None] * np.exp(-t_days[None, :] / life[:, None]) * np.exp(-t_days[None, :] * loss[:, None])
    return dict(f=f, fut=fut, depart=depart, cost=cost, p_hour=p_hour, keep=keep, n_eff=n_eff,
                mean_avail=mean_avail, prof_mean=prof168.mean(1), rng=rng, loss=loss, life=life)

def samples(env, idx, M=200, seed=0):
    """Posterior samples of hourly availability (M, len(idx), hours)."""
    rng = np.random.default_rng(seed)
    m = np.clip(env["mean_avail"][idx], 1e-3, 1 - 1e-3); ne = env["n_eff"][idx]
    draw = rng.beta(m * ne + 0.5, (1 - m) * ne + 0.5, size=(M, len(idx)))
    shift = logit(draw) - logit(m)[None, :]
    base = logit(env["p_hour"][idx])[None, :, :] + shift[:, :, None]
    return 1 / (1 + np.exp(-base)) * env["keep"][idx][None, :, :]

def realized(env, S, rng):
    """Fraction of horizon slots with at least one holder online, a member, and still holding the copy."""
    fut = env["fut"][S]
    slots = fut.shape[1]
    lost_at = rng.exponential(1 / env["loss"][S]) * DAY
    alive = np.arange(slots)[None, :] < lost_at[:, None]
    return float(((fut * alive).sum(0) >= 1).mean())

def choose(env, idx, target, method, conf=0.9):
    cost = env["cost"][idx]
    if method == "naive":
        p = np.repeat(env["mean_avail"][idx][:, None], 2, axis=1)   # average first, no departures or loss
        S = sel.improve(p, cost, sel.greedy(p, cost, target), target)
        return S, None
    p = env["p_hour"][idx] * env["keep"][idx]
    S = sel.improve(p, cost, sel.greedy(p, cost, target), target)
    if S is None:
        return None, None
    if method == "point":
        return S, sel.availability(p, S)
    smp = samples(env, idx, seed=int(idx[0]))
    def q(S):
        per = 1 - np.prod(1 - smp[:, S, :], axis=1)      # (M, hours)
        return float(np.quantile(per.mean(1), 1 - conf))
    while q(S) < target:
        rest = [i for i in range(len(idx)) if i not in S]
        if not rest or len(S) >= 40:
            return None, None
        gains = [(q(S + [i]) - q(S)) / cost[i] for i in rest]
        S = S + [rest[int(np.argmax(gains))]]
    return S, sel.availability(p, S)

def run(seeds=(1, 2, 3), items=80, pool=60):
    rows = []
    for target in (0.9, 0.99):
        res = {m: {"real": [], "pred": [], "cost": [], "n": [], "fail": 0} for m in ("naive", "point", "90 % confidence")}
        for seed in seeds:
            env = setup(500 + seed)
            rng = np.random.default_rng(seed)
            for it in range(items):
                idx = rng.choice(env["f"].n, size=pool, replace=False)
                for m in res:
                    S, pred = choose(env, idx, target, "conf" if m.startswith("90") else m)
                    if S is None:
                        res[m]["fail"] += 1; continue
                    real = realized(env, idx[S], np.random.default_rng(seed * 1000 + it))
                    res[m]["real"].append(real); res[m]["pred"].append(pred if pred is not None else target)
                    res[m]["cost"].append(env["cost"][idx[S]].sum()); res[m]["n"].append(len(S))
        for m, r in res.items():
            real = np.array(r["real"])
            rows.append([target, m, f"{np.mean(r['pred']):.4f}", f"{real.mean():.4f}", f"{(real >= target).mean():.0%}",
                         f"{np.mean(r['n']):.1f}", f"{np.mean(r['cost']):.1f}", r["fail"]])
    return rows

if __name__ == "__main__":
    head = ["target", "method", "mean predicted", "mean realized", "items meeting target", "holders", "cost", "infeasible"]
    out = ["# A5. Calibration of predictions and confidence", "", __doc__.strip(), "",
           "## Mixed fleet with departures and data loss; 3 seeds × 80 items, 60 random candidates each", "",
           stats.table(head, run()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "a5_calibration.md").write_text(text + "\n")
    print(text)
