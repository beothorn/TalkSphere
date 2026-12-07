# Availability research

How can a node say "this item will be available 99 % of the time" and make it true at the lowest cost? Seven
simplified simulations test each part of the answer. Results were recorded on 2026-12-07 with the scripts in
[sims/](sims/), and the full tables are in [results/](results/).

## Summary

| # | Question | Answer | Status of the hypothesis |
| --- | --- | --- | --- |
| [A1](results/a1_presence_estimators.md) | How to predict a peer's presence? | Hour-of-day profile, split weekday/weekend, shrunk toward coarser averages, with one exponential "relaxation" from the current state. A full hazard model gains almost nothing. | Mostly confirmed; hour-of-week buckets refuted |
| [A2](results/a2_availability_math.md) | How to combine holders? | Compute each hour exactly, then average. Treat clones as one unit. Do **not** merge peers that only share rare outages. | Confirmed |
| [A3](results/a3_holder_selection.md) | How to choose holders? | Multi-start greedy cover with 1-for-1 and 2-for-1 swaps: optimal in 91 % of small instances, mean 2 % above optimal. The current arbitrary choice costs 4–6× more. | Confirmed after a revision |
| [A4](results/a4_coding.md) | Is Reed–Solomon coding worth it? | It saves 20–40 % at best, when selection is good and per-agreement costs are negligible. With a realistic fixed cost per agreement, replicas win. | Refuted ("several times cheaper") |
| [A5](results/a5_calibration.md) | Are the predictions honest? | Yes. Choosing at "90 % confidence" met the target in 89–92 % of items; the naive method met it in 7–12 %. | Confirmed |
| [A6](results/a6_repair.md) | When to repair? | Predictive repair kept every item above 0.99 with 12.6 placements in 60 days. Eager repair needed 2510. A fixed count fell below target in half the items. | Confirmed |
| [A7](results/a7_durability.md) | Can a tiny chain predict durability? | Yes, within a few percent of Monte Carlo for random-time checks, and pessimistic for fixed-interval checks. | Confirmed |

**The recommended engine is small:**

- a 48-bucket presence profile per peer;
- one return-rate number per peer;
- a departure model;
- an exact per-hour formula;
- multi-start greedy selection;
- predictive repair.

Replicas only, with coding left for later.

## A1. Predicting presence

**Setup.** 600 synthetic peers: phones, desktops and servers in ten time zones. The model is trained on 2, 14 or 42
days of observation, during which the observing node is itself down 5 % of the time. It then predicts every 5-minute
slot of the next 30 days. Scores are Brier and log loss; lower is better.

**Results, Brier score over 1–30 days ahead:**

| Estimator | 2 days of history | 14 days | 42 days |
| --- | --- | --- | --- |
| Overall fraction | 0.199 | 0.195 | 0.194 |
| Hour of day, no shrinkage | 0.190 | 0.157 | 0.153 |
| Hour of day, shrunk to overall | **0.174** | **0.156** | 0.153 |
| Hour of week (168), shrunk | 0.175 | 0.156 | 0.150 |
| Weekday/weekend × hour (48), shrunk | 0.176 | **0.151** | **0.146** |

Lead time matters only in the first hour:

| 0–1 h ahead, 14 days of history | Brier |
| --- | --- |
| Profile only | 0.135 |
| Profile + relaxation from current state | 0.117 |
| Full hazard chain stepped forward | 0.110 |
| Last state persists | 0.185 |

**Findings.**

- **H1 confirmed, though the effect is small at this downtime.** Counting the observer's own downtime as the peer
  being offline biased estimates by −1.6 to −1.9 points with 5 % downtime. The bias scales with downtime, and it is
  free to avoid.
- **H2 confirmed: daily routine is most of the signal.** One overall fraction is much worse.
- **H2b confirmed: weekday/weekend × hour beats a full hour-of-week profile.** The 168-bucket profile spreads two
  weeks of data too thin. The 48-bucket one is best from 14 days on. With only 2 days of history, plain hour-of-day is best, and shrinkage makes the 48-bucket profile fall back to it.
- **H3 confirmed: shrinkage matters with little history.** Without it, log loss with 2 days of history rose from 0.51
  to 0.84, because estimates of exactly 0 or 1 are punished. With long history it is harmless.
- **H4 confirmed: a one-parameter relaxation captures most of the current-state value.** The relaxation is
  p(t) = profile(t) + (now − profile(t))·e^(−rate·t), with rate = λ_on + λ_off from transition counts. The hazard
  chain is slightly better in the first hour with long history (0.110 against 0.117) and equal after that. Its
  complexity is not worth it.

