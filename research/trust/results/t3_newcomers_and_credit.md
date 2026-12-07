# T3. Newcomers, whitewashing and credit limits

T3. Newcomers, whitewashing and credit limits.

A node prepays deals (for example, it pays a holder before the storage period ends). Peers ask for deals of 20
credits. Honest peers deliver 99 % of the time; each delivered deal gives the node a surplus of 20 % of its size.
Attackers deliver honestly while that builds credit, then take the prepaid credits and vanish, and come back as a
new identity at no cost (whitewashing). 20 % of arrivals are attackers. 20,000 deal requests.
Policies:
  fixed limit                 every identity, new or old, may take 20 credits per deal (today's bootstrap shape)
  population-mean newcomers   new identities start with the population's average record (Beta prior of strength 20 at
                              the population mean, 0.95) and get limit 20 once its quantile passes 0.9
  expected-loss limit         limit = B / PD, PD = Beta 95 % upper quantile of the failure rate, newcomer prior
                              Beta(1, 1) so a newcomer starts at the bottom of the trading range; B = 1 credit
  closed                      only 40 established honest peers known at the start (no newcomers at all): a reference
                              for what a closed club earns, not an option for an open network
Hypotheses:
  H1 With a fixed limit or optimistic newcomers, whitewashing is the best attacker strategy and the node loses money.
  H2 An expected-loss limit makes each identity's maximum theft proportional to the honest work it did first, so the
     node stays profitable and attackers gain little per deal served; honest newcomers still get business.

## 20,000 deal requests, mean of 4 runs

| policy | node's net credits | stolen by attackers | volume served to honest peers | stolen per credit of honest volume |
|---|---|---|---|---|
| fixed limit | -11794 | 73315 | 323505 | 0.227 |
| population-mean newcomers | 41701 | 6485 | 249380 | 0.026 |
| expected-loss limit, B = 0.5 | 20555 | 623 | 104590 | 0.006 |
| expected-loss limit, B = 1.0 | 34989 | 1246 | 176889 | 0.007 |
| expected-loss limit, B = 2.0 | 48745 | 2492 | 241985 | 0.010 |
| expected-loss limit, B = 4.0 | 57819 | 4723 | 291696 | 0.016 |
| closed | 75266 | 0 | 395560 | 0.000 |

