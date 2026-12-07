# Trust research

How should a node decide whom to rely on, how much credit to extend, how often to check and how to keep newcomers and
fake identities from exploiting it? Six simplified simulations. Results were recorded on 2026-12-07 with the scripts
in [sims/](sims/), and the full tables are in [results/](results/).

## Summary

| # | Question | Answer | Status of the hypothesis |
| --- | --- | --- | --- |
| [T1](results/t1_scoring.md) | How to score a record? | Any smoothed Bayesian score ranks well. A Beta quantile with a population prior is best when history is scarce. Raw ratios and fixed steps are worse. | Partly confirmed: the quantile matters for thresholds more than for ranking |
| [T2](results/t2_forgetting.md) | How should evidence fade? | Per interaction, with failures remembered about twice as long as successes, and threshold 0.9. Stronger asymmetry excludes honest peers. | Revised: asymmetry must be mild |
| [T3](results/t3_newcomers_and_credit.md) | How to treat newcomers and credit? | An expected-loss credit limit, limit = B / PD with a pessimistic newcomer prior, keeps theft small while honest newcomers still get business. B is the dial. | Confirmed |
| [T4](results/t4_checks.md) | How often to check, and do identical copies matter? | Deterrence needs about one check a month. With identical copies, checks barely deter, because a cheater answers from another holder's copy. Each holder's copy must be sealed differently. | Confirmed, decisive |
| [T5](results/t5_exploration.md) | How to learn about newcomers? | Rank by Thompson samples. Never exploring keeps the node stuck with peers that degrade; full Thompson ranking lost 42 % fewer copies than never exploring. | Revised: one exploration slot is too timid |
| [T6](results/t6_clone_detection.md) | Can one machine behind many identities be spotted? | Yes. Coincident on/off transitions catch 90 % of clones in a day and 99 % in a week, with no false flags on look-alike phones or households. | Confirmed after fixing the thresholds |

**The recommended trust design is small:**

- **Scores.** Beta posterior quantiles with an empirical population prior.
- **Forgetting.** Per interaction, with a failure half-life twice the success half-life.
- **Newcomers and credit.** Start at the trading threshold; credit limits = B / PD.
- **Copies.** Sealed per holder, checked at the exact deterrence rate or more.
- **Exploration.** Thompson-sampled ranking inside a confidence check.
- **Clones.** Detected by transition coincidence.

## T1. Scoring a record

**Setup.** Good peers keep data in 97–99.9 % of checks, bad peers in 50–90 %. The node picks the best-scored peers.

| Score | Bad peers chosen (rich history) | Bad peers chosen (young network) | True failure rate of chosen (young) |
| --- | --- | --- | --- |
| Fixed steps (current shape) | 0.5 % | 3.2 % | 2.08 % |
| Success ratio | 4.5 % | 5.3 % | 2.76 % |
| Beta mean | 0.0 % | 1.5 % | 1.74 % |
| Wilson lower bound | 0.0 % | 2.2 % | 1.87 % |
| Beta 5 % quantile | 0.0 % | 1.8 % | 1.80 % |
| **Beta 5 % quantile + population prior** | **0.0 %** | **1.2 %** | **1.65 %** |

**Findings.**

- **H1 confirmed for the raw ratio.** It picks lucky newcomers: 44 % of its picks had fewer than 5 checks.
- **H2 confirmed:** lower bounds never let bad peers in when history is rich.
- **The Beta mean is nearly as good for ranking.** The quantile's real job is the yes/no and credit-limit decisions
  (T2, T3), where "how sure" matters.
- **H3 confirmed.** Fixed steps saturate at the ceiling, after which a 90 % peer and a 99.9 % peer look the same.

## T2. Forgetting

**Setup.** The node deals while the score is at least θ. A *milker* cheats whenever it can stay above θ. An *honest*
peer fails by accident. A *degrading* peer's disk starts failing halfway.

| θ | Failure weight w | Milker cheats on | Honest (2 % failures) excluded | Deals to exclude a degrading peer |
| --- | --- | --- | --- | --- |
| 0.9 | No forgetting | 8.7 % | 0 % | 315 |
| 0.9 | 1 (symmetric, half-life 200 deals) | 6.4 % | 0 % | 36 |
| **0.9** | **2** | **3.7 %** | **0 %** | **30** |
| 0.9 | 3 | 2.7 % | 0.7 % | 27 |
| 0.95 | 1 | 2.4 % | 39 % | 10 |
| 0.9 | 6 (half-lives 50 / 300) | 0.6 % | 100 % | 1 |

**Findings.**

- **H1 confirmed: the threshold sets the tolerated cheat rate.** A milker cheating less often than 1 − θ looks
  exactly like an honest peer with that failure rate. No score can separate them. The remaining defence is economic
  (T3).
- **H2 revised.** Asymmetric forgetting cuts milking roughly in proportion to the weight. But w = 6, as first planned
  (90 days for successes, 365 for failures), excluded every honest peer with 2 % accidental failures. **w = 2 is the
  balance.**
- **H3 confirmed.** Without forgetting, a long good record hides a dying disk for 315 deals; with forgetting, about 30.
- **An implementation detail that matters.** Evidence must fade per interaction with that peer, not per unit of global
  time. The first version faded excluded peers' evidence while they waited, and no one ever recovered.

## T3. Newcomers, whitewashing and credit limits

