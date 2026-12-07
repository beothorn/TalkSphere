"""T4. How often must copies be checked so that dropping data does not pay, and does it work if copies are identical?

A holder is paid g = 1 credit per day for L = 60 days to keep a copy that costs it s = 0.5 per day. A cheater deletes
the copy at once, saves s per day, and keeps being paid until a check catches it; then it loses the rest of the
contract (and, with a standing penalty F, the value of future business). Checks come at random times at rate ν per day;
each catches a missing copy with probability d.
Hypotheses:
  H1 Cheating stops paying when ν ≥ ν* where the exact condition is
       g·(1 - e^{-νdL})/(νd) - F·(1 - e^{-νdL})  ≤  L·(g - s)
     (expected pay until caught, minus penalty if caught, versus honest profit); the plan's simple form
     ν ≥ g/(d·(V+F)) with V the contract value is close when the contract is long.
  H2 If every holder stores identical bytes, a cheater can answer a check by fetching the byte from another holder
     that is online; with a well-replicated item that is almost always possible, so d collapses and no check rate
     deters. Sealing each holder's copy differently restores d = 1.
"""
import sys, pathlib, math
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import stats

G, S, L = 1.0, 0.5, 60.0

def simulate(nu, d, F, runs, rng):
    honest = L * (G - S)
    caught = rng.exponential(1 / (nu * d), runs) if nu * d > 0 else np.full(runs, np.inf)
    pay = G * np.minimum(caught, L) - F * (caught < L)
    return pay.mean(), honest

def exact_threshold(d, F):
    lo, hi = 1e-6, 1e3
    for _ in range(200):
        mid = math.sqrt(lo * hi)
        x = mid * d * L
        cheat = G * (1 - math.exp(-x)) / (mid * d) - F * (1 - math.exp(-x))
        if cheat > L * (G - S):
            lo = mid
        else:
            hi = mid
    return hi

def deterrence():
    rng = np.random.default_rng(3)
    rows = []
    for F in (0.0, 20.0):
        th = exact_threshold(1.0, F)
        simple = G / (1.0 * (G * L + F))
        for nu in (0.005, 0.01, 0.02, 0.05, 0.1, 0.5):
            cheat, honest = simulate(nu, 1.0, F, 200000, rng)
            rows.append([F, nu, f"{1 / nu:.0f}", f"{cheat:.1f}", f"{honest:.1f}", "cheat" if cheat > honest else "honest",
                         f"{th:.4f}", f"{simple:.4f}"])
    return rows

def outsourcing():
    """Detection rate per check when a cheater may fetch the byte from any other holder online at check time."""
    rows = []
    rng = np.random.default_rng(4)
    for others, p_online in ((1, 0.4), (3, 0.4), (6, 0.4), (3, 0.9)):
        online_other = rng.random((100000, others)) < p_online
        d_identical = 1 - online_other.any(axis=1).mean()
        nu_needed = exact_threshold(d_identical, 0.0) if d_identical > 0 else float("inf")
        rows.append([others, p_online, f"{d_identical:.3f}", "1.000", f"{nu_needed:.3f} /day" if math.isfinite(nu_needed) else "none",
                     f"{exact_threshold(1.0, 0.0):.3f} /day"])
    return rows

if __name__ == "__main__":
    out = ["# T4. Checks that deter, and the outsourcing problem", "", __doc__.strip(), "",
           "## Deterrence: expected credits of a cheater versus an honest holder (d = 1, 200,000 runs)", "",
           stats.table(["penalty F", "checks per day ν", "days between checks", "cheater earns", "honest earns", "better",
                        "exact threshold ν*", "simple ν ≥ g/(d(V+F))"], deterrence()), "",
           "## Outsourcing: detection per check with identical copies versus per-holder sealed copies", "",
           stats.table(["other holders", "each online", "d, identical copies", "d, sealed per holder", "ν* identical", "ν* sealed"], outsourcing()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "t4_checks.md").write_text(text + "\n")
    print(text)
