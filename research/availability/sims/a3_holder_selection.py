"""A3. How should holders be chosen to meet an availability target at least cost?

Hypotheses:
  H1 Greedy cover by availability gain per unit cost, followed by a short local search (drop, swap), finds sets within
     a few percent of the optimum and usually the optimum itself. (Revised after the first run: plain greedy + 1-for-1
     swaps was optimal only 61 % of the time, worst 2.2x; starting greedy from several good single holders and adding
     2-for-1 swaps fixes most of the gap.)
  H2 Ignoring cost (most available first) or ignoring availability (cheapest first) costs much more; picking holders
     in arbitrary order, as the current policy effectively does, costs the most and often needs many holders.
  H3 An every-hour target picks complementary peers (different time zones and routines) rather than just more peers.
Profiles are each peer's true hour-of-week availability, so only the algorithm is tested. Prices: servers ~10 credits,
desktops ~3, phones ~1, with ±30 % noise.
"""
import sys, pathlib, time
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import fleet, holders as sel, stats

BASE_PRICE = {"phone": 1.0, "desktop": 3.0, "server": 10.0}

def market(seed, n=200, kinds=None):
    f = fleet.Fleet(n, seed, departures=False, kinds=kinds)
    p = f.oracle_profile(weeks=12, seed=seed + 1)
    rng = np.random.default_rng(seed + 2)
    cost = np.array([BASE_PRICE[f.kind_names[k]] for k in f.kind]) * np.exp(rng.normal(0, 0.3, n))
    return f, p, cost

def compare(seed_count=6, n=200):
    rows = []
    for mode, target, kinds in (("average", 0.99, None), ("average", 0.999, None), ("every-hour", 0.99, None),
                                ("average", 0.99, ["phone"]), ("every-hour", 0.99, ["phone"])):
        acc = {}
        for s in range(seed_count):
            f, p, cost = market(100 + s, n, kinds)
            rng = np.random.default_rng(s)
            algos = {
                "multi-start greedy + pair swaps": lambda: sel.multistart(p, cost, target, mode=mode),
                "greedy cover + local search": lambda: sel.improve(p, cost, sel.greedy(p, cost, target, mode=mode), target, mode=mode),
                "greedy cover only": lambda: sel.greedy(p, cost, target, mode=mode),
                "most available first": lambda: sel.order_until(p, cost, target, np.argsort(-p.mean(1)), mode=mode),
                "cheapest first": lambda: sel.order_until(p, cost, target, np.argsort(cost), mode=mode),
                "arbitrary order (current policy)": lambda: sel.order_until(p, cost, target, rng.permutation(n), mode=mode),
            }
            for name, fn in algos.items():
                t = time.perf_counter(); S = fn(); dt = time.perf_counter() - t
                a = acc.setdefault(name, {"cost": [], "size": [], "fail": 0, "ms": []})
                a["ms"].append(dt * 1000)
                if S is None:
                    a["fail"] += 1
                else:
                    a["cost"].append(sum(cost[i] for i in S)); a["size"].append(len(S))
        best = np.mean(acc["multi-start greedy + pair swaps"]["cost"])
        for name, a in acc.items():
            c = np.mean(a["cost"]) if a["cost"] else float("nan")
            rows.append([f"{'phones' if kinds else 'mixed'}, {mode} ≥ {target}", name, f"{c:.1f}", f"{c / best:.2f}",
                         f"{np.mean(a['size']) if a['size'] else float('nan'):.1f}", a["fail"], f"{np.mean(a['ms']):.1f}"])
    return rows

def versus_optimum(instances=300, n=12):
    """Greedy (+ local search) against the exact optimum on small random instances."""
    results = {"multi-start greedy + pair swaps": [], "greedy cover + local search": [], "greedy cover only": []}
    for s in range(instances):
        rng = np.random.default_rng(1000 + s)
        f, p, cost = market(5000 + s // 30, 120)
        idx = rng.choice(len(cost), size=n, replace=False)
        P, C = p[idx], cost[idx]
        target = float(rng.choice([0.9, 0.95, 0.99]))
        mode = "average" if s % 2 == 0 else "every-hour"
        opt = sel.exhaustive(P, C, target, mode=mode)
        if opt is None:
            continue
        g = sel.greedy(P, C, target, mode=mode)
        oc = sum(C[i] for i in opt)
        for name, S in (("multi-start greedy + pair swaps", sel.multistart(P, C, target, mode=mode)),
                        ("greedy cover + local search", sel.improve(P, C, g, target, mode=mode)),
                        ("greedy cover only", g)):
            results[name].append(sum(C[i] for i in S) / oc)
    rows = []
    for name, r in results.items():
        r = np.array(r)
        rows.append([name, len(r), f"{(np.abs(r - 1) < 1e-9).mean():.0%}", f"{r.mean():.3f}", f"{np.percentile(r, 95):.3f}", f"{r.max():.3f}"])
    return rows

def complementarity(seed=300):
    """Share of distinct time zones among chosen phones, average versus every-hour targets."""
    f, p, cost = market(seed, 200, ["phone"])
    out = []
    for mode in ("average", "every-hour"):
        S = sel.multistart(p, cost, 0.99, mode=mode)
        worst = min(1 - np.prod(1 - p[S], axis=0))
        out.append([mode, len(S), len(set(f.tz[S])), f"{sel.availability(p, S, mode='average'):.4f}", f"{worst:.4f}"])
    return out

if __name__ == "__main__":
    out = ["# A3. Holder selection", "", __doc__.strip(), "",
           "## Algorithms on 200-candidate markets (mean of 6 seeds)", "",
           stats.table(["target", "algorithm", "mean cost", "cost ÷ best", "holders", "failures", "ms"], compare()), "",
           "## Greedy against the exact optimum (12 candidates, random targets 0.9-0.99, both modes)", "",
           stats.table(["algorithm", "instances", "optimal", "mean cost ÷ optimum", "95th percentile", "worst"], versus_optimum()), "",
           "## Complementarity: phones only, target 0.99", "",
           stats.table(["mode", "holders", "distinct time zones", "average availability", "worst hour"], complementarity()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "a3_holder_selection.md").write_text(text + "\n")
    print(text)
