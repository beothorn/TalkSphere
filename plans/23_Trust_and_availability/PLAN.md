# Trust and availability engine plan

Roadmap milestone 24. Planned; step 1 (research simulations) is done.

**Goal.** Replace TalkSphere's fixed trust steps and fixed replica count with a small, measured, statistical engine
that answers two questions with numbers instead of guesses:

1. **How much should this node rely on a peer?** Trust, credit limits and holder choice come from what the node has
   observed itself: when the peer is online, whether it kept what it was paid to keep, whether it paid, and how fast it
   answers.
2. **What does it take to keep an item available?** A user or operator states a goal, for example "available 99 % of
   the time over the next 30 days, with 90 % confidence, and lost with probability below one in a million per year".
   The node chooses how many copies to place, at which peers, how often to check them and when to repair, at the
   lowest expected cost. It can also say beforehand what such a goal would cost, or that the peers it knows cannot
   reach it.

This is TalkSphere's own policy, one way to make the decisions CR2SE leaves to each identity. It changes no wire
message, price rule, failure code or CR2SE definition. Everything it computes is a local estimate and is presented as
one, never as a guarantee ([CR2SE Redundancy §4](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/Redundancy.md)).
Pinned at [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5).

**Evidence first.** Every algorithm in this plan was first tested in simplified simulations, outside TalkSphere, in
[research/](../../research/README.md):

- [availability report](../../research/availability/README.md): experiments A1–A7;
- [trust report](../../research/trust/README.md): experiments T1–T6.

Each step below names the experiment that supports it. The research changed the first version of this plan:

| First plan | After research | Evidence |
| --- | --- | --- |
| 168 hour-of-week hazard buckets with session-age effects | 48 weekday/weekend × hour buckets of observed time, plus one return rate per peer | A1 |
| Reed–Solomon coded fragments | Replicas only; coding saves at most 20–40 % and loses once agreements have fixed costs | A4 |
| Evaluate per-holder sealing | Required: with identical copies, checks almost never catch a cheater | T4 |
| Greedy cover with 1-for-1 swaps | Multi-start greedy with 1-for-1 and 2-for-1 swaps (91 % optimal instead of 61 %) | A3 |
| One budgeted exploration slot | Thompson-sampled ranking, protected by a confidence check | T5 |
| Failures remembered 4× longer than successes | 2× (4× excluded honest peers) | T2 |
| Clone thresholds coincidence 0.8 or φ 0.95 | Coincidence ≥ 0.5 and φ ≥ 0.6; never merge households | T6, A2 |
| Deterrence ν ≥ g/(d(V + F)) | The exact condition, solved by bisection (the simple form was 1.6× low) | T4 |
| Wanted-price controller | Future work: not simulated | — |

**What already exists** (milestone 12, [Peer policy](../12_Peer_policy/PLAN.md)):

- an observation table with plain counters per peer;
- trust that moves by fixed steps up to an operator ceiling, and is off by default;
- a fixed `redundancy.target` copy count;
- holder selection that sorts connected candidates by failure count, then trust;
- checks on a fixed staggered interval, and repair only after a copy expires or fails a check;
- a deterministic simulation that runs the real policy code against a modelled fleet.

The research quantifies what this costs:

- The current way of choosing holders, arbitrary among connected peers, costs 4–6× the cheapest set that meets the
  same target (A3).
- A fixed count left half the items below 0.99 after 60 days (A6).

**Scope.**

- In scope:
  - presence, reliability, latency and throughput measurement;
  - availability and durability prediction with stated confidence;
  - cost-optimal holder selection, sealed copies, check scheduling, predictive repair and lapsing;
  - credit exposure limits;
  - commands that report and plan;
  - confirmation of the research results with the real code.
