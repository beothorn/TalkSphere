"""T2. Forgetting: how should old evidence fade?

A node deals with a peer while its score (Beta 5 % quantile of decayed passes and failures) is at least a threshold
θ = 0.9. Three peers over 3000 deals:
  milker     cheats on a deal whenever its score would stay ≥ θ after the failure, otherwise behaves (the strongest
             attacker that never gets excluded)
A peer below θ gets one probation deal in five, so it can recover; evidence fades per deal with that peer.
  honest     fails 2 % of deals by accident
  degrading  honest (1 % failures) until deal 1500, then fails 40 % (a dying disk)
Forgetting policies (half-lives counted in deals):
  none; symmetric 200; symmetric 50; asymmetric (successes 200, failures 1200); asymmetric (successes 50, failures 300)
Hypotheses:
  H1 Without forgetting, or with symmetric forgetting, a milker can cheat on about (1 - θ) of deals forever: the
     threshold, not the history, sets the tolerated cheat rate.
  H2 Asymmetric forgetting (failures remembered w times longer) cuts the milker's cheat rate by about w, while honest
     peers with failure rates well below (1 - θ)/w stay trusted.
  H3 Forgetting is what lets a node notice a degrading peer quickly; without it, a long good record hides the change.
"""
import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "lib"))
import numpy as np
import stats

THETA = 0.9
HONEST_FAIL = 0.02
POLICIES = {"none": (None, None), "symmetric 200": (200, 200), "symmetric 50": (50, 50),
            "asymmetric 200 / 1200": (200, 1200), "asymmetric 50 / 300": (50, 300)}

class Record:
    def __init__(self, hs, hf):
        self.s = self.f = 0.0
        self.ds = 1.0 if hs is None else 0.5 ** (1 / hs)
        self.df = 1.0 if hf is None else 0.5 ** (1 / hf)
        self._cache = {}
    def score(self, s=None, f=None):
        s = self.s if s is None else s; f = self.f if f is None else f
        key = (round(s, 3), round(f, 3))
        if key not in self._cache:
            self._cache[key] = stats.beta_quantile(0.05, s + 1, f + 1)
        return self._cache[key]
    def update(self, ok):
        self.s *= self.ds; self.f *= self.df
        if ok: self.s += 1
        else: self.f += 1

def play(kind, policy, rng, deals=3000):
    rec = Record(*POLICIES[policy])
    cheats = excluded = 0
    detect = None
    trusted_until = None
    for t in range(deals):
        if rec.score() < THETA:
            # Not trusted: the node still offers small probation deals (1 in 5) so a peer can recover. Evidence fades
            # per deal with this peer, not per round, so an excluded peer is not forgotten while it waits.
            if t >= deals // 2:
                excluded += 1
            if kind == "degrading" and t >= 1500 and detect is None:
                detect = t - 1500
            if rng.random() > 0.2:
                continue
        if kind == "milker":
            s2, f2 = rec.s * rec.ds, rec.f * rec.df + 1
            ok = rec.score(s2, f2) < THETA
            cheats += not ok
        elif kind == "honest":
            ok = rng.random() > HONEST_FAIL
        else:
            ok = rng.random() > (0.01 if t < 1500 else 0.40)
        rec.update(ok)
    return cheats / deals, excluded / (deals - deals // 2), detect

def run():
    rows = []
    for policy in POLICIES:
        m_cheat, _, _ = play("milker", policy, np.random.default_rng(1))
        h_ex = np.mean([play("honest", policy, np.random.default_rng(s))[1] for s in range(5)])
        det = [play("degrading", policy, np.random.default_rng(s))[2] for s in range(5)]
        det = [d for d in det if d is not None]
        rows.append([policy, f"{m_cheat:.1%}", f"{h_ex:.1%}", f"{np.mean(det):.0f}" if det else "never"])
    return rows

def sweep():
    global THETA, HONEST_FAIL
    rows = []
    for theta in (0.9, 0.95):
        for w in (1, 2, 3):
            POLICIES["sweep"] = (200, 200 * w)
            THETA = theta
            m = play("milker", "sweep", np.random.default_rng(1))[0]
            ex = []
            for fail in (0.01, 0.02):
                HONEST_FAIL = fail
                ex.append(np.mean([play("honest", "sweep", np.random.default_rng(s))[1] for s in range(4)]))
            det = [play("degrading", "sweep", np.random.default_rng(s))[2] for s in range(4)]
            det = [d for d in det if d is not None]
            rows.append([theta, w, f"{m:.1%}", f"{ex[0]:.1%}", f"{ex[1]:.1%}", f"{np.mean(det):.0f}" if det else "never"])
    THETA, HONEST_FAIL = 0.9, 0.02
    return rows

if __name__ == "__main__":
    out = ["# T2. Forgetting", "", __doc__.strip(), "", "## Threshold θ = 0.9, 3000 deals", "",
           stats.table(["forgetting", "milker cheats on", "honest peer excluded (share of deals, second half)", "deals until a degrading peer is excluded"], run()), ""]
    out += ["## Sweep: threshold θ and failure weight w (success half-life 200 deals, failure half-life 200·w)", "",
            stats.table(["θ", "w", "milker cheats on", "honest 1 % excluded", "honest 2 % excluded", "deals to exclude degrading"], sweep()), ""]
    text = "\n".join(out)
    (pathlib.Path(__file__).resolve().parents[1] / "results" / "t2_forgetting.md").write_text(text + "\n")
    print(text)
