# A5. Calibration of predictions and confidence

A5. End to end: learn from 14 days of observation, choose holders for a target, then measure what really happens
over the next 30 days without repair (so the prediction itself is tested).

Hypotheses:
  H1 Predictions from a weekday/weekend hour-of-day profile, a departure rate and a loss rate are calibrated: the
     average predicted availability of chosen sets matches the realized average.
  H2 Choosing to the point estimate meets the target only about half the time (by construction); choosing to the 10 %
     posterior quantile ("90 % confidence") meets it in about 90 % of items, for a modest extra cost.
  H3 Ignoring departures and averaging first (the naive method) misses targets badly.
Uncertainty is modelled simply: per peer, a Beta posterior on its overall availability with an effective sample size of
(observed time / its mean on-off cycle), applied as a logit shift to its whole profile; departure and loss rates are
treated as known population rates (they would be learned from many peers over time).

## Mixed fleet with departures and data loss; 3 seeds × 80 items, 60 random candidates each

| target | method | mean predicted | mean realized | items meeting target | holders | cost | infeasible |
|---|---|---|---|---|---|---|---|
| 0.9 | naive | 0.9000 | 0.7902 | 12% | 3.3 | 2.3 | 0 |
| 0.9 | point | 0.9052 | 0.9196 | 72% | 4.6 | 3.4 | 0 |
| 0.9 | 90 % confidence | 0.9318 | 0.9455 | 89% | 5.3 | 4.0 | 0 |
| 0.99 | naive | 0.9900 | 0.9535 | 7% | 6.5 | 4.9 | 0 |
| 0.99 | point | 0.9904 | 0.9936 | 82% | 9.7 | 8.1 | 0 |
| 0.99 | 90 % confidence | 0.9934 | 0.9958 | 92% | 10.6 | 9.0 | 0 |

