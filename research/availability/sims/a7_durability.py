"""A7. Can a tiny birth-death chain predict durability (probability of losing an item) well enough?

Model: n copies, each lost at rate λ; a loss is noticed at the next check and then repaired after a delay R. Durability
over a year = P(fewer than k copies never happens). The chain lumps "detect then repair" into one exponential stage with
the same mean (1/ν + R).
Hypotheses:
  H1 With checks at random (Poisson) times the chain is accurate within a small factor of the simulated loss rate.
  H2 With fixed check intervals the chain stays the same order of magnitude (the mean matters most).
  H3 More copies help a lot; checking more often helps up to the point where repair delay dominates.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import stats

def chain_loss(n, k, lam, mu, T):
    """P(absorbed below k within T) by uniformization. States j = n..k intact; j < k absorbing."""
    states = list(range(k, n + 1))
    m = len(states)
    Q = np.zeros((m + 1, m + 1))  # last index = lost
    for a, j in enumerate(states):
        down = j * lam
        up = (n - j) * mu
        if j - 1 >= k:
            Q[a, a - 1] = down
        else:
            Q[a, m] = down
        if j < n:
            Q[a, a + 1] = up
        Q[a, a] = -(down + up)
    q = max(-Q.diagonal()) * 1.05
    P = np.eye(m + 1) + Q / q
    v = np.zeros(m + 1); v[m - 1] = 1.0   # start with n intact
    # Poisson-weighted sum of P^i
    total = np.zeros(m + 1)
    term = v.copy()
    weight = np.exp(-q * T)
    i = 0
    while True:
        total += weight * term
        i += 1
        weight *= q * T / i
        term = term @ P
        if i > q * T and weight < 1e-18:
            break
        if i > 200000:
            break
    return total[m]

def simulate(n, k, lam, check_days, repair_days, T, runs, rng, poisson):
    lost = 0
    for _ in range(runs):
        t = 0.0
        intact = n
        pending = []  # times when a missing copy becomes repaired
        # event-driven: next loss among intact copies, next repair completion
        while True:
            next_loss = t + rng.exponential(1 / (intact * lam)) if intact > 0 else np.inf
            next_rep = min(pending) if pending else np.inf
            if min(next_loss, next_rep) > T:
                break
            if next_loss < next_rep:
                t = next_loss; intact -= 1
                detect = rng.exponential(check_days) if poisson else rng.uniform(0, check_days)
                pending.append(t + detect + repair_days * rng.exponential(1.0))
                if intact < k:
                    lost += 1; break
            else:
                t = next_rep; pending.remove(next_rep); intact += 1
    return lost / runs

def run():
    rng = np.random.default_rng(7)
    rows = []
    T = 365.0
    for n, k, loss_day, check, repair in ((2, 1, 0.01, 1, 1), (3, 1, 0.01, 1, 1), (3, 1, 0.02, 7, 2),
                                          (4, 2, 0.02, 1, 1), (2, 1, 0.005, 30, 1), (3, 1, 0.05, 1, 3)):
        mu = 1 / (check + repair)
        chain = chain_loss(n, k, loss_day, mu, T)
        runs = 200000
        mc_p = simulate(n, k, loss_day, check, repair, T, runs, rng, True)
        mc_f = simulate(n, k, loss_day, 2 * check if False else check, repair, T, runs, rng, False)
        rows.append([f"{k} of {n}", loss_day, check, repair, f"{chain:.2e}", f"{mc_p:.2e}", f"{mc_f:.2e}"])
    return rows

def check_rate_curve():
    rows = []
    for check in (0.25, 1, 3, 7, 30):
        for n in (2, 3):
            rows.append([n, check, f"{chain_loss(n, 1, 0.01, 1 / (check + 1), 365):.2e}"])
    return rows

if __name__ == "__main__":
    out = ["# A7. Durability chain", "", __doc__.strip(), "",
           "## Chain against Monte Carlo (one year; 200,000 runs each)", "",
           "Rates per day. Fixed-interval checks find a loss after a uniform delay over the interval (mean half of it), "
           "so the chain, which assumes a mean delay equal to the interval for Poisson checks, is pessimistic for them.", "",
           stats.table(["k of n", "loss/day", "check every (d)", "repair (d)", "chain P(loss)", "MC Poisson checks", "MC fixed checks"], run()), "",
           "## Effect of check interval (1 of n, loss 1 %/day, repair 1 day, one year)", "",
           stats.table(["copies", "check every (d)", "P(loss in a year)"], check_rate_curve()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "a7_durability.md").write_text(text + "\n")
    print(text)
