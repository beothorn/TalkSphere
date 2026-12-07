# A1. Presence estimators

A1. Which presence estimator predicts a peer's future online state best, and how much does each idea help?

Hypotheses:
  H1 Counting the observer's own downtime as the peer being offline biases estimates down (censoring matters).
  H2 Hour-of-day profiles beat a single overall fraction by a wide margin; hour-of-week adds a little on top.
  H2b With a few weeks of history, weekday/weekend hour-of-day (48 buckets) captures weekends at lower variance.
  H3 Shrinkage toward coarser levels matters when history is short and is harmless when it is long.
  H4 For the next hours, the current state matters; a one-parameter exponential relaxation from the current state
     to the profile is as good as a full hazard model stepped forward, at a fraction of the complexity.
Train on the first days of a fleet, predict the next 30 days slot by slot; score with Brier and log loss by lead time.

## 2 days of history, 600 peers, observer down 5 % of the time

Brier score by lead time (lower is better), log loss for 1-30 days, and bias (predicted minus actual).

| estimator | 0-1 h | 1-6 h | 6-24 h | 1-30 d | log loss 1-30 d | bias |
|---|---|---|---|---|---|---|
| overall fraction | 0.1871 | 0.1966 | 0.2035 | 0.1989 | 0.5654 | +0.019 |
| hour-of-day, downtime counted as offline | 0.1462 | 0.1569 | 0.1724 | 0.1739 | 0.5134 | +0.020 |
| hour-of-day, no shrinkage | 0.1552 | 0.1674 | 0.1854 | 0.1903 | 0.8375 | +0.021 |
| hour-of-day | 0.1462 | 0.1569 | 0.1724 | 0.1739 | 0.5134 | +0.020 |
| hour-of-week (shrunk to hour-of-day) | 0.1462 | 0.1569 | 0.1724 | 0.1753 | 0.5178 | +0.020 |
| hour-of-day x weekday/weekend (shrunk) | 0.1482 | 0.1597 | 0.1765 | 0.1764 | 0.5255 | +0.020 |
| last state persists | 0.1739 | 0.3059 | 0.4085 | 0.3791 | 3.4920 | -0.034 |
| hour-of-day + relaxation from current state | 0.1123 | 0.1545 | 0.1724 | 0.1739 | 0.5134 | +0.020 |
| hour-of-week + relaxation from current state | 0.1123 | 0.1545 | 0.1724 | 0.1753 | 0.5178 | +0.020 |
| hazard chain stepped forward (hour-of-day rates) | 0.1197 | 0.1587 | 0.1736 | 0.1739 | 0.5122 | +0.026 |

## 14 days of history, 600 peers, observer down 5 % of the time

Brier score by lead time (lower is better), log loss for 1-30 days, and bias (predicted minus actual).

| estimator | 0-1 h | 1-6 h | 6-24 h | 1-30 d | log loss 1-30 d | bias |
|---|---|---|---|---|---|---|
| overall fraction | 0.1768 | 0.1836 | 0.2010 | 0.1948 | 0.5563 | -0.002 |
| hour-of-day, downtime counted as offline | 0.1348 | 0.1331 | 0.1557 | 0.1570 | 0.4700 | -0.016 |
| hour-of-day, no shrinkage | 0.1352 | 0.1331 | 0.1539 | 0.1565 | 0.4710 | -0.001 |
| hour-of-day | 0.1348 | 0.1331 | 0.1542 | 0.1561 | 0.4674 | -0.001 |
| hour-of-week (shrunk to hour-of-day) | 0.1392 | 0.1359 | 0.1579 | 0.1563 | 0.4708 | -0.001 |
| hour-of-day x weekday/weekend (shrunk) | 0.1365 | 0.1329 | 0.1517 | 0.1506 | 0.4570 | +0.002 |
| last state persists | 0.1847 | 0.3219 | 0.3983 | 0.3743 | 3.4476 | -0.061 |
| hour-of-day + relaxation from current state | 0.1168 | 0.1334 | 0.1542 | 0.1561 | 0.4674 | -0.001 |
| hour-of-week + relaxation from current state | 0.1165 | 0.1357 | 0.1579 | 0.1563 | 0.4708 | -0.001 |
| hazard chain stepped forward (hour-of-day rates) | 0.1101 | 0.1321 | 0.1550 | 0.1562 | 0.4683 | +0.003 |

## 42 days of history, 600 peers, observer down 5 % of the time

Brier score by lead time (lower is better), log loss for 1-30 days, and bias (predicted minus actual).

| estimator | 0-1 h | 1-6 h | 6-24 h | 1-30 d | log loss 1-30 d | bias |
|---|---|---|---|---|---|---|
| overall fraction | 0.1710 | 0.1814 | 0.2029 | 0.1939 | 0.5542 | +0.000 |
| hour-of-day, downtime counted as offline | 0.1302 | 0.1314 | 0.1565 | 0.1536 | 0.4618 | -0.019 |
| hour-of-day, no shrinkage | 0.1307 | 0.1315 | 0.1543 | 0.1529 | 0.4590 | +0.001 |
| hour-of-day | 0.1305 | 0.1314 | 0.1545 | 0.1528 | 0.4585 | +0.001 |
| hour-of-week (shrunk to hour-of-day) | 0.1211 | 0.1292 | 0.1562 | 0.1496 | 0.4537 | +0.002 |
| hour-of-day x weekday/weekend (shrunk) | 0.1308 | 0.1301 | 0.1513 | 0.1456 | 0.4423 | +0.003 |
| last state persists | 0.1921 | 0.3150 | 0.4169 | 0.3740 | 3.4448 | -0.071 |
| hour-of-day + relaxation from current state | 0.1111 | 0.1315 | 0.1545 | 0.1528 | 0.4585 | +0.001 |
| hour-of-week + relaxation from current state | 0.1072 | 0.1297 | 0.1562 | 0.1496 | 0.4537 | +0.002 |
| hazard chain stepped forward (hour-of-day rates) | 0.1022 | 0.1298 | 0.1546 | 0.1528 | 0.4586 | +0.005 |