## A2. Combining holders into an item's availability

**Setup.** Predictions use each peer's true long-run profile, so only the formula is tested. Realized availability
comes from a fresh 4-week run. "Predicted ÷ realized unavailability" shows how wrong the number of nines is; 1.00 is
perfect.

| Fleet, 1 of 6 replicas | Per hour, then average | Average first, then combine |
| --- | --- | --- |
| Mixed, ten time zones | 0.99 | 0.70 |
| Phones in one time zone | 0.99 | **0.26**: claims 96 % when the truth is 84 % |
| Half the identities are clones | 0.44: overconfident | 0.24 |
| Clones merged into one unit | **1.01** | |

**Findings.**

- **H1 confirmed.** Per-hour computation is accurate in every fleet, with mean absolute error at most 0.01. Averaging
  first overstates availability, badly when peers share a time zone. With one zone it claims nearly four times fewer
  failures than really happen.
- **H2 confirmed: the exact Poisson-binomial program is accurate for k-of-n.** For example, 4 of 12 on phones gives a
  ratio of 1.00.
- **H3 confirmed.** Clones make the independent formula claim about twice the nines it has. Treating each clone group
  as one unit that holds all its pieces fixes it, with ratios of 1.01. The first version of the merge counted the
  group as one piece, which was wrong for coded items, and was corrected.
- **H4 confirmed, and it is an important limit.** Household pairs sharing a weekly 3-hour outage barely change
  anything; independence is within 2–3 %. Merging them as if they were one machine was off by up to five times. So
  only near-identical presence should be merged. T6 shows how to detect it.

## A3. Choosing holders

**Setup.** 200 candidates with true profiles. Prices are about 10 for servers, 3 for desktops and 1 for phones, with
noise. Targets are average or every-hour availability. Six seeds per row.

| Target (mixed fleet) | Multi-start greedy + swaps | Greedy + 1-for-1 swaps | Cheapest first | Most available first | Arbitrary (current) |
| --- | --- | --- | --- | --- | --- |
| Average ≥ 0.99 | **1.00** | 1.04 | 1.78 | 2.90 | 5.90 |
| Average ≥ 0.999 | **1.00** | 1.05 | 1.73 | 3.52 | 4.35 |
| Every hour ≥ 0.99 | **1.00** | 1.10 | 1.92 | 3.93 | 5.30 |

Each cell is the cost relative to the best.

Against the exact optimum, on 282 random instances of 12 candidates:

| Algorithm | Optimal | Mean ÷ optimum | Worst |
| --- | --- | --- | --- |
| Greedy only | 27 % | 1.41 | 3.56 |
| Greedy + 1-for-1 swaps | 76 % | 1.04 | 2.16 |
| **Multi-start greedy + 1-for-1 and 2-for-1 swaps** | **91 %** | **1.02** | 1.72 |

**Findings.**

- **H1 confirmed after a revision.** The first version, greedy with 1-for-1 swaps, was optimal only 61 % of the time
  on 14-candidate instances. Two additions closed most of the gap: restarting greedy from the best single holders, and
  2-for-1 swaps.
- **H2 confirmed.** Ignoring cost or ignoring availability costs 1.7–3.9×. Arbitrary choice, which is what the
  current policy effectively does, costs 4–6×.
- **H3 confirmed.** An every-hour target picks complementary peers: phones in 5 time zones out of 6 holders.
- **Running time.** About 1 second per selection in Python over 200 candidates. Rust should be tens of times faster,
  and the plan caps candidates at 64.

## A4. Reed–Solomon coding against replicas

**Setup.** As in A3. A piece of a k-coded item costs (holder price)/k plus a fixed cost per agreement.

| Phones, target 0.99 | Storage overhead | Cost ÷ replicas, no fixed cost | Cost ÷ replicas, fixed cost 0.3 |
| --- | --- | --- | --- |
| k = 1 (replicas) | 4.7× | 1.00 | 1.00 |
| k = 2 | 4.0× | 0.89 | 1.11 |
| k = 4 | 3.4× | 0.82 | 1.43 |
| k = 8 | 3.1× | 0.80 | 2.09 |

At target 0.999, coding saved up to 41 % with no fixed cost, and at most 15 % with a fixed cost of 0.1. With
identical phones, where selection cannot pick the best ones (the Blake–Rodrigues setting), it saved 42 % at k = 8.

