# T5. Exploration

T5. Exploration: how does a node learn about newcomers without risking the data it protects?

Each day the node keeps an item at m = 5 holders out of 100 candidates. A holder keeps the copy through the day with
its unknown probability r (70 % of candidates are good, r = 0.998; 30 % are poor, r = 0.97). 6 candidates have a
long record; 94 are new. Every day each holder's day is observed (a check). A lost copy costs 1 and the holder is
replaced. Over 365 days, 20 runs.
Policies:
  conservative only       always the 5 best by Beta 5 % quantile (never tries newcomers)
  mean                    the 5 best by posterior mean
  Thompson                the 5 best by one posterior sample each
  conservative + 1 Thompson slot   4 by quantile, 1 by Thompson sampling among the rest (the plan's choice)
  population prior + 1 Thompson slot   the same, but scores use a Beta prior at the population mean (empirical Bayes)
Halfway, 4 of the 6 long-record candidates silently degrade to r = 0.97 (evidence decays with a 60-day half-life).
Hypotheses:
  H1 Never exploring leaves the node with whatever it knew first and costs it when those degrade.
  H2 One budgeted Thompson slot finds good newcomers almost as fast as full Thompson while exposing only one copy
     in five to unknown peers.

## 365 days, mean of 20 runs

| policy | copies lost | share of placements at newcomers |
|---|---|---|
| conservative only | 28.1 | 0% |
| mean | 28.1 | 0% |
| Thompson | 16.4 | 56% |
| conservative + 1 Thompson slot | 25.2 | 18% |
| population prior + 1 Thompson slot | 19.8 | 27% |
| (oracle: always good holders) | 3.6 | - |

