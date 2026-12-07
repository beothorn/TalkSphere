"""T1. How should a peer's record be turned into a score used to choose whom to rely on?

200 peers: 85 % good (keep data in 97-99.9 % of checks), 15 % bad (50-90 %). Each has a history of 0-200 checks
(log-uniform, so many newcomers). We pick the 20 best-scored peers and look at how many bad ones slip in and the mean
true failure rate of the chosen.
Scores:
  fixed steps (current)   +0.05 per pass, -0.25 per fail, from 0, capped at 1 (TalkSphere's step policy shape)
  success ratio           passes / checks (0 for no history)
  Beta mean               (passes + 1) / (checks + 2)
  Wilson lower bound      95 % one-sided
  Beta 5 % quantile       Jeffreys prior, the plan's choice
  Beta 5 % quantile + population prior  prior fitted to the population (strength 20), the plan's full choice
Hypotheses:
  H1 Point estimates (ratio, Beta mean) pick lucky newcomers with 1-3 passes and let bad peers in.
  H2 Lower bounds (Wilson, Beta quantile) almost never pick bad peers and are equivalent to each other.
  H3 Fixed steps reward volume, not reliability: a bad peer with many checks outranks a good one with few.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import stats

def population(rng, n=200, max_checks=200):
    good = rng.random(n) < 0.85
    r = np.where(good, rng.uniform(0.97, 0.999, n), rng.uniform(0.5, 0.9, n))
    checks = np.floor(np.exp(rng.uniform(0, np.log(max_checks + 1), n))).astype(int) - 1
    histories = [rng.random(c) < r[i] for i, c in enumerate(checks)]
    return good, r, histories

def steps(h):
    s = 0.0
    for ok in h:
        s = min(1.0, s + 0.05) if ok else max(0.0, s - 0.25)
    return s

def scores(histories, pop_prior):
    a0, b0 = pop_prior
    out = {"fixed steps (current)": [], "success ratio": [], "Beta mean": [], "Wilson lower bound": [],
           "Beta 5 % quantile": [], "Beta 5 % quantile + population prior": []}
    for h in histories:
        s, n = int(h.sum()), len(h)
        out["fixed steps (current)"].append(steps(h))
        out["success ratio"].append(s / n if n else 0.0)
        out["Beta mean"].append((s + 1) / (n + 2))
        out["Wilson lower bound"].append(stats.wilson_lower(s, n))
        out["Beta 5 % quantile"].append(stats.beta_quantile(0.05, s + 0.5, n - s + 0.5))
        out["Beta 5 % quantile + population prior"].append(stats.beta_quantile(0.05, s + a0, n - s + b0))
    return {k: np.array(v) for k, v in out.items()}

def fit_prior(histories, strength=20):
    # Method of moments over peers with at least 20 checks, then strength capped.
    rates = np.array([h.mean() for h in histories if len(h) >= 10])
    m = rates.mean()
    return m * strength, (1 - m) * strength

def run(trials=40, pick=20, n=200, max_checks=200):
    acc = {}
    for t in range(trials):
        rng = np.random.default_rng(t)
        good, r, hist = population(rng, n, max_checks)
        sc = scores(hist, fit_prior(hist))
        for name, s in sc.items():
            # Ties broken at random so a score that cannot tell peers apart is not flattered by index order.
            order = np.lexsort((rng.random(len(s)), -s))[:pick]
            a = acc.setdefault(name, {"bad": [], "fail": [], "newcomers": []})
            a["bad"].append((~good[order]).mean())
            a["fail"].append((1 - r[order]).mean())
            a["newcomers"].append(np.mean([len(hist[i]) < 5 for i in order]))
    rows = []
    for name, a in acc.items():
        rows.append([name, f"{np.mean(a['bad']):.1%}", f"{np.mean(a['fail']):.2%}", f"{np.mean(a['newcomers']):.0%}"])
    return rows

if __name__ == "__main__":
    head = ["score", "bad peers chosen", "mean true failure rate of chosen", "chosen with < 5 checks"]
    out = ["# T1. Scoring a peer's record", "", __doc__.strip(), "",
           "## Plenty of history: top 20 of 200, 0-200 checks each, mean of 40 populations", "", stats.table(head, run()), "",
           "## Scarce history: top 30 of 100, 0-30 checks each (a young network)", "", stats.table(head, run(pick=30, n=100, max_checks=30)), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "t1_scoring.md").write_text(text + "\n")
    print(text)
