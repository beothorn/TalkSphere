"""A4. When does Reed-Solomon coding beat whole replicas?

Hypotheses:
  H1 On phones (online about a third of the time) k-of-n coding needs several times less storage than replicas for
     the same availability, as Blake and Rodrigues predict (replication ~15/a, coding ~3/a).
  H2 On reliable servers replicas are as cheap as coding, and simpler: coding gains little.
  H3 A fixed cost per agreement (minimum price, checks, renewals) limits how large k should be; moderate k (2-4)
     captures most of the saving.
Pieces are priced by size: a piece of a k-coded item costs (holder price)/k plus a fixed cost per agreement.
Selection is greedy cover + local search over 200 candidates with true profiles; target: average availability 0.99.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import numpy as np
import holders as sel, stats
from a3_holder_selection import market

def run(kinds, fixed, target=0.99, seeds=3):
    rows = []
    results = {}
    for s in range(seeds):
        f, p, cost = market(400 + s, 200, kinds)
        for k in (1, 2, 3, 4, 6, 8):
            piece = cost / k + fixed
            S = sel.improve(p, piece, sel.greedy(p, piece, target, k=k), target, k=k)
            r = results.setdefault(k, {"cost": [], "n": [], "fail": 0})
            if S is None:
                r["fail"] += 1
            else:
                r["cost"].append(sum(piece[i] for i in S)); r["n"].append(len(S))
    base = np.mean(results[1]["cost"])
    for k, r in results.items():
        c = np.mean(r["cost"]) if r["cost"] else float("nan")
        n = np.mean(r["n"]) if r["n"] else float("nan")
        rows.append([k, f"{n:.1f}", f"{n / k:.2f}x", f"{c:.2f}", f"{c / base:.2f}", r["fail"]])
    return rows

def run_uniform(target=0.99):
    # Every phone has the same routine shifted by time zone: selection cannot pick "good phones", as in Blake/Rodrigues.
    import fleet
    rows, results = [], {}
    for s in range(3):
        f = fleet.Fleet(200, 700 + s, kinds=["phone"], departures=False, heterogeneity=0.0)
        p = f.oracle_profile(weeks=8, seed=701 + s)
        cost = np.ones(200)
        for k in (1, 2, 4, 8):
            piece = cost / k
            S = sel.improve(p, piece, sel.greedy(p, piece, target, k=k), target, k=k)
            r = results.setdefault(k, {"cost": [], "n": []})
            r["cost"].append(sum(piece[i] for i in S)); r["n"].append(len(S))
    base = np.mean(results[1]["cost"])
    for k, r in results.items():
        n = np.mean(r["n"]); c = np.mean(r["cost"])
        rows.append([k, f"{n:.1f}", f"{n / k:.2f}x", f"{c:.2f}", f"{c / base:.2f}", 0])
    return rows

if __name__ == "__main__":
    head = ["k", "pieces n", "storage overhead n/k", "cost", "cost ÷ replicas", "failures"]
    out = ["# A4. Coding versus replication", "", __doc__.strip(), ""]
    for label, kinds in (("Phones only", ["phone"]), ("Mixed fleet", None), ("Servers only", ["server"])):
        for fixed in (0.0, 0.3):
            out += [f"## {label}, fixed cost per agreement {fixed}", "", stats.table(head, run(kinds, fixed)), ""]
    for fixed in (0.0, 0.1):
        out += [f"## Phones only, target 0.999, fixed cost per agreement {fixed}", "", stats.table(head, run(["phone"], fixed, 0.999)), ""]
    out += ["## Phones with the same availability (no heterogeneity to exploit), target 0.99, no fixed cost", "",
            stats.table(head, run_uniform()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "a4_coding.md").write_text(text + "\n")
    print(text)
