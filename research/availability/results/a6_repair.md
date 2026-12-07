# A6. Repair strategies

A6. When should a replica set be repaired?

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

## Mixed fleet, 2 seeds × 25 items, 60 days

| strategy | mean availability (60 d) | items ≥ 0.99 | mean worst week | placements per item | mean holders |
|---|---|---|---|---|---|
| fixed count, arbitrary choice | 0.9875 | 48% | 0.9658 | 9.1 | 5.4 |
| fixed count, greedy choice | 0.9816 | 22% | 0.9581 | 9.6 | 5.4 |
| eager (replace after 1 h away) | 0.9991 | 100% | 0.9975 | 2510.3 | 5.4 |
| predictive | 0.9947 | 100% | 0.9869 | 12.6 | 7.1 |

