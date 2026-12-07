"""A2. How should the availability of an item stored at several peers be computed?

Hypotheses:
  H1 Computing per hour and then averaging is accurate; averaging each peer's availability first and then combining
     them as if independent is wrong, because peers share daily rhythms. The error grows when peers share a time zone.
  H2 The exact Poisson-binomial tail per hour is accurate for k-of-n coded items too.
  H3 Identities on one machine (clones: identical presence) make the independent formula grossly overconfident;
     treating such a group as one unit (online with the probability of its best member, holding all its pieces)
     removes the error.
  H4 Mild shared outages (a household router down a few hours a week) barely matter, and merging such peers as if
     they were one machine is far too pessimistic. So only near-identical presence should be merged.
Predictions use each peer's true long-run hour-of-week profile (an oracle), so only the combination formula is tested.
Realized availability is measured on a fresh 4-week run. Errors are shown as bias / mean absolute error of
availability, and as the ratio of predicted to realized unavailability (1 - A), which is what "nines" measure.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import fleet, stats

def per_hour(profile, k):
    return float(stats.at_least_k(profile.T, k).mean())

def average_first(profile, k):
    return float(stats.at_least_k(profile.mean(axis=1)[None, :], k)[0])

def merged(profile, groups, k):
    # One unit per group, online with its best member's probability and holding all the group's pieces.
    units, pieces = {}, {}
    for row, g in zip(profile, groups):
        units[g] = np.maximum(units.get(g, 0), row)
        pieces[g] = pieces.get(g, 0) + 1
    keys = list(units)
    return float(stats.at_least_k_weighted(np.array([units[g] for g in keys]).T, [pieces[g] for g in keys], k).mean())

def summarize(name, k, size, real, preds):
    real = np.array(real)
    row = [name, f"{k} of {size}", f"{real.mean():.4f}"]
    for p in preds.values():
        p = np.array(p)
        ratio = (1 - p).mean() / max((1 - real).mean(), 1e-9)
        row.append(f"{(p - real).mean():+.4f} / {np.abs(p - real).mean():.4f} / {ratio:.2f}")
    return row

def scenario(label, f, mode, seed, trials=300):
    profile = f.oracle_profile(weeks=16, seed=seed + 1)
    pres, _ = f.simulate(4 * 7 * fleet.SLOTS_PER_DAY, seed + 2)
    rng = np.random.default_rng(seed + 3)
    rows = []
    for k, size in ((1, 3), (1, 6), (2, 6), (4, 12)):
        real, preds = [], {"per hour": [], "average first": [], "merged": []}
        for _ in range(trials):
            if mode == "clones":
                # Half the identities are clones: pairs of identities run by one machine (identical presence).
                base = rng.choice(f.n, size=(size + 1) // 2, replace=False)
                members = np.repeat(base, 2)[:size]
                groups = members
            elif mode == "households":
                hh = rng.choice(f.households, size=(size + 1) // 2, replace=False)
                members = np.concatenate([np.where(f.household == h)[0] for h in hh])[:size]
                groups = f.household[members]
            else:
                members = rng.choice(f.n, size=size, replace=False)
                groups = members
            real.append(float((pres[members].sum(axis=0) >= k).mean()))
            prof = profile[members]
            preds["per hour"].append(per_hour(prof, k))
            preds["average first"].append(average_first(prof, k))
            preds["merged"].append(merged(prof, groups, k))
        rows.append(summarize(label, k, size, real, preds))
    return rows

if __name__ == "__main__":
    head = ["fleet", "k of n", "mean realized", "per hour", "average first", "groups merged"]
    note = "Each cell: bias / mean absolute error / predicted÷realized unavailability (1.00 is perfect)."
    sections = [
        ("Mixed fleet, ten time zones, independent peers", fleet.Fleet(400, 21, departures=False), "plain"),
        ("Phones only, one time zone (a local community)", fleet.Fleet(400, 22, kinds=["phone"], departures=False, timezones=[1]), "plain"),
        ("Mixed fleet where half the identities are clones on one machine", fleet.Fleet(400, 23, departures=False), "clones"),
        ("Household pairs sharing router outages (weekly, ~3 h)", fleet.Fleet(400, 24, departures=False, households=1.0), "households"),
    ]
    out = ["# A2. Availability of an item at several peers", "", __doc__.strip(), ""]
    labels = ["mixed", "phones, 1 zone", "clones", "households"]
    for (title, f, mode), label in zip(sections, labels):
        out += [f"## {title}", "", note, "", stats.table(head, scenario(label, f, mode, f.seed)), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "a2_availability_math.md").write_text(text + "\n")
    print(text)
