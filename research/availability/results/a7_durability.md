# A7. Durability chain

A7. Can a tiny birth-death chain predict durability (probability of losing an item) well enough?

Model: n copies, each lost at rate λ; a loss is noticed at the next check and then repaired after a delay R. Durability
over a year = P(fewer than k copies never happens). The chain lumps "detect then repair" into one exponential stage with
the same mean (1/ν + R).
Hypotheses:
  H1 With checks at random (Poisson) times the chain is accurate within a small factor of the simulated loss rate.
  H2 With fixed check intervals the chain stays the same order of magnitude (the mean matters most).
  H3 More copies help a lot; checking more often helps up to the point where repair delay dominates.

## Chain against Monte Carlo (one year; 200,000 runs each)

Rates per day. Fixed-interval checks find a loss after a uniform delay over the interval (mean half of it), so the chain, which assumes a mean delay equal to the interval for Poisson checks, is pessimistic for them.

| k of n | loss/day | check every (d) | repair (d) | chain P(loss) | MC Poisson checks | MC fixed checks |
|---|---|---|---|---|---|---|
| 1 of 2 | 0.01 | 1 | 1 | 1.28e-01 | 1.28e-01 | 1.00e-01 |
| 1 of 3 | 0.01 | 1 | 1 | 4.04e-03 | 3.98e-03 | 2.42e-03 |
| 1 of 3 | 0.02 | 7 | 2 | 3.20e-01 | 3.25e-01 | 1.67e-01 |
| 2 of 4 | 0.02 | 1 | 1 | 1.08e-01 | 1.09e-01 | 6.57e-02 |
| 1 of 2 | 0.005 | 30 | 1 | 3.10e-01 | 3.10e-01 | 2.10e-01 |
| 1 of 3 | 0.05 | 1 | 3 | 6.81e-01 | 6.87e-01 | 6.13e-01 |

## Effect of check interval (1 of n, loss 1 %/day, repair 1 day, one year)

| copies | check every (d) | P(loss in a year) |
|---|---|---|
| 2 | 0.25 | 8.40e-02 |
| 3 | 0.25 | 1.63e-03 |
| 2 | 1 | 1.28e-01 |
| 3 | 1 | 4.04e-03 |
| 2 | 3 | 2.28e-01 |
| 3 | 3 | 1.49e-02 |
| 2 | 7 | 3.73e-01 |
| 3 | 7 | 5.05e-02 |
| 2 | 30 | 6.93e-01 |
| 3 | 30 | 3.18e-01 |