**Findings.**

- **H1 refuted as stated.** "Several times cheaper" holds only when every peer is equally available. When the node
  chooses its holders well, replicas already sit on the best peers, and coding saves 20–40 %.
- **H2 confirmed.** On servers, replicas are cheapest.
- **H3 confirmed and dominant.** A fixed cost per agreement turns coding into a loss quickly. CR2SE agreements have
  real fixed costs: a minimum price, checks and renewals, each per lease.
- **Decision.** Replicas first; coding goes to future work. It would add Reed–Solomon, fragment books and reporting
  rules for a modest saving that only appears when fixed costs are tiny.

## A5. Are predictions calibrated?

**Setup.** End to end: 14 days of observation with the observer down 3 % of the time, then holders chosen for a
target, then the next 30 days with departures and data loss and **no repair**. 3 seeds × 80 items, 60 random
candidates each.

| Target | Method | Mean predicted | Mean realized | Items meeting target | Holders |
| --- | --- | --- | --- | --- | --- |
| 0.99 | Naive (average first, no departures) | 0.990 | 0.954 | **7 %** | 6.5 |
| 0.99 | Point estimate | 0.990 | 0.994 | 82 % | 9.7 |
| 0.99 | 90 % confidence | 0.993 | 0.996 | **92 %** | 10.6 |
| 0.9 | 90 % confidence | 0.932 | 0.946 | **89 %** | 5.3 |

**Findings.**

- **H1 confirmed.** Predictions are calibrated and slightly conservative.
- **H2 confirmed.** "90 % confidence" means what it says, for about 10 % more holders.
- **H3 confirmed.** The naive method fails almost always.

The uncertainty model is deliberately simple: one Beta per peer on its overall availability, with an effective sample
size of observed time × return rate / 2, applied as a logit shift to the whole profile.

## A6. When to repair

**Setup.** Each item starts at the cheapest set for 0.99 and runs for 60 days with departures, data loss and daily
checks. A new holder must be online to receive a copy. 2 seeds × 25 items.

| Strategy | Mean availability | Items ≥ 0.99 | Worst week | Placements per item |
| --- | --- | --- | --- | --- |
| Fixed count, arbitrary replacement (current) | 0.988 | 48 % | 0.966 | 9.1 |
| Fixed count, greedy replacement | 0.982 | 22 % | 0.958 | 9.6 |
| Eager (replace after 1 h away) | 0.999 | 100 % | 0.998 | **2510** |
| **Predictive (next 7 days, logit margin 0.5)** | **0.995** | **100 %** | **0.987** | **12.6** |

**Findings.**

- **H1 confirmed.** Predictive repair needs 0.5 % of eager repair's placements and keeps every item above target.
  This is Carbonite's lesson in numbers: transient absence is not loss.
- **H2 confirmed.** A fixed count drifts below target. Greedy replacement under a fixed count is even worse, because
  it picks cheap low-availability peers to fill a count rather than to meet a target.

## A7. Durability chain

**Setup.** One year, 200,000 Monte Carlo runs per row.

| Case | Chain | Monte Carlo, random checks | Monte Carlo, fixed checks |
| --- | --- | --- | --- |
| 1 of 3, loss 1 %/day, daily checks, 1-day repair | 4.0e-3 | 4.0e-3 | 2.4e-3 |
| 1 of 3, loss 2 %/day, weekly checks, 2-day repair | 0.32 | 0.33 | 0.17 |
| 2 of 4, loss 2 %/day, daily checks | 0.108 | 0.109 | 0.066 |

**Findings.**

- **H1 confirmed.** Lumping detection and repair into one exponential stage is accurate to within 2 %.
- **H2 confirmed.** With fixed-interval checks the chain is pessimistic by up to 2×, which is the safe side.
- **H3 confirmed.** The third copy matters far more than check frequency. With three copies, going from monthly to
  daily checks moves the yearly loss probability from 0.32 to 0.004.

## Open questions, not settled by these simulations

- **Half-lives.** The forgetting half-life for presence, 14 days in the plan, is untested here. A routine change
  scenario would set it.
- **Departure model.** The gap-survival approach used in A5 and A6 is crude, a single exponential gap scale. It
  worked, but a population Kaplan–Meier curve should be compared.
- **The model itself.** All results depend on the invented fleet. The node's own measurements must replace it, and
  step 35 of the plan repeats these scenarios with TalkSphere's real code.
