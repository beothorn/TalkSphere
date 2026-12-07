"""A1. Which presence estimator predicts a peer's future online state best, and how much does each idea help?

Hypotheses:
  H1 Counting the observer's own downtime as the peer being offline biases estimates down (censoring matters).
  H2 Hour-of-day profiles beat a single overall fraction by a wide margin; hour-of-week adds a little on top.
  H2b With a few weeks of history, weekday/weekend hour-of-day (48 buckets) captures weekends at lower variance.
  H3 Shrinkage toward coarser levels matters when history is short and is harmless when it is long.
  H4 For the next hours, the current state matters; a one-parameter exponential relaxation from the current state
     to the profile is as good as a full hazard model stepped forward, at a fraction of the complexity.
Train on the first days of a fleet, predict the next 30 days slot by slot; score with Brier and log loss by lead time.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import fleet, presence as pr, stats

DAY = fleet.SLOTS_PER_DAY
WINDOWS = [("0-1 h", 0, 12), ("1-6 h", 12, 72), ("6-24 h", 72, 288), ("1-30 d", 288, 30 * DAY)]

def evaluate(history_days, seed=11, n=600):
    f = fleet.Fleet(n, seed, departures=False)
    train = history_days * DAY
    pres, _ = f.simulate(train + 30 * DAY, seed + 1)
    obs, test = pres[:, :train], pres[:, train:]
    seen = fleet.observer_downtime(train, seed + 2, fraction=0.05)
    slots = test.shape[1]
    hod = pr.hour_of_day(obs, seen, 0)
    how = pr.hour_of_week(obs, seen, 0)
    rate = pr.cycle_rate(obs, seen)
    cur = obs[:, -1].astype(float)
    hod_s = pr.expand(hod, train, slots); how_s = pr.expand(how, train, slots)
    models = {
        "overall fraction": np.repeat(pr.overall(obs, seen, 0)[:, None], slots, axis=1),
        "hour-of-day, downtime counted as offline": pr.expand(pr.naive_hour_of_day(obs, seen, 0), train, slots),
        "hour-of-day, no shrinkage": pr.expand(pr.hour_of_day(obs, seen, 0, tau=1e-9), train, slots),
        "hour-of-day": hod_s,
        "hour-of-week (shrunk to hour-of-day)": how_s,
        "hour-of-day x weekday/weekend (shrunk)": pr.expand(pr.day_type(obs, seen, 0), train, slots),
        "last state persists": np.repeat(cur[:, None], slots, axis=1),
        "hour-of-day + relaxation from current state": pr.relax(hod_s, cur, rate),
        "hour-of-week + relaxation from current state": pr.relax(how_s, cur, rate),
        "hazard chain stepped forward (hour-of-day rates)": pr.hazard_forward(obs, seen, 0, slots),
    }
    rows = []
    for name, pred in models.items():
        row = [name]
        for _, a, b in WINDOWS:
            row.append(f"{stats.brier(pred[:, a:b], test[:, a:b]):.4f}")
        row.append(f"{stats.logloss(pred[:, 288:], test[:, 288:]):.4f}")
        # Bias: mean predicted minus mean actual over the long window.
        row.append(f"{pred[:, 288:].mean() - test[:, 288:].mean():+.3f}")
        rows.append(row)
    return rows

if __name__ == "__main__":
    out = ["# A1. Presence estimators", "", __doc__.strip(), ""]
    for days in (2, 14, 42):
        out += [f"## {days} days of history, 600 peers, observer down 5 % of the time", "",
                "Brier score by lead time (lower is better), log loss for 1-30 days, and bias (predicted minus actual).", "",
                stats.table(["estimator"] + [w[0] for w in WINDOWS] + ["log loss 1-30 d", "bias"], evaluate(days)), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "a1_presence_estimators.md").write_text(text + "\n")
    print(text)