**Setup.** The node prepays 20-credit deals. 20 % of newcomers are attackers. They build a record honestly, take the
prepaid credits and come back as a new identity at no cost. 20,000 requests.

| Policy | Node's net credits | Stolen | Honest volume | Stolen per credit of honest volume |
| --- | --- | --- | --- | --- |
| Fixed limit for everyone | **−11,794** | 73,315 | 323,505 | 0.227 |
| Newcomers start at the population average | 41,701 | 6,485 | 249,380 | 0.026 |
| Expected-loss limit, B = 1 | 34,989 | 1,246 | 176,889 | 0.007 |
| **Expected-loss limit, B = 4** | **57,819** | 4,723 | 291,696 | **0.016** |
| (Closed club of 40 known peers: reference only) | 75,266 | 0 | 395,560 | 0 |

**Findings.**

- **H1 confirmed.** A fixed limit makes whitewashing the winning strategy, and the node loses money.
- **H2 confirmed.** With limit = B / PD, where PD is the 95 % upper quantile of the default rate and newcomers start
  from Beta(1, 1), an identity can only steal in proportion to the honest work it did first. B trades safety against
  business. B = 4, a fifth of a typical deal, gave the best net result among open policies.

This is Friedman and Resnick's "pay your dues" made quantitative.

## T4. Checks that deter, and the outsourcing problem

**Setup.** A holder is paid 1 credit a day for 60 days and storing costs it 0.5 a day.

**Results.**

- **Exact threshold.** Cheating stops paying above about 0.027 checks a day, one every 37 days. With a penalty of 20
  for being caught, the threshold is 0.0135 a day. The simple formula of the first plan, ν ≥ g/(d(V + F)),
  underestimated the threshold by 1.6× because it ignores the cheater's saved storage cost. The exact condition is one
  line and solves by bisection:

  ```text
  g·(1 − e^(−νdL))/(νd) − F·(1 − e^(−νdL)) ≤ L·(g − s)
  ```

- **Outsourcing.** If all holders store identical bytes, a cheater fetches the checked byte from any other holder that
  is online:

  | Other holders | Each online | Detection per check | Checks a day needed |
  | --- | --- | --- | --- |
  | 1 | 40 % | 0.60 | 0.044 |
  | 6 | 40 % | 0.046 | 0.57 |
  | 3 | 90 % | 0.001 | **31** (impossible) |
  | Sealed per holder | | **1.0** | **0.027** |

**Findings.**

- **H1 confirmed, with the exact formula.** Deterrence needs few checks. Durability (A7) needs more, so in practice the
  durability-optimal rate is the binding one.
- **H2 confirmed, and it is the most important trust result.** The better replicated an item is, the easier it is to
  cheat on it. Sealing each holder's copy under its own nonce restores full detection at no repair cost, because the
  node keeps the original. This becomes a required step of the plan, not an evaluation.

## T5. Exploration

**Setup.** Each day the node keeps an item at 5 holders out of 100. Only 6 candidates have a record; halfway, 4 of
them silently start losing copies.

| Policy | Copies lost in a year | Placements at newcomers |
| --- | --- | --- |
| Conservative score only | 28.1 | 0 % |
| Posterior mean only | 28.1 | 0 % |
| Conservative + 1 Thompson slot | 25.2 | 18 % |
| Population prior + 1 Thompson slot | 19.8 | 27 % |
| **Thompson ranking** | **16.4** | 56 % |
| (Oracle) | 3.6 | |

**Findings.**

- **H1 confirmed.** Never exploring leaves the node stuck with degrading peers.
- **H2 refuted: one exploration slot learns too slowly.** Full Thompson ranking lost the fewest copies even though more
  than half of its placements went to newcomers. Losing one copy of a replicated item is cheap, and learning is
  valuable.
- **Recommended design.** Rank candidates by Thompson samples from population-prior posteriors, then verify the chosen
  set at the requested confidence (A5) and add holders if needed. The confidence check, not a timid ranking, protects
  the target.

## T6. One machine behind many identities

**Setup.** Clones change state within one 5-minute slot of each other and differ in 1 % of slots. The hard negatives
are look-alike phones in the same time zone and household pairs.

| Days observed | Rule | Clones flagged | Look-alike phones flagged | Households flagged |
| --- | --- | --- | --- | --- |
| 1 | coincidence ≥ 0.5 and φ ≥ 0.6 | 90 % | 0 % | 0 % |
| 3 | same | 96 % | 0 % | 0 % |
| 7 | same | 99 % | 0 % | 0 % |
| 7 | φ ≥ 0.95 (first plan) | 4 % | 0 % | 0 % |
| 7 | coincidence ≥ 0.8 (first plan) | 29 % | 0 % | 0 % |

**Findings.**

- **H1 confirmed with corrected thresholds.** The first plan's thresholds were far too strict: a 1 % jitter already
  drops coincidence below 0.8. Coincidence ≥ 0.5 together with φ ≥ 0.6 works within a day.
- **H2 confirmed.** Households are not flagged, which is correct per A2.

## Open questions, not settled by these simulations

- **The price controller.** The wanted-offering price controller was not simulated, so it moves to future work.
- **Colluding rings.** Several real machines whose operators cooperate are not caught by presence. Only exposure
  limits (T3) bound the damage.
- **Defaults.** The tuned defaults suit this model: θ = 0.9, w = 2, B = a fifth of a typical deal. The node's real
  data should confirm them.
