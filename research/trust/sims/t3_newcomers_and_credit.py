"""T3. Newcomers, whitewashing and credit limits.

A node prepays deals (for example, it pays a holder before the storage period ends). Peers ask for deals of 20
credits. Honest peers deliver 99 % of the time; each delivered deal gives the node a surplus of 20 % of its size.
Attackers deliver honestly while that builds credit, then take the prepaid credits and vanish, and come back as a
new identity at no cost (whitewashing). 20 % of arrivals are attackers. 20,000 deal requests.
Policies:
  fixed limit                 every identity, new or old, may take 20 credits per deal (today's bootstrap shape)
  population-mean newcomers   new identities start with the population's average record (Beta prior of strength 20 at
                              the population mean, 0.95) and get limit 20 once its quantile passes 0.9
  expected-loss limit         limit = B / PD, PD = Beta 95 % upper quantile of the failure rate, newcomer prior
                              Beta(1, 1) so a newcomer starts at the bottom of the trading range; B = 1 credit
  closed                      only 40 established honest peers known at the start (no newcomers at all): a reference
                              for what a closed club earns, not an option for an open network
Hypotheses:
  H1 With a fixed limit or optimistic newcomers, whitewashing is the best attacker strategy and the node loses money.
  H2 An expected-loss limit makes each identity's maximum theft proportional to the honest work it did first, so the
     node stays profitable and attackers gain little per deal served; honest newcomers still get business.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import stats

DEAL, MARGIN, B = 20.0, 0.2, 1.0
_q = {}

def upper_pd(s, f, a0, b0):
    key = (s, f, a0, b0)
    if key not in _q:
        # 95 % upper quantile of the failure probability.
        _q[key] = 1 - stats.beta_quantile(0.05, s + a0, f + b0)
    return _q[key]

def limit(policy, s, f):
    if policy == "fixed limit":
        return DEAL
    if policy == "population-mean newcomers":
        return DEAL if 1 - upper_pd(s, f, 19.0, 1.0) >= 0.9 else 0.0
    if policy == "expected-loss limit":
        return min(DEAL, B / upper_pd(s, f, 1.0, 1.0))
    return DEAL if 1 - upper_pd(s, f, 1.0, 1.0) >= 0.9 else 0.0

def run(policy, seed, requests=20000):
    rng = np.random.default_rng(seed)
    peers = []  # [is_attacker, successes, failures, active]
    if policy == "closed":
        peers = [[False, 30, 0, True] for _ in range(40)]
    net = stolen = honest_volume = 0.0
    identities = 0
    for _ in range(requests):
        if policy != "closed" and (not peers or rng.random() < 0.02):
            peers.append([rng.random() < 0.2, 0, 0, True]); identities += 1
        active = [p for p in peers if p[3]]
        p = active[rng.integers(len(active))]
        lim = limit(policy, p[1], p[2])
        if policy in ("population-mean newcomers", "closed") and lim == 0 and p[1] + p[2] < 3:
            lim = 1.0  # small probation deals so a newcomer can build a record
        if lim <= 0:
            lim = 1.0
        size = min(DEAL, lim)
        if p[0]:
            # Attacker: defect once the limit is the full deal, otherwise build a record honestly (serving costs it
            # the deal's value; it earns nothing beyond the price, so honest work is an investment).
            if size >= DEAL or (policy == "expected-loss limit" and size >= 0.95 * min(DEAL, B / upper_pd(p[1] + 1, p[2], 1, 1))):
                stolen += size; net -= size; p[3] = False
                peers.append([True, 0, 0, True])   # whitewash: same attacker, new identity
                continue
            p[1] += 1; net += MARGIN * size
        else:
            if rng.random() < 0.99:
                p[1] += 1; net += MARGIN * size; honest_volume += size
            else:
                p[2] += 1; net -= size
    return net, stolen, honest_volume

def table():
    global B
    rows = []
    for policy in ("fixed limit", "population-mean newcomers", "expected-loss limit", "closed"):
        budgets = (0.5, 1.0, 2.0, 4.0) if policy == "expected-loss limit" else (None,)
        for b in budgets:
            if b is not None:
                B = b; _q.clear()
            r = np.array([run(policy, s) for s in range(4)])
            label = policy if b is None else f"{policy}, B = {b}"
            rows.append([label, f"{r[:, 0].mean():.0f}", f"{r[:, 1].mean():.0f}", f"{r[:, 2].mean():.0f}",
                         f"{r[:, 1].mean() / max(r[:, 2].mean(), 1):.3f}"])
    B = 1.0
    return rows

if __name__ == "__main__":
    out = ["# T3. Newcomers, whitewashing and credit limits", "", __doc__.strip(), "", "## 20,000 deal requests, mean of 4 runs", "",
           stats.table(["policy", "node's net credits", "stolen by attackers", "volume served to honest peers", "stolen per credit of honest volume"], table()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "t3_newcomers_and_credit.md").write_text(text + "\n")
    print(text)
