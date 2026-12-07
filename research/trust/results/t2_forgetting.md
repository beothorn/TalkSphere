# T2. Forgetting

T2. Forgetting: how should old evidence fade?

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

## Threshold θ = 0.9, 3000 deals

| forgetting | milker cheats on | honest peer excluded (share of deals, second half) | deals until a degrading peer is excluded |
|---|---|---|---|
| none | 8.7% | 0.0% | 315 |
| symmetric 200 | 6.4% | 0.0% | 35 |
| symmetric 50 | 3.0% | 20.5% | 2 |
| asymmetric 200 / 1200 | 1.7% | 86.2% | 18 |
| asymmetric 50 / 300 | 0.6% | 100.0% | 1 |

## Sweep: threshold θ and failure weight w (success half-life 200 deals, failure half-life 200·w)

| θ | w | milker cheats on | honest 1 % excluded | honest 2 % excluded | deals to exclude degrading |
|---|---|---|---|---|---|
| 0.9 | 1 | 6.4% | 0.0% | 0.0% | 36 |
| 0.9 | 2 | 3.7% | 0.0% | 0.0% | 30 |
| 0.9 | 3 | 2.7% | 0.0% | 0.7% | 27 |
| 0.95 | 1 | 2.4% | 0.0% | 39.1% | 10 |
| 0.95 | 2 | 1.3% | 33.3% | 95.1% | 3 |
| 0.95 | 3 | 1.0% | 95.4% | 97.4% | 1 |

