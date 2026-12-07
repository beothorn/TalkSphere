"""A6. When should a replica set be repaired?

Strategies, all starting from the same cheapest set meeting 0.99 (true profiles) and run hour by hour for 60 days with
departures and data loss; a new holder must be online to receive a copy; copies are checked daily (a lost copy is
detected at the first check while its holder is online):
  fixed count, arbitrary choice   current policy: keep the initial count; replace a holder when a check fails or it has
                                  been away 7 days; the replacement is any online peer
  fixed count, greedy choice      same triggers, but the replacement is the best gain per cost among online peers
  eager                           also replace any holder that has been offline for 1 hour (repair on every absence)
  predictive                      every hour, predict availability over the next 7 days from current states (holders
                                  that are away count with their chance of returning); add holders by gain per cost
                                  while it is below 0.99, up to the margin target (logit + 0.5); confirmed losses
                                  and holders believed gone are dropped
Hypotheses:
  H1 Predictive repair keeps availability at or above target with fewer placements than eager repair (Carbonite: do not
     repair on transient absence).
  H2 A fixed count drifts below target as holders depart, especially with arbitrary replacements.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import fleet, holders as sel, stats

DAY = fleet.SLOTS_PER_DAY
H = fleet.SLOTS_PER_HOUR
TARGET = 0.99
PRICE = {"phone": 1.0, "desktop": 3.0, "server": 10.0}

def logit(x):
    x = np.clip(x, 1e-9, 1 - 1e-9); return np.log(x / (1 - x))

class World:
    def __init__(self, seed, n=300, days=60):
        self.f = fleet.Fleet(n, seed)
        self.prof = self.f.oracle_profile(weeks=8, seed=seed + 1)
        self.pres, self.depart = self.f.simulate(days * DAY, seed + 2)
        rng = np.random.default_rng(seed + 3)
        self.cost = np.array([PRICE[self.f.kind_names[k]] for k in self.f.kind]) * np.exp(rng.normal(0, 0.3, n))
        self.life = self.f.life_days
        self.loss = self.f.loss_per_day
        pi = self.prof.mean(1)
        self.rate_h = 1 / np.maximum(pi * (1 - pi) * self.f.cycle_slots / H, 0.05)   # relaxation rate per hour
        self.days = days

    def predict(self, S, hour, state, absent_h, horizon=168):
        """Availability of set S averaged over the next `horizon` hours from current states."""
        if not S:
            return 0.0
        S = np.array(S)
        t = np.arange(1, horizon + 1)
        how = (hour + t) % 168
        pi = self.prof[S][:, how]
        relax = pi + (state[S][:, None] - pi) * np.exp(-self.rate_h[S][:, None] * t[None, :])
        # Away for d hours: still a member with odds from a 7-day gap survival scale and the departure rate.
        d = absent_h[S] / 24
        p_dep = 1 - np.exp(-d / self.life[S])
        s_gap = np.exp(-d / 1.5)
        member = s_gap * (1 - p_dep) / (s_gap * (1 - p_dep) + p_dep)
        keep = member[:, None] * np.exp(-t[None, :] / 24 * (1 / self.life[S] + self.loss[S])[:, None])
        p = relax * keep
        return float((1 - np.prod(1 - p, axis=0)).mean())

def simulate(w, strategy, item_seed):
    rng = np.random.default_rng(item_seed)
    n = w.f.n
    pool = rng.choice(n, size=80, replace=False)
    p0 = w.prof[pool]
    S0 = sel.improve(p0, w.cost[pool], sel.greedy(p0, w.cost[pool], TARGET), TARGET)
    holders = [int(pool[i]) for i in S0]
    count = len(holders)
    lost_at = {h: rng.exponential(1 / w.loss[h]) * DAY for h in holders}
    detected = set()
    placements = len(holders)
    last_on = {h: 0 for h in holders}
    avail, sizes = [], []
    hours = w.days * 24
    high = 1 / (1 + np.exp(-(logit(TARGET) + 0.5)))
    for hour in range(hours):
        slot = hour * H
        online = w.pres[:, slot]
        for h in holders:
            if online[h]:
                last_on[h] = hour
        # Daily check at a random hour: a lost copy is detected if the holder is online.
        for h in holders:
            if (hour + h) % 24 == 0 and online[h] and slot >= lost_at[h]:
                detected.add(h)
        absent = np.zeros(n)
        for h in holders:
            absent[h] = hour - last_on[h]
        def drop(h):
            holders.remove(h)
        for h in list(holders):
            gone = h in detected or absent[h] >= 7 * 24 or (strategy == "eager" and absent[h] >= 1)
            if gone:
                drop(h)
        def add(choice):
            nonlocal placements
            cands = [int(c) for c in pool if online[c] and c not in holders and c not in detected]
            if not cands:
                return False
            if choice == "arbitrary":
                c = int(rng.choice(cands))
            else:
                state = online.astype(float)
                base = w.predict(holders, hour, state, absent)
                gains = [(w.predict(holders + [c], hour, state, absent) - base) / w.cost[c] for c in cands]
                c = cands[int(np.argmax(gains))]
            holders.append(c); last_on[c] = hour; placements += 1
            lost_at[c] = slot + rng.exponential(1 / w.loss[c]) * DAY
            return True
        if strategy.startswith("fixed") or strategy == "eager":
            while len(holders) < count:
                if not add("arbitrary" if strategy == "fixed-arbitrary" else "greedy"):
                    break
        else:
            state = online.astype(float)
            if w.predict(holders, hour, state, absent) < TARGET:
                while w.predict(holders, hour, state, absent) < high and len(holders) < 40:
                    if not add("greedy"):
                        break
        # Realized availability this hour: slots with a member holder online that still has the copy.
        block = w.pres[holders, slot:slot + H] if holders else np.zeros((1, H))
        alive = np.array([[lost_at[h] > s for s in range(slot, slot + H)] for h in holders]) if holders else np.zeros((1, H))
        avail.append(((block * alive).sum(0) >= 1).mean())
        sizes.append(len(holders))
    a = np.array(avail)
    weekly = a[: (len(a) // 168) * 168].reshape(-1, 168).mean(1)
    return a.mean(), weekly.min(), placements, np.mean(sizes), w.cost[holders].sum()

def run(seeds=(1, 2), items=25):
    names = {"fixed-arbitrary": "fixed count, arbitrary choice", "fixed-greedy": "fixed count, greedy choice",
             "eager": "eager (replace after 1 h away)", "predictive": "predictive"}
    rows = []
    for strat, label in names.items():
        A, W, P, Z = [], [], [], []
        for seed in seeds:
            w = World(900 + seed)
            for it in range(items):
                a, wk, pl, size, _ = simulate(w, strat, seed * 100 + it)
                A.append(a); W.append(wk); P.append(pl); Z.append(size)
        A = np.array(A)
        rows.append([label, f"{A.mean():.4f}", f"{(A >= TARGET).mean():.0%}", f"{np.mean(W):.4f}", f"{np.mean(P):.1f}", f"{np.mean(Z):.1f}"])
    return rows

if __name__ == "__main__":
    head = ["strategy", "mean availability (60 d)", "items ≥ 0.99", "mean worst week", "placements per item", "mean holders"]
    out = ["# A6. Repair strategies", "", __doc__.strip(), "", "## Mixed fleet, 2 seeds × 25 items, 60 days", "",
           stats.table(head, run()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "a6_repair.md").write_text(text + "\n")
    print(text)
