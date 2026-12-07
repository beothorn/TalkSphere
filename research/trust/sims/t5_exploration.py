"""T5. Exploration: how does a node learn about newcomers without risking the data it protects?

Each day the node keeps an item at m = 5 holders out of 100 candidates. A holder keeps the copy through the day with
its unknown probability r (70 % of candidates are good, r = 0.998; 30 % are poor, r = 0.97). 6 candidates have a
long record; 94 are new. Every day each holder's day is observed (a check). A lost copy costs 1 and the holder is
replaced. Over 365 days, 20 runs.
Policies:
  conservative only       always the 5 best by Beta 5 % quantile (never tries newcomers)
  mean                    the 5 best by posterior mean
  Thompson                the 5 best by one posterior sample each
  conservative + 1 Thompson slot   4 by quantile, 1 by Thompson sampling among the rest (the plan's choice)
  population prior + 1 Thompson slot   the same, but scores use a Beta prior at the population mean (empirical Bayes)
Halfway, 4 of the 6 long-record candidates silently degrade to r = 0.97 (evidence decays with a 60-day half-life).
Hypotheses:
  H1 Never exploring leaves the node with whatever it knew first and costs it when those degrade.
  H2 One budgeted Thompson slot finds good newcomers almost as fast as full Thompson while exposing only one copy
     in five to unknown peers.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import stats

M, K, DAYS = 5, 100, 365
DECAY = 0.5 ** (1 / 60)

def quantile_scores(s, f, a0=1.0, b0=1.0):
    # Normal approximation to the Beta 5 % quantile (fast and adequate for ranking).
    a, b = s + a0, f + b0
    mean = a / (a + b); sd = np.sqrt(a * b / ((a + b) ** 2 * (a + b + 1)))
    return mean - 1.645 * sd

def run(policy, seed):
    rng = np.random.default_rng(seed)
    good = rng.random(K) < 0.7
    r = np.where(good, 0.998, 0.97)
    s = np.zeros(K); f = np.zeros(K)
    known = np.arange(6)
    s[known] = 300 * r[known]; f[known] = 300 * (1 - r[known])
    losses = 0
    newcomers_used = 0
    for day in range(DAYS):
        if day == DAYS // 2:
            degrade = rng.choice(known, size=4, replace=False)
            r[degrade] = 0.97
        q = quantile_scores(s, f)
        if policy == "conservative only":
            chosen = np.argsort(-q)[:M]
        elif policy == "mean":
            chosen = np.argsort(-(s + 1) / (s + f + 2))[:M]
        elif policy == "Thompson":
            chosen = np.argsort(-rng.beta(s + 1, f + 1))[:M]
        elif policy == "conservative + 1 Thompson slot":
            base = list(np.argsort(-q)[:M - 1])
            sample = rng.beta(s + 1, f + 1); sample[base] = -1
            chosen = np.array(base + [int(np.argmax(sample))])
        else:
            # Population prior: Beta at the population's mean record with strength 20 (empirical Bayes), refitted daily.
            seen = (s + f) > 5
            m = (s[seen].sum() + 1) / ((s + f)[seen].sum() + 2)
            a0, b0 = 20 * m, 20 * (1 - m)
            qp = quantile_scores(s, f, a0, b0)
            base = list(np.argsort(-qp)[:M - 1])
            sample = rng.beta(s + a0, f + b0); sample[base] = -1
            chosen = np.array(base + [int(np.argmax(sample))])
        newcomers_used += np.sum(chosen >= 6)
        ok = rng.random(M) < r[chosen]
        losses += np.sum(~ok)
        s *= DECAY; f *= DECAY
        s[chosen] += ok; f[chosen] += ~ok
    return losses, newcomers_used / (DAYS * M)

def table():
    rows = []
    for policy in ("conservative only", "mean", "Thompson", "conservative + 1 Thompson slot",
                   "population prior + 1 Thompson slot"):
        res = np.array([run(policy, sd) for sd in range(20)])
        rows.append([policy, f"{res[:, 0].mean():.1f}", f"{res[:, 1].mean():.0%}"])
    oracle = 365 * 5 * 0.002
    rows.append(["(oracle: always good holders)", f"{oracle:.1f}", "-"])
    return rows

if __name__ == "__main__":
    out = ["# T5. Exploration", "", __doc__.strip(), "", "## 365 days, mean of 20 runs", "",
           stats.table(["policy", "copies lost", "share of placements at newcomers"], table()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "t5_exploration.md").write_text(text + "\n")
    print(text)