- Out of scope, and listed under [future work](#future-work):
  - erasure coding;
  - the wanted-price controller;
  - opinions from other identities;
  - hedged retrieval.

**Profiles.** Nothing here is required by the CR2SE minimum profile. The default stays `mode: "count"`, which keeps
today's behavior exactly. The engine runs only when `policy.json` selects `mode: "target"`.

## Checklist

- [x] **1.** Prove each algorithm with simplified simulations and record the results in `research/`.
- [ ] **2.** Record the definitions, models, defaults, sources and CR2SE boundaries in a design note.
- [ ] **3.** Add numeric primitives for Beta distributions and sampling with reference-value tests.
- [ ] **4.** Record each watched peer's presence intervals and this node's own running time in a bounded journal.
- [ ] **5.** Keep decayed online and observed time per peer in 48 weekday/weekend hour buckets.
- [ ] **6.** Estimate each peer's hourly profile with shrinkage toward its hour-of-day and overall averages.
- [ ] **7.** Estimate each peer's return rate and predict near-term presence by relaxation from its current state.
- [ ] **8.** Estimate permanent departure from absence lengths and a population departure rate.
- [ ] **9.** Keep per-interaction decayed evidence per peer for retention, loss rate, payment and responsiveness.
- [ ] **10.** Score peers by Beta posterior quantiles with an empirical population prior.
- [ ] **11.** Measure each peer's latency and throughput with decayed log-space estimators.
- [ ] **12.** Merge identities whose presence transitions coincide into one failure domain.
- [ ] **13.** Map scores to Ledger trust through an opt-in rule capped by the operator.
- [ ] **14.** Limit credit exposure to each peer and issuer with an expected-loss budget.
- [ ] **15.** Compute exact availability per future hour, treating each failure domain as one unit.
- [ ] **16.** Report availability at a stated confidence by sampling each peer's uncertainty.
- [ ] **17.** Compute durability over a horizon with a birth–death chain of intact copies.
- [ ] **18.** Estimate the time to retrieve an item of a given size from its holders.
- [ ] **19.** Price each candidate holder by its expected total cost over the horizon.
- [ ] **20.** Select holders with multi-start greedy cover and swap search, then verify the set at the stated confidence.
- [ ] **21.** Check the selection against exhaustive search on small instances in unit tests.
- [ ] **22.** Rank candidates by Thompson samples so newcomers are tried while the confidence check protects the target.
- [ ] **23.** Seal each holder's copy under its own nonce so no holder can answer a check from another's copy.
- [ ] **24.** Choose each copy's check rate from durability cost and the exact deterrence condition.
- [ ] **25.** Schedule checks at random times drawn from a secure source.
- [ ] **26.** Repair when predicted availability for the next week falls below target, with hysteresis.
- [ ] **27.** Let renewals lapse for holders the remaining set does not need.
- [ ] **28.** Persist reliability state in a versioned, bounded, owner-only file that is never silently replaced.
- [ ] **29.** Add validated `policy.json` members for targets, confidence, horizon and model bounds.
- [ ] **30.** Add `node-ctl peer-stats` showing a peer's presence profile and scores with intervals.
- [ ] **31.** Add `node-ctl availability` reporting predicted availability, durability and retrieval time of held items.
- [ ] **32.** Add `node-ctl availability-plan` answering how to reach a requested availability and what it costs.
- [ ] **33.** Apply the engine to the node's own Storage leases with placement and repair.
- [ ] **34.** Choose Messaging and publication hosts from a requested availability.
- [ ] **35.** Repeat the research scenarios in the node simulation with the real code and compare the results.
- [ ] **36.** Exercise presence, scoring, planning, sealing and predictive repair across real node processes.
- [ ] **37.** Write user and technical documentation, measure coverage and update the roadmap.

## Overview

The engine is a pipeline. Each stage is a pure function of the previous one, except for the journal and the effects in
the last stage:

```text
evidence (first-hand only)         estimates                        predictions                  decisions
──────────────────────────         ─────────                        ───────────                  ─────────
presence intervals         ──►  48-bucket profile, return rate ──► P(online) per future hour ─┐
own running time (censoring)    absence and departure model         P(still a member)         ├─► holder ranking and choice (20–22)
check / retrieval outcomes ──►  retention score, loss rate     ──►  P(copy intact)            │   sealed copies (23)
payments, settlements      ──►  payment score                       availability (15)         │   check rate and times (24–25)
pings and transfers        ──►  latency, throughput            ──►  retrieval time (18)       │   repair and lapse (26–27)
co-presence                ──►  failure domains (12)                durability (17)           ┘   trust, credit limits (13–14)
                                                                     at a confidence (16)
```

New code lives in `src/composition/reliability/`, beside `policy/`. It is TalkSphere composition, not a CR2SE module.
Its subfolders follow the pipeline: `presence/`, `evidence/`, `predict/`, `decide/`. The existing `Redundancy` and
`Trust` contracts in [contracts.rs](../../src/composition/policy/contracts.rs) gain target-mode implementations. Their
callers in the replica manager and node composition keep their structure.

## Details

### 1. Prove each algorithm with simplified simulations and record the results in `research/`

Done. Python and numpy only, seeded, one question per script, each with written hypotheses.

- **Availability.** [A1–A7](../../research/availability/README.md): presence estimators, combining holders,
  selection, coding, calibration, repair and durability.
- **Trust.** [T1–T6](../../research/trust/README.md): scoring, forgetting, newcomers and credit, deterrence and
  outsourcing, exploration and clone detection.

Every later step cites its evidence. `research/run_all.sh` regenerates every table, and the scripts stay as a quick
way to test a change to a model before it reaches Rust (step 35).

### 2. Record the definitions, models, defaults, sources and CR2SE boundaries in a design note

Write `docs_technical/reliability/DESIGN.md`. It fixes the definitions:

- **Availability of an item at time t:** the probability that at least one of its copies is retrievable at *t*. A copy
  is retrievable when its holder is a member (has not left for good), is online and reachable by this node, and still
  has the copy intact.
- **Time-average availability over a horizon H:** the mean of the availability over the hours of H. "Available 99 % of
  the time" means this number is at least 0.99.
- **Every-hour availability:** the minimum over the hours of a week.
- **Durability over H:** the probability that the item does not become unrecoverable during H.
- **Confidence:** availability computed at the lower (1 − confidence) quantile of the posterior. A5 showed that this
  meets the target in 89–92 % of items at 90 % confidence.
- **Retrieval time:** the time to fetch the item from the first available holder, and the probability that this
  finishes within a deadline.

It records the models and assumptions:

- the 48-bucket profile;
- relaxation by one return rate;
- a geometric gap scale plus a departure rate;
- independence between failure domains, given the hour;
- exponential loss;
- one exponential stage for detection plus repair.

Each assumption is listed with the research experiment that tested it and the step that confirms it with real code
(step 35).

It records the defaults the research supports: θ = 0.9, failure weight w = 2, B = one fifth of a typical deal, a
repair margin of logit + 0.5, a 7-day prediction window, and confidence 0.9. Each default carries its source.

It sets these boundaries:

- **Local only.** Only first-hand observations are used, and nothing is published.
- **No protocol change.** No CR2SE value changes. Per-holder sealed copies are separate Storage agreements of one
  TalkSphere item (step 23).
- **Private by design.** Presence profiles are personal data. They stay owner-only, are bounded and aged out, and never
  leave the node.

It lists the sources:

- [The Beta Reputation System](https://mn.uio.no/ifi/english/people/aca/josang/publications/ji2002-bled.pdf);
- Storj [reputation](https://pkg.go.dev/storj.io/storj@v1.110.5/satellite/reputation) and
  [node selection](https://gitea.hillion.co.uk/JakeHillion/storj/src/branch/main/docs/blueprints/node-selection.md);
- [The Social Cost of Cheap Pseudonyms](https://presnick.people.si.umich.edu/papers/identifiers/index.html);
- [Traupman 2007](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2007/EECS-2007-75.html) and
  [MeritRank](https://arxiv.org/abs/2207.09950) on Sybils;
- [Understanding Availability](http://iptps03.cs.berkeley.edu/final-papers/availability.pdf) and
  [Replication Strategies for Highly Available P2P Storage](https://www.caida.org/catalog/papers/2002_fudico/fudico2002.pdf);
- [On User Availability Prediction](https://arxiv.org/abs/1404.7688);
- [Understanding Churn](https://www.cs.uoregon.edu/Reports/TR-2005-003.pdf);
- [Pick Two](https://www.usenix.org/conference/hotos-ix/high-availability-scalable-storage-dynamic-peer-networks-pick-two)
  and [Erasure Coding vs. Replication](https://pmg.csail.mit.edu/pubs/IPTPS05-abstract.html);
- [Carbonite](https://www.usenix.org/legacy/event/nsdi06/tech/chun.html) and
  [Glacier](https://www.usenix.org/conference/nsdi-05/glacier-highly-durable-decentralized-storage-despite-massive-correlated-failures);
- [A Practical Guideline to be Lazy](https://hal.archives-ouvertes.fr/inria-00496221);
- [poibin](https://ftp.fau.de/cran/web/packages/poibin/refman/poibin.html);
- [Submodular Cost Submodular Cover](https://arxiv.org/abs/1908.00653);
- [A Tutorial on Thompson Sampling](https://arxiv.org/abs/1707.02038);
- [Inspection and crime prevention](https://arxiv.org/abs/1306.4219);
- [PORs](https://www.arijuels.com/wp-content/uploads/2013/09/JK07.pdf);
- [Balakrishna and Mathew](https://dyuthi.cusat.ac.in/jspui/bitstream/purl/2857/1/Dyuthi-P00400.pdf);
- [The Tail at Scale](https://research.google/pubs/pub40801/).

*Done when:* the note exists, its links resolve and every later step uses its definitions. No code.

### 3. Add numeric primitives for Beta distributions and sampling with reference-value tests

Add `reliability/numeric.rs`:

- **ln Γ:** the Lanczos approximation.
- **Regularized incomplete beta:** Lentz's continued fraction.
- **Beta quantile:** bisection, as in `research/lib/stats.py`. It always terminates inside (0, 1).
- **Samplers:** Gamma by Marsaglia–Tsang, Beta as a ratio of Gammas, and standard normal.
- **Exact at-least-k program,** with grouped units (step 15).
- **A seeded generator:** SplitMix64, moved from `sim/rng.rs` to a shared place.

These are about 250 lines with no unsafe code and no new dependency.

*Tests:*

- values matching `research/lib/stats.py` for the same inputs, as fixed vectors;
- extreme parameters;
- quantile round trips within 1e-10;
- sampler moments within 4 standard errors over 10⁵ draws;
- equal seeds give equal sequences.

### 4. Record each watched peer's presence intervals and this node's own running time in a bounded journal

**Watched peers.** Presence is recorded only for peers this node has a relationship with:

- holders;
- providers of its leases and placements;
- configured contacts;
- peers that fulfilled or requested work in the last 30 days.

There are at most 1024 such peers. A peer nobody watches is *unknown*, not *offline*.

**States.** *Online* means an authenticated connection with this node is live, whichever side opened it. *Offline*
means this node is running and no such connection exists. When this node is not running, the time is *unobserved*.

This censoring rule mattered in A1. With 5 % observer downtime, counting the node's own downtime as the peer being
offline biased every estimate by about −1.7 points. Removing the bias costs nothing.

**Events.** `connected`, `disconnected`, `node_started`, `node_stopping`, and an hourly `heartbeat`, so a crash leaves
an unobserved gap.

**Bitmap.** The journal also keeps a 5-minute presence bitmap per watched peer for the last 7 days. That is 2016 bits
per peer, and step 12 uses it.

*Tests:*

- overlapping connections from both sides;
- restarts and crashes;
- backward clock steps, which are clamped;
- the 1024-peer bound;
- the bitmap, which ages out after 7 days.

### 5. Keep decayed online and observed time per peer in 48 weekday/weekend hour buckets

For each watched peer *i* and bucket *b*, keep online seconds O(i,b) and observed seconds T(i,b). There are 48 buckets:
the hour of day in UTC, for weekdays and for weekends. Both numbers decay with a half-life of 14 days, applied lazily
when the cell is next touched. Population totals per bucket are kept the same way.

**Evidence (A1).** The 48-bucket profile was the best of five estimators from 14 days of history on. It reached a Brier
score of 0.151 against 0.156 for hour of day and 0.195 for one overall fraction. A 168-bucket hour-of-week profile
spread the data too thin. Absolute UTC buckets work for every time zone.

The 14-day half-life is not yet tested by research. Step 35 adds a routine-change scenario that tests it.

*Tests:* intervals split at hour and day boundaries; lazy decay equals eager decay; totals are conserved before decay.

### 6. Estimate each peer's hourly profile with shrinkage toward its hour-of-day and overall averages

The profile estimate is shrunk in stages:

```text
overall(i)  = (O_i + m_pop·τ₀) / (T_i + τ₀)
hourofday(i,h) = (O_ih + overall(i)·τ₁) / (T_ih + τ₁)
p(i,b)      = (O_ib + hourofday(i,hour(b))·τ₂) / (T_ib + τ₂)
```

τ₀, τ₁ and τ₂ are pseudo-time strengths: by default 1 hour, 1 hour and 2 hours. A new peer starts at the population
average and moves toward its own pattern as evidence arrives.

**Evidence (A1).** With 2 days of history, shrinkage cut log loss from 0.84 to 0.51, because estimates of exactly 0 or
1 are punished. With long history it is harmless.

*Tests:* an empty peer returns the population mean; estimates converge on synthetic data; each level moves monotonically.

### 7. Estimate each peer's return rate and predict near-term presence by relaxation from its current state

**Return rate.** Count transitions in each direction and the time spent in each state:

- λ_off = off-transitions / online time;
- λ_on = on-transitions / offline time.

Both get light pseudo-counts. The return rate is r = λ_on + λ_off.

**Prediction for the coming hours:**

```text
p(t) = profile(t) + (s_now − profile(t)) · e^(−r·t)
```

s_now is 1 if the peer is online now and 0 otherwise.

**Evidence (A1).** For the next hour, this cut the Brier score from 0.135 (profile only) to 0.117. A full hazard chain
stepped forward reached 0.110 in the first hour, and was equal after that. One number per peer is enough.

The return rate also gives the effective sample size for step 16: n_eff = observed time × r / 2, about the number of
independent on/off cycles seen.

*Tests:* constant rates reproduce the analytic two-state transient; s_now = profile gives the profile; predictions
never leave [0, 1].

### 8. Estimate permanent departure from absence lengths and a population departure rate

An absence that has lasted *d* days may be a long gap or a departure. Combine:

- S_gap(d): the population share of offline gaps longer than *d*, from completed gaps;
- the departure rate δ: departures per member-day, with a Gamma posterior. A peer absent for more than 14 days counts
  as departed for the estimate.

They combine as:

```text
P(member | absent d) = S_gap(d)·e^(−δd) / (S_gap(d)·e^(−δd) + 1 − e^(−δd))
P(member at future t) = P(member now) · e^(−δt)
```

**Evidence (A5, A6).** This model, with a simple geometric gap scale, gave calibrated 30-day predictions with
departures, and drove predictive repair to 100 % of items above target. The research report lists a population
Kaplan–Meier curve for S_gap as an open comparison.

*Tests:* short absences leave membership near 1; long ones approach 0; the departure rate is recovered on synthetic
fleets.

### 9. Keep per-interaction decayed evidence per peer for retention, loss rate, payment and responsiveness

Per peer, keep:

- **Retention:** conclusive check passes and failures, and verified whole retrievals. Model: Beta.
- **Loss rate:** conclusive losses per copy-day held. Model: Gamma posterior.
- **Payment:** transfers and settlements honored versus refused. Model: Beta.
- **Responsiveness:** answers within the deadline versus timeouts. Model: Beta. It is not trust.

**Forgetting.** Evidence fades **per interaction with that peer**: successes with a half-life of 200 interactions,
failures with 400 (w = 2).

**Evidence (T2).**

- Fading by global time instead kept excluded peers from ever recovering.
- w = 2 cut a milking attacker's cheat rate from 6.4 % to 3.7 % with no honest peer excluded.
- w = 6 excluded every honest peer with 2 % accidental failures.
- Without forgetting, a dying disk went unnoticed for 315 interactions; with it, about 30.

**Sources.** Counts come only from validated protocol results. Inconclusive checks change only responsiveness.

*Tests:* each event updates exactly one model; per-interaction decay; asymmetric half-lives; bounds.

### 10. Score peers by Beta posterior quantiles with an empirical population prior

**Score.** A peer's score is the 5 % quantile of Beta(s + α₀, f + β₀). The prior (α₀, β₀) is fitted to the population
by method of moments, using peers with at least 10 events, with strength capped at 20.

**Newcomers.** A newcomer starts from the prior, and the trading decision (step 14) puts it at the bottom of the
trading range. Shedding a bad record therefore gains nothing (Friedman and Resnick; T3).

**Evidence (T1).** In a young network, this score let in 1.2 % bad peers, against 3.2 % for fixed steps and 5.3 % for
raw ratios. Its chosen peers had the lowest true failure rate, 1.65 %. A plain Beta mean ranks almost as well. The
quantile's real job is the yes/no and limit decisions of steps 13 and 14.

*Tests:* quantiles match step 2's vectors; more data narrows the score; the prior is refitted deterministically.

### 11. Measure each peer's latency and throughput with decayed log-space estimators

Round-trip times come from the existing pings. Throughput comes from transfers of at least 4 KiB. Both use log-normal
running mean and variance with a 3-day half-life, winsorized at ±4 standard deviations. Step 18 uses them. This step is
not a research subject, because it is standard practice.

*Tests:* known log-normal samples are recovered; outliers are bounded; unobserved time is ignored.

### 12. Merge identities whose presence transitions coincide into one failure domain

For pairs of watched peers with at least one day of overlapping bitmap, compute two measures:

- **coincidence:** the smaller, over both directions, of the share of one identity's transitions within ±1 slot of a
  transition of the other;
- **φ:** the correlation of the two bitmaps.

**Rule.** Coincidence ≥ 0.5 **and** φ ≥ 0.6 puts both identities in one domain (union-find), recomputed hourly with
64-bit AND and popcount.

**Never merge on shared outages or network prefixes alone.** Households sharing a weekly 3-hour outage are nearly
independent, and merging them was up to 5× too pessimistic (A2). Prefixes stay a soft tie-breaker, because carrier NAT
puts independent phones behind one prefix.

**Evidence (T6).** The rule flagged 90 % of clones after one day of observation and 99 % after seven, and flagged no
look-alike phones in one time zone and no households. The first plan's thresholds caught only 4–29 % of clones.

*Tests:* the T6 scenarios as unit fixtures, transitive merging, and minimum-overlap handling.

### 13. Map scores to Ledger trust through an opt-in rule capped by the operator

**The rule.** In target mode with `autoTrust` on:

```text
trust = min(ceiling, floor(10⁶ · min(retention and payment scores with evidence)))
```

Below the trading threshold θ = 0.9, trust is set to the probation level, which allows only the small limits of
step 14. It is not zero, so a peer can still recover, as in T2's probation deals.

**Operator values win.** A value set with `node-ctl trust` is pinned until `trust --peer ID --automatic` clears it.

**Default.** `autoTrust` is off by default.

*Tests:* the rule is monotone; the ceiling holds; pinned values never move; turning it off restores today's behavior.

### 14. Limit credit exposure to each peer and issuer with an expected-loss budget

**The limit.** limit_i = B / PD_i, where PD_i is the 95 % upper quantile of the peer's default rate, and B is a budget
per peer, by default one fifth of a typical deal. A total budget Σ PD_i·X_i ≤ B_total caps everything. It applies to:

- prepaid placements;
- bootstrap grants;
- holdings of third-party issuer credits.

A breach is refused before any effect, using the existing refusal reasons.

**Evidence (T3).** With 20 % whitewashing attackers:

- a fixed limit lost 11,794 credits;
- newcomers trusted at the population average let 2.6 % of honest volume be stolen;
- the expected-loss limit with B = 4 earned the most of any open policy (57,819) with 1.6 % stolen.

B trades safety against business.

*Tests:* newcomers get small limits; limits grow with evidence; a defaulting issuer stops being accepted; refusals
happen before charges.

### 15. Compute exact availability per future hour, treating each failure domain as one unit

**Per-copy availability.** For a holder set S and future hour *h*:

```text
a(i,h) = P(member at h) · p(i,h) · e^(−loss_i·t)
```

These come from steps 8, 6–7 and 9.

**One unit per domain.** Holders in one failure domain form one unit with availability max a(i,h). It holds all their
copies; the program in `research/lib/stats.py` supports pieces per unit.

**Item availability.** For replicas, availability is 1 − Π(1 − a) per hour. The grouped exact program covers the
general case. The time-average is the mean over hours; every-hour availability is the minimum over the periodic week.

**Evidence (A2).** Per-hour computation was accurate in every fleet: predicted ÷ realized unavailability 0.99–1.01.
Averaging each peer first claimed four times fewer failures than real for phones in one time zone. Merging clones
corrected a twofold overconfidence.

*Tests:* the A2 two-phone and clone cases as fixtures; agreement with brute force for up to 12 holders.

### 16. Report availability at a stated confidence by sampling each peer's uncertainty

1. Draw M = 200 samples. For each peer, sample its overall availability from Beta(m·n_eff + ½, (1 − m)·n_eff + ½),
   with n_eff from step 7, and apply it as a logit shift to the whole profile.
2. Compute the item's availability for each sample.
3. Report the (1 − confidence) quantile, with the mean beside it.

Seeds come from the item and the hour.

**Evidence (A5).** End to end, with departures and loss and without repair:

- "90 % confidence" met 0.99 in 92 % of items and 0.9 in 89 %;
- the point estimate met it in 72–82 %;
- the naive method met it in 7–12 %.

*Tests:* the quantile approaches the mean with long history; it is lower for a new peer; the result is reproducible.

### 17. Compute durability over a horizon with a birth–death chain of intact copies

**Chain.** States *j* = 0..n are intact copies at distinct domains.

- Down rate j·λ: λ is the loss rate plus the departure rate, at its upper quantile.
- Up rate (n − j)·μ, with 1/μ = 1/ν + R.
  - 1/ν is the mean detection delay from random checks (step 25).
  - R is the observed repair delay.

**Computation.** P(loss within H) by uniformization; the mean time to data loss by one linear solve.

For items this node hosts, durability is the risk after the node itself loses its copy, and the report says so.

**Evidence (A7).** The chain matched Monte Carlo within 2 % for random checks, and was up to 2× pessimistic for
fixed-interval checks. A third copy mattered far more than check frequency.

*Tests:* closed form for n = 2; the A7 table as fixtures; more copies, more checks or faster repair always help.

### 18. Estimate the time to retrieve an item of a given size from its holders

For each holder online in a sample, its time is RTT + size / throughput. The item's time is the fastest available
holder. Using step 16's samples, report the median, the 90th percentile and P(time ≤ deadline).

*Tests:* order statistics match brute force; offline holders are excluded.

### 19. Price each candidate holder by its expected total cost over the horizon

**Cost of a holder over H:**

- placement price;
- expected renewals;
- expected checks ν·H at the check price;
- expected replacement: P(loss or departure within H) × a placement price;
- PD × prepaid credit.

All prices are the exact quoted terms. Credits of different issuers are converted by operator-set `creditValues`
(default 1). An unknown issuer refuses comparison.

*Tests:* the cost is monotone in each input; conversion is exact.

### 20. Select holders with multi-start greedy cover and swap search, then verify the set at the stated confidence

**Greedy cover.** It adds the candidate with the largest availability gain per unit cost until the target is met. For
an average target the gain function is mean_h(1 − Π(1 − a)). For an every-hour target it is
Σ_h min(W, Σ −ln(1 − a)). Both are monotone submodular, so greedy carries Wolsey's 1 + ln(…) guarantee.

**Multi-start.** Repeat from the empty set, from each of the 8 best single candidates, and from the 2 cheapest.

**Local search.** Each run then drops members that are not needed, tries 1-for-1 swaps with cheaper outsiders, and
replaces any two members by one cheaper outsider. The cheapest result wins.

**Constraints.**

- At most one holder per failure domain.
- Candidates are prefiltered to the best 64.
- Durability and retrieval time are checked afterwards, and the cheapest additions fix them.
- Finally the set is verified at the requested confidence (step 16), and holders are added until it passes.

**Evidence (A3).**

| Algorithm | Optimal | Mean cost ÷ optimum |
| --- | --- | --- |
| Plain greedy | 27 % | 1.41 |
| Greedy + 1-for-1 swaps | 76 % | 1.04 |
| This step | **91 %** | **1.02** |

On full markets, today's arbitrary choice cost 4–6× more. An every-hour target picked phones in 5 time zones out of
6 holders.

*Tests:* fixtures from A3; feasibility whenever a feasible set exists; deterministic output; domain constraint.

### 21. Check the selection against exhaustive search on small instances in unit tests

A test-only exhaustive solver for instances of up to 12 candidates runs on 300 seeded random instances, mixing both
target kinds.

*Done when:* step 20 is optimal in at least 88 % of instances, with a mean cost ratio of at most 1.04 and a worst case
below 2. Those are research figures with a small margin, and the test reports them.

### 22. Rank candidates by Thompson samples so newcomers are tried while the confidence check protects the target

**Ranking.** Before step 20 runs, candidates are ranked using one posterior sample each instead of their means: a
sampled availability, from step 16's distribution, and a sampled retention score, from the population-prior Beta.
Greedy then chooses among them as usual.

**Protection.** Step 16's confidence check still decides whether the set is good enough, so exploring never weakens
the guarantee. It only changes which peers get a chance.

**Evidence (T5).** When a node's few known peers degraded, never exploring lost 28.1 copies a year, and one exploration
slot lost 25.2. Thompson ranking lost 16.4, even though 56 % of its placements went to newcomers: a lost replica is
cheap, and learning is valuable.

*Tests:* with sampling disabled, step 20's result is unchanged; newcomers are eventually chosen; seeded runs are
reproducible.

### 23. Seal each holder's copy under its own nonce so no holder can answer a check from another's copy

**The rule.** Each replica is sealed with the node's data key under a nonce derived from the item and the holder. Each
copy's bytes are then unique, and the node keeps the item, so repair and checks cost the same as now.

**Evidence (T4).** With identical copies, a holder that deleted its copy answers a check by fetching the byte from
another holder that is online:

- with 3 other holders online 90 % of the time, a check catches it 0.1 % of the time, and no check rate deters;
- per-holder sealing restores detection to 1, so one check every 37 days already deters.

**The CR2SE consequence.** Storage replicas are defined as identical bytes with one `contentHash`
([Redundancy §3](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/Redundancy.md#3-service-specific-identity)).
The replica report therefore describes these as independent Storage agreements protecting one TalkSphere item, each
with its own hash, and never claims they are CR2SE replicas of one object. The redundancy states keep their meaning:
at least two confirmed agreements at distinct domains.

A user's own `store --encrypt` already seals each copy with a fresh envelope. Messaging and publication placements are
signed and identical by design, and stay so.

*Tests:* copies differ byte for byte; each decrypts with the node key; checks compare against the right holder's
bytes; a simulated outsourcing holder fails checks; existing items keep working; backup and restore keep the nonce
derivation.

### 24. Choose each copy's check rate from durability cost and the exact deterrence condition

The check rate ν is the larger of two rates, clamped to [1/maxCheckSeconds, 1/minCheckSeconds].

**ν_cost** minimizes n·ν·c_check + V·P_loss(H; ν)/H, using step 17, by golden-section search on log ν over a pre-scanned
grid.

**ν_deter** is the smallest ν satisfying the exact condition:

```text
g·(1 − e^(−νdL))/(νd) − F·(1 − e^(−νdL)) ≤ L·(g − s)
```

The symbols are:

- *g*: what the holder is paid per day;
- *s*: its storage cost, conservatively *g*/2;
- *L*: the remaining contract length;
- *d* = 1: copies are sealed per holder (step 23);
- *F* = 0: no standing penalty is assumed.

The condition is solved by bisection.

**Evidence (T4, A7).**

- The exact condition matched simulation. The simple form of the first plan was 1.6× too low.
- Deterrence needs only about one check a month, so durability usually decides the rate.
- With three copies, daily instead of monthly checks moved the yearly loss probability from 0.32 to 0.004.

*Tests:* the T4 thresholds as fixtures; the rate is monotone in its inputs; bounds; deterministic output.

### 25. Schedule checks at random times drawn from a secure source

Inter-check times are exponential at rate ν, drawn with `getrandom`. That has two effects:

- **Unpredictable.** A holder cannot be ready only at check times.
- **Memoryless.** The detection delay is exactly exponential, as step 17 assumes; A7 showed fixed intervals would make
  the chain inexact.

The existing rules stay: retry delay, the cap of four paid operations per pass, renewals before checks, and
inconclusive results never treated as failures. Count mode keeps the deterministic schedule.

*Tests:* inter-check times have mean 1/ν with an injected deterministic source; minimum spacing; no clustering.

### 26. Repair when predicted availability for the next week falls below target, with hysteresis

**Trigger.** On every maintenance pass and presence change, predict the item's availability over the next 7 days from
current states, with steps 7, 8 and 15. A holder who is away counts with its chance of returning. Confirmed losses and
holders believed departed are dropped.

**Action.** Below target, add holders by gain per cost among peers online now, until availability reaches target_high,
where logit(target_high) = logit(target) + 0.5. Repairs per item are rate-limited.

**Evidence (A6).** Over 60 days with departures and loss:

| Strategy | Items ≥ 0.99 | Placements per item |
| --- | --- | --- |
| Predictive repair | **100 %** | **12.6** |
| Eager repair | 100 % | 2510 |
| Fixed count | 48 % | 9.1 |

This is Carbonite's rule in numbers: absence is not loss.

*Tests:* a short absence triggers nothing; a long absence of several holders triggers one repair; no oscillation; the
rate limit holds during an outage.

### 27. Let renewals lapse for holders the remaining set does not need

When a renewal is due, renew only if the holder is needed for a target, or if its marginal value V·(A(S) − A(S without
i)) exceeds the renewal cost. Otherwise let it lapse. A6's predictive sets grew to about 7 holders where 5 sufficed at
the start. Lapsing returns that margin once departures have been replaced.

*Tests:* an over-provisioned set sheds holders to the target; a set exactly at the target renews everything; a lapse
never takes a set below target_high.

### 28. Persist reliability state in a versioned, bounded, owner-only file that is never silently replaced

Write `reliability.json` the same way as the [observation store](../../src/composition/node/observation_store.md):

- strict `version: 1`;
- atomic write;
- owner-only permissions;
- `Corrupt` handling, never overwritten silently.

**Contents.**

- Watched peers keep profiles, rates, bitmaps and evidence; other peers keep only counters.
- Values are stored as fixed-point integers.
- The file is bounded at 4 MiB. 1024 peers × (48 × 2 numbers + 252 bytes + evidence) fits easily.
- Idle profiles are dropped after 90 days.

Node backups do not include it.

*Tests:* round trip, bounds, refusal of unknown members and corruption, and crash loss limited to unflushed events.

### 29. Add validated `policy.json` members for targets, confidence, horizon and model bounds

Add a `reliability` section. Every member is optional, finite and validated.

| Member | Default | Range | Source |
| --- | --- | --- | --- |
| `mode` | `"count"` | `"count"`, `"target"` | |
| `availabilityTarget` | 0.99 | 0.5..0.999999 | |
| `availabilityMode` | `"average"` | `"average"`, `"everyHour"` | A3 |
| `durabilityTarget` (per year) | 0.999999 | 0.9..1 − 10⁻¹² | A7 |
| `confidence` | 0.9 | 0.5..0.999 | A5 |
| `horizonSeconds` | 2592000 | 1 hour..1 year | |
| `repairWindowSeconds` | 604800 | 1 hour..horizon | A6 |
| `repairMarginLogit` | 0.5 | 0..5 | A6 |
| `presenceHalfLifeSeconds` | 1209600 | 1 day..1 year | open; step 35 |
| `successHalfLife`, `failureWeight` | 200, 2 | 10..10⁶, 1..4 | T2 |
| `tradingThreshold` | 0.9 | 0.5..0.999 | T2 |
| `autoTrust` | false | | |
| `exposurePerPeer`, `exposureTotal` | one fifth of the wanted price, 100 × that | per-peer ≤ total | T3 |
| `minCheckSeconds`, `maxCheckSeconds` | 600, 2592000 | 60..1 year, min ≤ max | T4, A7 |
| `maxHolders` | 32 | 1..64 | |
| `itemValue` | 10000 | 1..2⁶⁴−1 | |
| `creditValues` | `{}` | issuer ID → positive integer | |

Update the [parameter reference](../../docs_technical/policy/PARAMETERS.md), `talksphere help policy` and the CLI tests
together.

*Tests:* the bounds and cross-member rules; the defaults reproduce count mode exactly.

### 30. Add `node-ctl peer-stats` showing a peer's presence profile and scores with intervals

`node-ctl peer-stats --peer ID` prints JSON and contacts no one. It reports:

- **Presence:** observed hours, the 24-hour weekday and weekend profiles with intervals, the return rate, P(member)
  and last seen.
- **Scores:** retention, payment and responsiveness, as quantile and mean with evidence counts.
- **Rates:** loss rate.
- **Performance:** latency and throughput medians and 90th percentiles.
- **Relationships:** failure-domain mates, exposure and limit, and whether trust is pinned.

Peer text never appears.

*Tests:* the output shape, unknown peers, and CLI help.

### 31. Add `node-ctl availability` reporting predicted availability, durability and retrieval time of held items

`node-ctl availability [--item ID | --lease HEX | --placement HEX]` prints:

- observed state, as in `replicas`;
- predicted time-average and every-hour availability, at confidence and as means;
- durability and the mean time to data loss;
- retrieval-time median and 90th percentile;
- the next week's prediction, which triggers repair;
- each holder's marginal contribution.

Every value is labelled as a prediction.

*Tests:* the output shape, and agreement with the library on a fixed state.

### 32. Add `node-ctl availability-plan` answering how to reach a requested availability and what it costs

```text
node-ctl availability-plan --size BYTES --target 0.99 [--every-hour] [--durability 0.999999]
                           [--confidence 0.9] [--horizon-seconds N] [--within SECONDS]
                           [--candidates holders|providers|ID,...]
```

It contacts no one and spends nothing. It returns the chosen holders and the reason each was chosen, with:

- predicted availability, both conservative and mean;
- durability;
- retrieval-time probability;
- expected credits per day.

It also shows the cost of the next "nine" (0.999 if 0.99 was asked). When the target is unreachable it says so, with
the best achievable value and how many median-like peers would be needed.

*Tests:* feasible and infeasible cases, determinism, and the cost of the next nine.

### 33. Apply the engine to the node's own Storage leases with placement and repair

`node-ctl store-target --file FILE --target 0.99 [...] --max-spend N`:

1. plans as step 32 does, among fetched providers;
2. stores each sealed copy as an individual `store --encrypt`, each validated, journaled and charged once;
3. records them as one TalkSphere item in the lease catalog;
4. maintains the item with steps 24–27 within a daily spending bound.

Node backup gains the item grouping.

*Tests:* library and process tests, in which a provider leaves and repair places a replacement within the bound.

### 34. Choose Messaging and publication hosts from a requested availability

`message-send`, `page-publish` and `feed-post` gain `--target P [--confidence C]` as an alternative to `--via`. Hosts
are chosen with step 20, and the prediction is reported beside each result. There is no automatic repair: placements
are signed by their publisher.

*Tests:* host choice on fixed states; `--via` and `--target` are mutually exclusive; help is updated.

### 35. Repeat the research scenarios in the node simulation with the real code and compare the results

Add the research fleet to the [node simulation](../../src/composition/node/sim/mod.md):

- routines in time zones;
- persistent sessions;
- departures and data loss;
- clones and households;
- milkers, whitewashers and outsourcing holders.

Then rerun A2, A3, A5, A6, T2, T3, T4 and T6 with TalkSphere's real estimators, selection, sealing, scheduling and
repair.

*Done when:*

- each key figure is within its research value's tolerance, recorded per figure, for example A5 coverage 88 % or more
  at 90 % confidence;
- a new routine-change scenario has chosen the presence half-life.

Results go to `docs_technical/reliability/SIMULATIONS.md`. A disagreement is investigated in both the Rust code and
the Python model before anything is tuned.

### 36. Exercise presence, scoring, planning, sealing and predictive repair across real node processes

Add a `reliability_process` test with real nodes and the test clock offset:

- scheduled connections show matching `peer-stats` profiles;
- a failing holder loses automatic trust while pinned peers keep theirs;
- `availability-plan` gives a feasible plan;
- `store-target` places it with distinct sealed bytes per holder;
- a provider leaves and predictive repair replaces it within the bound;
- `reliability.json` survives a restart, and a corrupted file is refused.

### 37. Write user and technical documentation, measure coverage and update the roadmap

- **User docs.** Add `docs_user/availability.md`: what the numbers mean, how to ask for a target, how to read
  `availability-plan`, and why "99 %" is a prediction. Link it from the user guide.
- **Technical docs.** `docs_technical/reliability/` holds the design note, the simulations and the acceptance evidence,
  and links `research/`.
- **Contract files.** A companion `.md` for every new public Rust file and a README for the new folder.
- **CLI.** Help for every new command and option, with tests.
- **Coverage.** Above 80 %, measured by [docs_technical/coverage.md](../../docs_technical/coverage.md).
- **Checks.** All the required checks pass.
- **Roadmap.** Mark milestone 24 complete in [the roadmap](../PLAN.md) only then.

## Risks and limits

- **Local view.** The node knows only what it observed. A peer rarely reachable from here is rarely available to this
  node, which is the right answer for this node.
- **Hidden correlation.** Correlation that presence does not show stays: two servers in one data centre with
  independent presence. Users needing that protection choose providers they know are independent, as CR2SE Redundancy
  says.
- **Model dependence.** The research fleet is invented. Comparisons between algorithms are robust; absolute numbers are
  not. Step 35 checks the real code against the same scenarios, and the node's own data replaces the model in use.
- **Adversaries.**
  - A milker can cheat on up to roughly (1 − θ)/w of its interactions while staying trusted (T2). That is about 4 %
    with the defaults, and exposure limits bound what it gains (T3).
  - Colluding operators of real, independent machines are not caught by presence, only bounded by exposure limits.
  - Whitewashing gains nothing beyond B per identity.
  - Outsourcing is defeated by sealing (step 23).
- **Privacy.** Presence profiles describe routines. They stay owner-only, are bounded and aged out, are excluded from
  backups and are never published.

## Future work

These are recorded here so they are not lost. They are not part of this milestone.

- **Erasure coding.** A4 found 20–40 % savings only when per-agreement costs are negligible, and losses otherwise.
  Revisit if CR2SE agreements become cheap or items grow beyond 16 KiB.
- **The wanted-price controller.** A bounded tâtonnement on `creditsPerObject` was not simulated. It needs its own
  research experiment first.
- **Richer presence models.** Session-age hazards and 168-bucket profiles gave little or nothing in A1. Revisit with
  real data.
- **Opinions from others.** Use Discovery trust records through a personalized, capped method, never above first-hand
  thresholds ([Traupman](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2007/EECS-2007-75.html),
  [MeritRank](https://arxiv.org/abs/2207.09950)).
- **Faster retrieval.** Hedged retrieval ([The Tail at Scale](https://research.google/pubs/pub40801/)).
