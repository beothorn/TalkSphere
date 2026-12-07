"""T6. Can a node tell that several identities are one machine (or one failure domain) from presence alone?

One attacker machine runs several identities, so they connect and disconnect together (up to one 5-minute slot of
jitter, and 1 % of slots differing). The hard negatives are independent phones in the same time zone with the same
routine, and household pairs that share a router outage once a week.
Measures, from 5-minute presence bitmaps:
  coincidence   share of one identity's on/off transitions within ±1 slot of a transition of the other (min of both ways)
  phi           correlation of the two presence bitmaps
Hypotheses:
  H1 Coincidence separates clones from independent peers almost perfectly within a day or two, because independent
     people rarely flip within the same five minutes even when their routines match; phi alone does not, because
     matching routines already correlate presence.
  H2 Household pairs are not flagged as clones (they share only rare outages), which is right: A2 showed that treating
     them as one unit would be far too pessimistic.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import fleet, stats

DAY = fleet.SLOTS_PER_DAY

def clone_of(x, rng):
    y = x.copy()
    # Shift each transition by -1, 0 or +1 slot and flip 1 % of slots.
    t = np.where(np.diff(x.astype(int)) != 0)[0] + 1
    for k in t:
        shift = rng.integers(-1, 2)
        if shift == 1 and k < len(y):
            y[k] = y[k - 1]
        elif shift == -1 and k - 1 >= 0:
            y[k - 1] = y[k]
    flip = rng.random(len(y)) < 0.01
    y[flip] = 1 - y[flip]
    return y

def transitions(x):
    t = np.zeros(len(x), dtype=bool)
    t[1:] = x[1:] != x[:-1]
    return t

def coincidence(a, b):
    ta, tb = transitions(a), transitions(b)
    near_b = tb | np.roll(tb, 1) | np.roll(tb, -1)
    near_a = ta | np.roll(ta, 1) | np.roll(ta, -1)
    if ta.sum() < 3 or tb.sum() < 3:
        return 0.0
    return min((ta & near_b).sum() / ta.sum(), (tb & near_a).sum() / tb.sum())

def phi(a, b):
    if a.std() == 0 or b.std() == 0:
        return 0.0
    return float(np.corrcoef(a, b)[0, 1])

def pairs(days, seed=5, count=300):
    rng = np.random.default_rng(seed)
    f = fleet.Fleet(2 * count, seed, kinds=["phone", "desktop"], departures=False, timezones=[1], households=0.5)
    pres, _ = f.simulate(days * DAY, seed + 1)
    out = {"clone": [], "independent, same zone": [], "household": []}
    for i in range(count):
        a = pres[i]
        out["clone"].append((coincidence(a, clone_of(a, rng)), phi(a, clone_of(a, rng))))
        j = rng.integers(len(pres))
        if j != i and (f.household[i] < 0 or f.household[i] != f.household[j]):
            out["independent, same zone"].append((coincidence(a, pres[j]), phi(a, pres[j])))
    for h in range(f.households):
        m = np.where(f.household == h)[0]
        out["household"].append((coincidence(pres[m[0]], pres[m[1]]), phi(pres[m[0]], pres[m[1]])))
    return {k: np.array(v) for k, v in out.items()}

def table():
    rows = []
    for days in (1, 3, 7):
        d = pairs(days)
        for th in (0.5, 0.8):
            rows.append([days, f"coincidence ≥ {th}", f"{(d['clone'][:, 0] >= th).mean():.1%}",
                         f"{(d['independent, same zone'][:, 0] >= th).mean():.2%}", f"{(d['household'][:, 0] >= th).mean():.1%}"])
        both = lambda x: (x[:, 0] >= 0.5) & (x[:, 1] >= 0.6)
        rows.append([days, "coincidence ≥ 0.5 and phi ≥ 0.6", f"{both(d['clone']).mean():.1%}",
                     f"{both(d['independent, same zone']).mean():.2%}", f"{both(d['household']).mean():.1%}"])
        for th in (0.8, 0.95):
            rows.append([days, f"phi ≥ {th}", f"{(d['clone'][:, 1] >= th).mean():.1%}",
                         f"{(d['independent, same zone'][:, 1] >= th).mean():.2%}", f"{(d['household'][:, 1] >= th).mean():.1%}"])
    return rows

if __name__ == "__main__":
    out = ["# T6. Detecting one machine behind several identities", "", __doc__.strip(), "",
           "## Share of pairs flagged (clones should be flagged; the others should not)", "",
           stats.table(["days observed", "rule", "clones flagged", "independent same-zone pairs flagged", "household pairs flagged"], table()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "t6_clone_detection.md").write_text(text + "\n")
    print(text)
