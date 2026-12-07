# T1. Scoring a peer's record

T1. How should a peer's record be turned into a score used to choose whom to rely on?

200 peers: 85 % good (keep data in 97-99.9 % of checks), 15 % bad (50-90 %). Each has a history of 0-200 checks
(log-uniform, so many newcomers). We pick the 20 best-scored peers and look at how many bad ones slip in and the mean
true failure rate of the chosen.
Scores:
  fixed steps (current)   +0.05 per pass, -0.25 per fail, from 0, capped at 1 (TalkSphere's step policy shape)
  success ratio           passes / checks (0 for no history)
  Beta mean               (passes + 1) / (checks + 2)
  Wilson lower bound      95 % one-sided
  Beta 5 % quantile       Jeffreys prior, the plan's choice
  Beta 5 % quantile + population prior  prior fitted to the population (strength 20), the plan's full choice
Hypotheses:
  H1 Point estimates (ratio, Beta mean) pick lucky newcomers with 1-3 passes and let bad peers in.
  H2 Lower bounds (Wilson, Beta quantile) almost never pick bad peers and are equivalent to each other.
  H3 Fixed steps reward volume, not reliability: a bad peer with many checks outranks a good one with few.

## Plenty of history: top 20 of 200, 0-200 checks each, mean of 40 populations

| score | bad peers chosen | mean true failure rate of chosen | chosen with < 5 checks |
|---|---|---|---|
| fixed steps (current) | 0.5% | 1.63% | 0% |
| success ratio | 4.5% | 2.60% | 38% |
| Beta mean | 0.0% | 1.09% | 0% |
| Wilson lower bound | 0.0% | 1.16% | 0% |
| Beta 5 % quantile | 0.0% | 1.11% | 0% |
| Beta 5 % quantile + population prior | 0.0% | 1.14% | 0% |

## Scarce history: top 30 of 100, 0-30 checks each (a young network)

| score | bad peers chosen | mean true failure rate of chosen | chosen with < 5 checks |
|---|---|---|---|
| fixed steps (current) | 3.2% | 2.08% | 0% |
| success ratio | 5.3% | 2.76% | 44% |
| Beta mean | 1.5% | 1.74% | 0% |
| Wilson lower bound | 2.2% | 1.87% | 0% |
| Beta 5 % quantile | 1.8% | 1.80% | 0% |
| Beta 5 % quantile + population prior | 1.2% | 1.65% | 1% |

