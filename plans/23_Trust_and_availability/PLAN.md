# Trust and availability engine plan

Roadmap milestone 24. Planned; not started.

**Goal.** Replace TalkSphere's fixed trust steps and fixed replica count with a measured, statistical engine that
answers two questions with numbers instead of guesses:

1. **How much should this node rely on a peer?** Trust, credit limits and holder choice come from what the node has
   observed itself: when the peer is online, whether it kept what it was paid to keep, whether it paid, and how fast it
   answers.
2. **What does it take to keep an item available?** A user or operator states a goal, for example "available 99 % of
   the time over the next 30 days, with 90 % confidence, and lost with probability below one in a million per year".
   The node chooses how many copies or coded fragments to place, at which peers, how often to check them and when to
   repair, at the lowest expected cost. It can also say beforehand what such a goal would cost, or that the peers it
   knows cannot reach it.

This is TalkSphere's own policy, one way to make the decisions CR2SE leaves to each identity. It changes no wire
message, price rule, failure code or CR2SE definition. Everything it computes is a local estimate and is presented as
one, never as a guarantee ([CR2SE Redundancy §4](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/Redundancy.md)).
Pinned at [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5).

**What already exists** (milestone 12, [Peer policy](../12_Peer_policy/PLAN.md)):

- an observation table with plain counters per peer (connections, contributions, checks passed and failed, refusals,
  failures);
- trust that moves by fixed steps up to an operator ceiling, and is off by default;
- a fixed `redundancy.target` copy count;
- holder selection that sorts connected candidates by failure count, then trust;
- checks on a fixed staggered interval, and repair only after a copy expires or fails a check;
- a deterministic simulation that runs the real policy code against a modelled fleet.

The [first simulations](../../docs_technical/policy/SIMULATIONS.md) show why this is not enough. On a flaky fleet,
reaching 99 % needed 15 copies. On a very flaky fleet even 20 copies reached only 65 %. A fixed count cannot know this
in advance, and it spends the same on a reliable fleet as on a bad one.

**Scope.**

- In scope:
  - presence, reliability, latency and throughput measurement;
  - availability and durability prediction with stated confidence;
  - cost-optimal holder selection, check scheduling, repair and lapsing;
  - Reed–Solomon coded fragments;
  - credit exposure limits;
  - a price controller for the wanted offering;
  - commands that report and plan;
  - simulation calibration.
- Out of scope, and listed under [future work](#future-work):
  - trust learned from other identities' published opinions;
  - regenerating codes;
  - hedged retrieval in production.

**Profiles.** Nothing here is required by the CR2SE minimum profile. The default stays `mode: "count"`, which keeps
today's behavior exactly. The engine runs only when `policy.json` selects `mode: "target"`.

## Checklist

- [ ] **1.** Record the definitions, models, sources and CR2SE boundaries in a design note.
- [ ] **2.** Add numeric primitives for Beta and Gamma distributions with reference-value tests.
- [ ] **3.** Record each watched peer's presence intervals and this node's own running time in a bounded journal.
- [ ] **4.** Accumulate time-decayed exposure and transition counts per hour-of-week bucket.
- [ ] **5.** Estimate online and offline hazards per bucket with Gamma posteriors shrunk through a bucket hierarchy.
- [ ] **6.** Let hazards depend on time since the last change so session lengths need not be exponential.
- [ ] **7.** Check the presence model against observed session lengths and report a fit score.
- [ ] **8.** Predict each peer's chance of being online at every future hour from its current state.
- [ ] **9.** Estimate permanent departure from a population survival curve of absences.
- [ ] **10.** Keep time-decayed evidence per peer for retention, loss rate, payment and responsiveness.
- [ ] **11.** Score peers by conservative posterior quantiles with a population prior and a pessimistic newcomer prior.
- [ ] **12.** Measure each peer's latency and throughput with decayed log-space estimators.
- [ ] **13.** Merge identities that go online and offline together into one failure domain.
- [ ] **14.** Map scores to Ledger trust through an opt-in rule capped by the operator.
- [ ] **15.** Limit credit exposure to each peer and issuer with an expected-loss budget.
- [ ] **16.** Compute exact k-of-n availability per future hour, counting each failure domain once.
- [ ] **17.** Report availability at a stated confidence by sampling the posteriors.
- [ ] **18.** Compute durability over a horizon with a birth–death chain of intact copies.
- [ ] **19.** Estimate the time to retrieve an item of a given size from its holders.
- [ ] **20.** Price each candidate holder by its expected total cost over the horizon.
- [ ] **21.** Select holders that meet the targets at least cost with greedy submodular cover and swap search.
- [ ] **22.** Check the greedy selection against exhaustive search on small instances.
- [ ] **23.** Add one budgeted exploration holder chosen by Thompson sampling.
- [ ] **24.** Choose each copy's check rate from check cost, loss rate and the deterrence condition.
- [ ] **25.** Schedule checks at random times drawn from a secure source.
- [ ] **26.** Evaluate sealing each holder's copy differently against outsourced answers and record the decision.
- [ ] **27.** Repair when predicted availability for the next window falls below target, with hysteresis.
- [ ] **28.** Let low-value holders' renewals lapse when the remaining set still meets every target.
- [ ] **29.** Decide and record how Reed–Solomon coding is provided.
- [ ] **30.** Encode sealed items into k-of-n fragments with systematic Reed–Solomon and test vectors.
- [ ] **31.** Store fragments as separate leases and report them without overstating CR2SE redundancy.
- [ ] **32.** Choose code parameters and holders together at least cost.
- [ ] **33.** Adjust the wanted offering price with a bounded supply-and-demand controller.
- [ ] **34.** Persist reliability state in a versioned, bounded, owner-only file that is never silently replaced.
- [ ] **35.** Add validated `policy.json` members for targets, confidence, horizon and model bounds.
- [ ] **36.** Add `node-ctl peer-stats` showing a peer's presence profile and scores with intervals.
- [ ] **37.** Add `node-ctl availability` reporting predicted availability, durability and retrieval time of held items.
- [ ] **38.** Add `node-ctl availability-plan` answering how to reach a requested availability and what it costs.
- [ ] **39.** Apply the engine to the node's own Storage leases with placement and repair.
- [ ] **40.** Choose Messaging and publication hosts from a requested availability.
- [ ] **41.** Extend the simulation with realistic churn, time zones, correlated domains, departures, cheaters and Sybil clusters.
- [ ] **42.** Show in simulation that predicted availability is calibrated against realized availability.
- [ ] **43.** Compare cost with the fixed-count policy at equal realized availability and record the results.
- [ ] **44.** Exercise presence, scoring, planning and predictive repair across real node processes.
- [ ] **45.** Write user and technical documentation, measure coverage and update the roadmap.

## Overview

The engine is a pipeline. Each stage is a pure function of the previous one, except for the journal and the effects in
the last stage:

```text
evidence (first-hand only)          estimates (posteriors)            predictions                  decisions
──────────────────────────          ──────────────────────            ───────────                  ─────────
presence intervals         ──►  online/offline hazards per hour ──► P(online) per future hour ─┐
own running time (censoring)    departure survival curve            P(still a member)         ├─► holder selection (21–23)
check / retrieval outcomes ──►  loss rate, retention score     ──►  P(copy intact)            │   check rate (24–25)
payments, settlements      ──►  payment score                       availability k-of-n (16)  │   repair and lapse (27–28)
pings and transfers        ──►  latency, throughput            ──►  retrieval time (19)       │   code parameters (32)
co-presence, prefixes      ──►  failure domains (13)                durability (18)           ┘   trust, credit limits (14–15)
                                                                     at a confidence (17)          wanted price (33)
```

New code lives in `src/composition/reliability/`, beside `policy/`. It is TalkSphere composition, not a CR2SE module.
Its subfolders follow the pipeline: `presence/`, `evidence/`, `estimate/`, `predict/`, `decide/`, `coding/`. The
existing `Redundancy` and `Trust` contracts in [contracts.rs](../../src/composition/policy/contracts.rs) gain
target-mode implementations. Their callers in the replica manager and node composition keep their structure.

## Details

### 1. Record the definitions, models, sources and CR2SE boundaries in a design note

Write `docs_technical/reliability/DESIGN.md` before any code. Later steps refer to it. It fixes:

- **Availability of an item at time t:** the probability that at least *k* of its stored pieces are retrievable at
  *t*. A piece is retrievable when its holder is a member (has not left for good), is online and reachable by this
  node, and still has the piece intact. For whole-object replicas, *k* = 1.
- **Time-average availability over a horizon H:** the mean of the availability over the hours of H. "Available 99 % of
  the time" means this number is at least 0.99.
- **Every-hour availability:** the minimum over the hours of a week. It is stricter and is used when the item must be
  reachable at night too.
- **Durability over H:** the probability that the item does not become unrecoverable during H. Unrecoverable means
  fewer than *k* intact pieces exist anywhere. Durability is different from availability: a piece on a phone that is
  off is unavailable but not lost.
- **Confidence:** availability computed at the lower (1 − confidence) quantile of the posterior. For example, "99 % at
  90 % confidence" means the node is 90 % sure the true availability is at least 99 %.
- **Retrieval time:** the time to collect *k* pieces of a given size, and the probability that this finishes within a
  deadline.

It also records the model assumptions:

- piecewise-constant hazards;
- independence between failure domains, given the hour;
- exponential loss and departure;
- a single exponential stage for detection plus repair.

Each assumption is listed with the step that tests it in simulation. The note sets these boundaries:

- **Local only.** Only first-hand observations are used, and nothing is published. Trust records reach Discovery only
  through the existing operator command.
- **No protocol change.** No CR2SE value changes. A coded fragment is reported as its own agreement (step 31).
- **Private by design.** A presence profile is personal data. It stays owner-only in the node root, bounded and aged
  out, and never leaves the node.

The note lists the sources this plan draws on:

- **Trust as Beta evidence with forgetting:** Jøsang and Ismail,
  [The Beta Reputation System](https://mn.uio.no/ifi/english/people/aca/josang/publications/ji2002-bled.pdf).
  Storj's production use of the Beta model with a forgetting factor λ and newcomer easing:
  [reputation package](https://pkg.go.dev/storj.io/storj@v1.110.5/satellite/reputation) and
  [node selection blueprint](https://gitea.hillion.co.uk/JakeHillion/storj/src/branch/main/docs/blueprints/node-selection.md).
- **Newcomers must "pay dues" when identities are free:** Friedman and Resnick,
  [The Social Cost of Cheap Pseudonyms](https://presnick.people.si.umich.edu/papers/identifiers/index.html).
- **Global reputation such as EigenTrust is not Sybil-proof; personalized flow-based variants only bound the
  damage:** [Traupman 2007](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2007/EECS-2007-75.html) and
  [MeritRank](https://arxiv.org/abs/2207.09950). This is why this plan stays first-hand.
- **Availability depends on time of day:** Bhagwan et al.,
  [Understanding Availability](http://iptps03.cs.berkeley.edu/final-papers/availability.pdf), and
  [Replication Strategies for Highly Available P2P Storage](https://www.caida.org/catalog/papers/2002_fudico/fudico2002.pdf).
  Anti-correlated placement:
  [On User Availability Prediction](https://arxiv.org/abs/1404.7688).
- **Session lengths are Weibull or log-normal rather than exponential, and past sessions predict the next:** Stutzbach
  and Rejaie, [Understanding Churn in Peer-to-Peer Networks](https://www.cs.uoregon.edu/Reports/TR-2005-003.pdf).
- **Replication versus erasure coding:** Blake and Rodrigues,
  [Pick Two](https://www.usenix.org/conference/hotos-ix/high-availability-scalable-storage-dynamic-peer-networks-pick-two):
  replication needs about 15/availability redundancy, optimal coding about 3/availability. Rodrigues and Liskov,
  [Erasure Coding vs. Replication](https://pmg.csail.mit.edu/pubs/IPTPS05-abstract.html): replicas needed
  *n* = ⌈ln ε / ln(1 − a)⌉, and coding helps most when hosts are unreliable.
- **Repair should follow loss, not transient absence; more replicas help with bursts, not with a higher average loss
  rate:** Chun et al., [Carbonite](https://www.usenix.org/legacy/event/nsdi06/tech/chun.html). Correlated failures need
  a different model from independent ones: Haeberlen et al.,
  [Glacier](https://www.usenix.org/conference/nsdi-05/glacier-highly-durable-decentralized-storage-despite-massive-correlated-failures).
- **Lazy repair thresholds:** Giroire, Monteiro and Pérennes,
  [A Practical Guideline to be Lazy](https://hal.archives-ouvertes.fr/inria-00496221).
- **Exact Poisson-binomial tails by dynamic programming, and fast approximations:**
  [Hong 2013, poibin](https://ftp.fau.de/cran/web/packages/poibin/refman/poibin.html) and
  [ShiftConvolvePoibin](https://www.stats.bris.ac.uk/R/web/packages/ShiftConvolvePoibin/index.html).
- **Greedy submodular cover has a 1 + ln(…) guarantee that cannot be improved in general:** Wolsey 1982, summarized
  in [Submodular Cost Submodular Cover](https://arxiv.org/abs/1908.00653).
- **Thompson sampling, including discounting for non-stationary arms:** Russo et al.,
  [A Tutorial on Thompson Sampling](https://arxiv.org/abs/1707.02038).
- **Inspection games:** the audit rate at which cheating stops paying is gain / (detection × (gain + penalty)), and
  higher penalties allow fewer inspections.
  [Inspection and crime prevention](https://arxiv.org/abs/1306.4219).
- **Spot checks catch large losses, not small corruption:** Juels and Kaliski,
  [PORs](https://www.arijuels.com/wp-content/uploads/2013/09/JK07.pdf).
- **Estimating availability from window-censored on/off observations, as an alternating renewal process:**
  [Balakrishna and Mathew](https://dyuthi.cusat.ac.in/jspui/bitstream/purl/2857/1/Dyuthi-P00400.pdf).
- **Hedged requests:** Dean and Barroso, [The Tail at Scale](https://research.google/pubs/pub40801/).

The note also includes the worked example below, computed exactly with the binomial tail. It is the motivation for
coding and for measuring each peer separately. For peers that are each online a fraction *p* of the time,
independently, the table gives the pieces needed for a time-average target:

| Peer availability | Target | k = 1 (replicas) | k = 2 | k = 4 | k = 8 |
| --- | --- | --- | --- | --- | --- |
| 0.33 (phones) | 99 % | 12 (12.0×) | 17 (8.5×) | 27 (6.8×) | 44 (5.5×) |
| 0.33 | 99.9 % | 18 (18.0×) | 24 (12.0×) | 34 (8.5×) | 53 (6.6×) |
| 0.50 | 99 % | 7 (7.0×) | 11 (5.5×) | 17 (4.2×) | 27 (3.4×) |
| 0.90 (servers) | 99 % | 2 (2.0×) | 4 (2.0×) | 7 (1.8×) | 12 (1.5×) |

The note also shows why each hour must be computed separately and only then averaged. Take two phones, each online
half the day:

- if they are online at the same hours, the item is available 50 % of the time;
- if they are online at opposite hours, 100 %;
- treating them as independent gives 75 %, which is wrong in both cases.

*Done when:* the note exists, links resolve, and every later step refers to its definitions by name. No code.

### 2. Add numeric primitives for Beta and Gamma distributions with reference-value tests

Add `reliability/estimate/numeric.rs`:

- **ln Γ:** the Lanczos approximation.
- **Regularized incomplete beta I_x(a, b):** Lentz's continued fraction.
- **Regularized incomplete gamma P(a, x):** series for x < a + 1, continued fraction otherwise.
- **Their inverses:** Newton steps guarded by bisection, so a quantile always terminates and stays inside the support.
- **Seeded samplers:** Gamma by Marsaglia–Tsang, with the a < 1 boost; Beta as a ratio of Gammas.
- **A seeded generator:** SplitMix64, as in `sim/rng.rs`, moved to a shared place.

**Why not a crate.** Implementing these locally is about 300 lines with no unsafe code. AGENTS.md asks for deliberate
dependencies. If the reference tests cannot reach the tolerance, the step records the reason and adopts `statrs`
instead.

*Tests:*

- reference values from published tables at extreme parameters: a, b ∈ {0.5, 1, 10, 10⁴};
- quantile round trips within 1e-10;
- monotonicity;
- sampler means and variances within 4 standard errors over 10⁵ draws;
- the same seed gives the same sequence.

### 3. Record each watched peer's presence intervals and this node's own running time in a bounded journal

**Watched peers.** Presence is recorded only for peers this node has a relationship with:

- holders of its replicas or fragments;
- providers of its leases and placements;
- configured contacts;
- peers that fulfilled or requested work in the last 30 days.

There are at most 1024 such peers. A peer nobody watches is *unknown*, not *offline*.

**States.** For a watched peer, *online* means an authenticated connection with this node is live, whichever side
opened it. *Offline* means this node is running and no such connection exists. When this node is not running, the
time is *unobserved*. It counts as neither state.

This is the key censoring rule. This node's own downtime must never look like a peer's downtime. It matches what
retrieval needs: a holder is only useful while it can reach this node.

**Events.** The journal takes these events from the runtime, which already knows about connections and pings:

- `connected(peer, t)`;
- `disconnected(peer, t)`;
- `node_started(t)` and `node_stopping(t)`;
- an hourly `heartbeat(t)`, so a crash can be bounded.

After a crash, the gap between the last heartbeat and the next start is unobserved. It never counts as offline.

**Bitmap.** The journal also keeps a 5-minute presence bitmap per watched peer for the last 7 days. That is 2016 bits,
or 252 bytes, per peer, and step 13 uses it.

*Tests:*

- event sequences, including overlapping connections from both sides;
- restarts and crashes;
- clock steps backwards, which are clamped and never produce negative durations;
- the 1024-peer bound, which evicts the least recently relevant peer.

### 4. Accumulate time-decayed exposure and transition counts per hour-of-week bucket

**Accumulators.** For each watched peer *i*, state *s* ∈ {online, offline} and hour-of-week bucket *b* ∈ 0..168
(UTC), keep:

- the exposure E(i,s,b): seconds observed in state *s* during bucket *b*;
- the event count N(i,s,b): transitions out of *s* that happened in *b*.

An interval that crosses bucket edges is split. Counts are fractional after decay.

**Decay.** Both numbers decay with a half-life T½, by default 14 days, applied lazily: x ← x · 2^(−Δt / T½) when the
cell is next touched. Recent behavior then dominates while weekly patterns stay visible.

**Population.** Pooled population totals per bucket are kept the same way, and steps 5 and 11 shrink toward them.

**Why hours of the week.** Availability depends on the time of day (Bhagwan et al.), and weekends differ from
weekdays. Absolute UTC buckets handle every time zone without knowing any.

*Tests:*

- splitting at hour and week boundaries;
- decay is exact after several half-lives;
- lazy decay equals eager decay;
- totals are conserved before decay.

### 5. Estimate online and offline hazards per bucket with Gamma posteriors shrunk through a bucket hierarchy

**Model.** The model is a two-state continuous-time Markov chain with piecewise-constant rates:

- leaving *online* at rate λ_off(b);
- leaving *offline* at rate λ_on(b).

With censored, interval observations, the likelihood of a rate is λ^N e^(−λE) (the piecewise-exponential model). Its
conjugate prior is Gamma(α, β), and the posterior is Gamma(α + N, β + E).

**Shrinkage.** A single hour-of-week cell sees only one hour a week, so cells borrow strength from coarser levels:

```text
population overall → peer overall → peer hour-of-day (24) → peer hour-of-week (168)
```

Each level's prior has the parent's posterior mean *m* and strength τ pseudo-seconds: α₀ = m·τ, β₀ = τ. The default τ
is 2 hours at the hour-of-week level and 6 hours at the hour-of-day level. A newcomer therefore starts at the population
pattern and moves toward its own as evidence arrives. This is empirical Bayes shrinkage, the same idea as
Storj's "easing" of new nodes.

**Stationary availability.** The stationary availability in a bucket, if rates held still, is
λ_on / (λ_on + λ_off). Step 8 uses the full time-varying chain instead.

*Tests:*

- on synthetic data from known rates, posterior means converge;
- 90 % credible intervals contain the true rate in 88–92 % of 2000 seeded runs (a calibration test);
- a peer with no data returns the population prior exactly;
- each hierarchy level moves the estimate monotonically.

### 6. Let hazards depend on time since the last change so session lengths need not be exponential

Real session lengths are closer to Weibull or log-normal (Stutzbach and Rejaie). A peer that has been online for six
hours is less likely to leave in the next minute than one that just connected. Add age buckets for time since the last
transition: [0, 10 min), [10 min, 1 h), [1 h, 6 h), [6 h, ∞).

**Model.** λ(s, b, d) = λ(s, b) · ρ(s, d), with Σ_d ρ(s, d)·w_d = 1 for population weights w_d. This is a Poisson
log-linear model (a piecewise-exponential survival model).

**Fit.** Fit it with a few rounds of closed-form alternating updates (iterative proportional fitting):

- the age factor ρ per peer, shrunk to the population's;
- the bucket rates of step 5, given ρ.

The parameter count stays at 168 + 4 per state. Uncertainty is carried by the Gamma posteriors of the bucket rates
given ρ. This approximation is documented in the design note.

*Tests:*

- a Weibull process with shape 0.6 is recovered as decreasing ρ;
- an exponential process gives flat ρ;
- the fit converges in at most 10 rounds and is deterministic.

### 7. Check the presence model against observed session lengths and report a fit score

For each peer with at least 20 completed sessions, compare the observed session-length distribution with the one the
model implies. Use the Kaplan–Meier curve of observed sessions, which handles censored last sessions, and report:

- a Kolmogorov–Smirnov-style distance;
- the mean log predictive score of the last 7 days of transitions.

`peer-stats` shows both (step 36). Simulation (step 42) shows what values are acceptable. A poor fit widens that
peer's posterior: its prior strength τ is multiplied by the fit quality. The node is then less confident about peers
it models badly.

*Tests:* synthetic data from the model scores well; data from a different process, such as fixed daily schedules with
jitter, scores measurably worse; censored sessions are not counted as completed.

### 8. Predict each peer's chance of being online at every future hour from its current state

**Recursion.** Keep the distribution over (state, age bucket) as eight cells. Step it forward in 5-minute steps,
starting from the peer's current observed state and age. In each step the leaving probability is 1 − e^(−λΔ), with λ
from steps 5 and 6 at that step's hour-of-week and age. The result is P_online(i, h), the mean over the twelve steps of
each future hour *h*.

**Long horizons.** Hours more than 7 days ahead use the chain's periodic steady state. Compute it once per peer by
iterating whole weeks until the profile changes by less than 1e-9. That needs a few iterations, because the chain is
ergodic. Prediction for a 30-day horizon then costs about 2016 cheap steps per peer, cached per peer per hour.

*Tests:*

- a peer that is online now with long sessions keeps a high near-term probability that decays toward its profile;
- an offline peer rises toward its profile;
- constant rates give the analytic two-state transient:
  a(t) = π + (a₀ − π)·e^(−(λ_on + λ_off)t).

### 9. Estimate permanent departure from a population survival curve of absences

Some peers never come back: a phone reset, an app uninstalled. Long absences must not be read as "rarely online",
because that would distort step 5.

**Split the absences.**

- Absences shorter than D_max, by default 7 days, feed the offline hazard.
- Longer ones are handled here.

**Survival curve.** Build a population Kaplan–Meier curve S(d) = P(absence > d). Absences that ended count as events;
ongoing absences are censored. The curve's plateau S(∞) estimates the fraction of absences that never end. Then:

- P(member | absent d) = (S(d) − S(∞)) / S(d) for d beyond D_max;
- a population departure rate δ for active peers comes from a Gamma posterior on observed departures per member-second;
- P(member at h) = P(member now) · e^(−δh).

Departure is population-level, because one peer departs at most once. It can be split by tenure: long-standing peers
depart less, and the split is used only if the simulation shows it helps.

*Tests:* Kaplan–Meier against a hand-computed example with censoring; the plateau is recovered on a synthetic mixture
of returning and departing peers; peers with short absences are unaffected.

### 10. Keep time-decayed evidence per peer for retention, loss rate, payment and responsiveness

Per peer, keep separate decayed evidence for:

- **Retention:** conclusive check passes (*s*) and failures (*f*), and verified whole retrievals. An inconclusive check
  is not retention evidence, as today. Model: Beta(α + s, β + f).
- **Loss rate:** conclusive losses per copy-second held. Model: Gamma posterior. This feeds "copy still intact"
  (P = e^(−λ_loss·t)) and durability.
- **Payment:** transfers and claims the peer honored versus refused, and third-party settlements confirmed versus
  unsettled. Model: Beta.
- **Responsiveness:** answers within the deadline versus timeouts. Model: Beta. This drives retrieval time and
  inconclusive-check rates, not trust.

**Asymmetric forgetting.** Successes decay with a half-life of 90 days and failures with 365 days. A peer that builds
reputation, cheats and rebuilds cannot erase the cheating as fast as it earns back credit. The design note records
this choice.

**Sources.** Every count comes from a validated protocol result this node obtained. Nothing comes from peer-supplied
text.

*Tests:*

- each event kind updates exactly one model;
- decay is asymmetric and lazy;
- inconclusive results change nothing except responsiveness;
- saturation and bounds hold.

### 11. Score peers by conservative posterior quantiles with a population prior and a pessimistic newcomer prior

**Score.** A peer's score for a behavior is the q-quantile of its Beta posterior, by default q = 0.05, not the mean.
One success is weak evidence, and the quantile says so. This is the Bayesian counterpart of ranking by a Wilson lower
bound.

**Population prior.** An empirical-Bayes Beta is fitted by method of moments over peers with at least 20 events. Its
strength α + β is capped at 20, so the population never outweighs a peer's own record.

**Newcomer prior.** It has the same strength but its mean is capped at the *minimum trading score*: the lowest score at
which this node still deals with a peer, under the small limits of step 15. Identities are free, so a newcomer must
never look better than a peer that misbehaved and stayed (Friedman and Resnick). Shedding a bad record then gains
nothing: the new identity starts at the bottom of the trading range and pays dues through small, bounded dealings.

*Tests:*

- quantiles agree with step 2;
- more data narrows the interval;
- a newcomer scores exactly at the minimum trading score;
- a peer just under the score gains nothing by resetting (an explicit regression test of the whitewashing rule).

### 12. Measure each peer's latency and throughput with decayed log-space estimators

**Latency.** The pings that already run every 30 seconds give round-trip times.

**Throughput.** Each transfer of at least 4 KiB gives bytes per second, measured from request to last byte.

**Estimator.** Both are modelled as log-normal. Keep an exponentially weighted mean and variance of the logarithm, with
a half-life of 3 days, using the West/Welford weighted update. Values beyond ±4 standard deviations are winsorized, so
one stall cannot dominate. Step 19 reports medians and the 90th percentile.

*Tests:* known log-normal samples are recovered; outliers are bounded; the estimates are unaffected by unobserved
periods.

### 13. Merge identities that go online and offline together into one failure domain

Copies at identities that fail together are not independent (Glacier). One machine running many identities is also
the cheapest Sybil attack on replica counts. The node detects both from its own data.

- **Transition coincidence.** For each pair of watched peers with at least one day of overlapping observation, compute
  the fraction of *i*'s transitions within one 5-minute slot of a transition of *j*. Use 64-bit AND and popcount over
  shifted transition bitmaps. Independent phones rarely flip together, so the expected value is near the product of
  their flip rates.
- **Phi correlation** of the presence bitmaps.
- **Rule.** Coincidence above 0.8 with at least 10 transitions, or φ above 0.95 over at least 3 days, puts both
  identities in one domain (union-find). Pairs are recomputed hourly. 1024 peers give at most 523,776 pairs of
  32 words each, which is cheap.
- **Network prefix** (IPv4 /24, IPv6 /48 of the authenticated connection) is only a soft preference for diversity.
  Carrier-grade NAT puts thousands of independent phones behind one prefix, so a prefix is not a domain.

Later steps count at most one holder per domain toward a target (step 16), and selection prefers new domains
(step 21).

*Tests:*

- cloned presence sequences merge;
- independent synthetic phones with the same diurnal pattern do not merge;
- the coincidence threshold is robust to time jitter of one slot;
- union-find merges transitively.

### 14. Map scores to Ledger trust through an opt-in rule capped by the operator

**What trust means.** CR2SE trust is a local value in [0, 1], and zero forbids paid service
([Ledger: trust and bootstrap](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/ledger/README.md#trust-and-bootstrap)).

**The rule.** In target mode with `autoTrust` on, a peer's trust becomes:

```text
trust = min(ceiling, floor(10⁶ · min(scores with evidence)))
```

taken over its retention and payment scores. The weakest behavior decides. With no evidence the peer keeps the
newcomer score.

**Operator values win.** A value the operator set with `node-ctl trust` is pinned, and the rule never changes it until
the operator clears it. That needs a new `trust --peer ID --automatic` form. The rule runs when evidence changes, not on
a timer.

**Default.** `autoTrust` is off by default, as today. Today's fixed-step `Trust` implementation stays for count mode.

*Tests:*

- the mapping is monotone;
- the ceiling is respected;
- pinned values never move;
- turning the mode off leaves trust exactly as it was;
- a process test sees Ledger trust follow a holder that starts failing checks.

### 15. Limit credit exposure to each peer and issuer with an expected-loss budget

**Exposure.** Exposure is credit at risk if a peer defaults:

- placement payments made before the service period ends;
- bootstrap grants not yet earned back;
- credits held from a third-party issuer that might refuse to honor them.

**Default probability.** PD is 1 minus the payment or retention score. Using the conservative quantile makes PD an
upper estimate.

**Budgets.** With loss given default equal to 1, the node keeps:

- for each peer: PD_i · X_i ≤ B_peer;
- for all peers together: Σ PD_i · X_i ≤ B_total.

An operation that would break either budget is refused before any effect. The bootstrap grant, the wanted placement
and acceptance of a third-party issuer use the existing refusal paths and reasons. The minimum trading score of step 11
is where a newcomer's limit is still positive but small.

This is standard credit-risk sizing (expected loss = PD × EAD × LGD), and the same "trust line" idea as credit
networks. It replaces today's single global bootstrap budget in target mode. The old budget remains an absolute cap.

*Tests:*

- a newcomer can do small business and no more;
- limits grow as the score grows;
- a third-party issuer with refused settlements stops being accepted;
- refusals happen before any charge.

### 16. Compute exact k-of-n availability per future hour, counting each failure domain once

**Per-piece availability.** For a set S of holders of pieces of one item, and each future hour *h*:

```text
a(i,h) = P(member at h) · P_online(i,h) · P(intact at h) = steps 9 · 8 · 10
```

Holders in one failure domain are merged into one unit with availability max_i a(i,h). This is the exact value when
their presence is fully correlated (comonotone), and it never overstates.

**Count of pieces.** The number of available pieces is Poisson-binomial. Compute P(X ≥ k) exactly by the standard
O(n·k) dynamic program:

```text
f'[j] = f[j]·(1 − a) + f[j−1]·a
```

The program works in f64 and accumulates the complement when the tail is small, so 1 − 10⁻⁹ stays accurate. Then:

- time-average availability = mean over the hours of H;
- every-hour availability = minimum over the periodic week.

n ≤ 64, so the exact method is cheap. No normal approximation is needed (Hong's refined normal approximation is for
hundreds of terms).

*Tests:*

- replication (k = 1) equals 1 − Π(1 − a);
- the result matches brute-force enumeration for n ≤ 12;
- the two-phone example of step 1 gives 50 % and 100 %, never 75 %;
- merged domains never increase availability.

### 17. Report availability at a stated confidence by sampling the posteriors

The node is uncertain about every rate. To make "99 % at 90 % confidence" mean what it says:

1. Draw M = 256 joint samples from the posteriors. For each peer, sample a multiplicative factor for its presence
   rates from its overall Gamma posterior (scaling every bucket, a documented approximation that keeps the cost low),
   and sample its loss rate and the population departure rate.
2. Compute availability for each sample with step 16.
3. Report the (1 − confidence) quantile, with the posterior mean beside it.

Samples are seeded from the item identity and the current hour, so a report is reproducible and does not flicker
between calls.

*Tests:*

- with plenty of data, the quantile approaches the mean;
- with one day of data, it is markedly lower;
- on synthetic peers, the true availability is at least the 90 % quantile in 88–92 % of seeded runs.

### 18. Compute durability over a horizon with a birth–death chain of intact copies

**Chain.** States *j* = 0..n count intact pieces at distinct domains. Fewer than *k* is absorbing: the item is lost.

- **Down rate** j·λ. λ is the upper-quantile loss rate plus the departure rate: a departed holder's piece is lost to us.
- **Up rate** (n − j)·μ, with 1/μ = 1/ν + R.
  - 1/ν is the mean detection delay. Poisson checks (step 25) make it exactly exponential.
  - R is the mean repair delay, estimated with a Gamma posterior from the history of "repair needed" → "new copy
    confirmed".

**Approximation.** Detection followed by repair is two stages, but the chain uses one exponential stage with the same
mean. The design note records this. The simulation measures the error, and a two-phase chain is used if the error
matters.

**Computation.** P(loss within H) comes from uniformization of this tiny chain, which is numerically stable. The mean
time to data loss comes from one linear solve.

**What the result means.** This node keeps the sealed original of items it hosts, so for those items durability is the
risk *after* the node itself loses its copy. The report says so.

*Tests:*

- closed form for n = 2, k = 1;
- results equal Monte Carlo runs of the same chain;
- more checks or faster repair always help;
- Carbonite's observation holds: at a fixed average loss rate, extra copies improve burst tolerance more than average
  durability.

### 19. Estimate the time to retrieve an item of a given size from its holders

For each holder online in a sample, its time is RTT + (size / k) / throughput, both log-normal (step 12). The item's
time is the k-th smallest among online holders. Using the samples of step 17, report:

- the median;
- the 90th percentile;
- P(time ≤ deadline) for an optional `--within` deadline.

Asking k + h holders and using the first k is the hedging of Dean and Barroso. It is reported as a what-if only; see
[future work](#future-work).

*Tests:* the k-th order statistic is checked against sorting brute force; a slow holder only matters when it is needed;
offline holders are excluded.

### 20. Price each candidate holder by its expected total cost over the horizon

**Cost of a holder over H, in credits of the paying issuer:**

- placement price;
- expected renewals within H;
- expected checks ν·H at the check price;
- expected replacement: P(loss or departure within H) × the placement price of a replacement;
- risk on prepaid credit: PD · prepaid;
- the exploration premium, if this is the exploration slot.

All prices are the exact quoted terms of that holder's offering. For the wanted offering, they are this node's own
wanted terms.

**Comparing currencies.** Credits of different issuers are not comparable, so each issuer has an operator-set value per
credit (`creditValues`, default 1). Costs are compared in that common unit, and the report shows it.

*Tests:* the cost is monotone in each price and rate; currency conversion is exact for integer values; an unknown issuer
value refuses to compare rather than guessing.

### 21. Select holders that meet the targets at least cost with greedy submodular cover and swap search

Choosing the cheapest set that meets an availability target is a covering problem and NP-hard in general. The
structure makes greedy work well.

**Replicas (k = 1), time-average target.** g(S) = mean_h (1 − Π_{i∈S}(1 − a(i,h))) is monotone and submodular. Greedy
cover adds the candidate with the best marginal gain per unit cost until g(S) ≥ target. It is within a factor
1 + ln(largest gain / smallest gain) of optimal (Wolsey). No polynomial algorithm does better in general.

**Every-hour target.** Use weights w(i,h) = −ln(1 − a(i,h)) and the goal W = −ln(1 − target). Then
F(S) = Σ_h min(W, Σ_{i∈S} w(i,h)) is monotone submodular, and the target is met exactly when F(S) = 168·W. The same
greedy cover applies. It naturally picks holders whose hours complement each other, like the day/night pairing of
[DATA and S-DATA](https://arxiv.org/abs/1404.7688).

**Coded items (k > 1).** P(X ≥ k) is not submodular for small sets. Use greedy with the exact program of step 16,
seeded with the k best single candidates, then improve.

**Improvement.** Local search tries 1-for-1 swaps, then 2-for-1 replacements, that lower the cost while staying
feasible. It runs at most 200 rounds.

**Constraints.**

- At most one holder per failure domain.
- Network prefixes break ties.
- Durability and retrieval time are checked after availability. If they fail, the cheapest additions for the missing
  property are made.

**Uncertainty.** Greedy runs on each candidate's per-holder conservative availability, which is fast. The final set is
verified at the requested confidence with step 17, and holders are added until it passes.

**Candidates.** Candidates are prefiltered to the best 64 by single-holder gain per cost, to keep the cost bounded.

*Tests:*

- the two-phone example picks the opposite-hours pair;
- domain-mates are never both picked;
- the result is feasible whenever any feasible set exists among the candidates;
- the selection is deterministic for equal inputs.

### 22. Check the greedy selection against exhaustive search on small instances

Add a branch-and-bound exact solver for instances of up to 14 candidates. It is test-only. On 1000 seeded random
instances with mixed diurnal patterns, prices and domains, record:

- the ratio of greedy cost to optimal cost;
- how often greedy is optimal;
- the worst case.

*Done when:* greedy with swaps is optimal in at least 90 % of instances and never more than 1.5× optimal. Otherwise the
swap neighbourhood is widened before moving on. The figures go into the design note.

### 23. Add one budgeted exploration holder chosen by Thompson sampling

If the node only ever picks peers it already trusts, it never learns about newcomers. That is the exploration problem
of a multi-armed bandit.

**The extra holder.** After a feasible set is chosen, the node may add one more holder, when the exploration budget
(`explorationPercent` of maintenance spending, default 5 %) allows it. Among candidates with little evidence, it picks
the one with the best marginal gain per cost, using one Thompson sample of each candidate's rates instead of the
conservative values. Discounted evidence (steps 4 and 10) keeps sampling responsive when peers change (discounted
Thompson sampling).

**It never props up the target.** The exploration holder counts toward the target only at its conservative value, so
exploring never weakens a guarantee.

*Tests:*

- the budget is respected;
- newcomers eventually gain evidence in simulation;
- with the budget at 0, no exploration happens and selection equals step 21.

### 24. Choose each copy's check rate from check cost, loss rate and the deterrence condition

Checks cost credits but find losses sooner, and their existence deters cheating. The node chooses a check rate ν per
copy as the larger of two rates, clamped to [1/maxCheckSeconds, 1/minCheckSeconds].

**ν_cost** minimizes the expected cost rate:

```text
n · ν · c_check  +  V · P_loss(H; ν) / H
```

V is the item's value: a policy value per item, or the cost of recreating it. P_loss comes from step 18. The node
finds the minimum by golden-section search on log ν, which is safe because the objective is unimodal on the tested
range. A flat grid pre-scan guards that assumption.

**ν_deter** is the inspection-game condition. A rational holder that deletes its copy saves at most the rate *g* it is
paid, since its cost is below its price. If it is caught with probability *d* per check, it loses V_future, its
remaining renewals, and its standing *F*. Cheating stops paying when

```text
g / (d·ν) ≤ V_future + F   ⇒   ν ≥ g / (d · (V_future + F))
```

The node sets F = 0, which is conservative. Step 26 sets *d*: about 1 for whole-object deletion with per-holder
sealing, and possibly about 0 against outsourcing without it.

*Tests:*

- higher loss rates or cheaper checks raise ν;
- a larger future value lowers ν_deter (the inspection-game "paradox of penalties");
- the bounds are respected;
- the result is deterministic.

### 25. Schedule checks at random times drawn from a secure source

Replace today's fixed interval plus stagger with exponential inter-check times at rate ν, drawn from `getrandom`. Two
reasons:

- **Unpredictable.** A holder cannot plan to be present, or to have restored its data, only at check times.
- **Memoryless.** The detection delay becomes exactly exponential, which step 18 assumes.

The existing rules stay as they are:

- the retry delay;
- the cap of four paid operations per pass;
- renewals before checks;
- inconclusive results are never treated as failures.

Count mode keeps the deterministic schedule.

*Tests:*

- inter-check times have mean 1/ν (statistical test over 10⁴ draws with an injected deterministic source);
- the minimum spacing holds;
- checks of different replicas do not cluster.

### 26. Evaluate sealing each holder's copy differently against outsourced answers and record the decision

**The weakness.** Today every replica of a hosted item holds the same sealed bytes. A holder that deleted its copy can
answer a one-byte check by fetching that byte from another holder, or from a colluder, within `checkResponseSeconds`.
The detection rate *d* of step 24 then falls toward 0, and replica counts can be faked by one honest copy and many
proxies. Juels and Kaliski note the same limit of spot checks.

**The option.** Seal each holder's copy under a per-holder nonce or derived key, so every copy differs and only that
holder can answer for it. Repair cost is unchanged, because this node keeps the plaintext seal.

**The CR2SE consequence.** Storage replicas are defined as identical bytes with the same `contentHash`
([Redundancy §3](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/Redundancy.md#3-service-specific-identity)).
Differently sealed copies are then separate Storage agreements of one TalkSphere item, not CR2SE replicas. The report
must say this, as step 31 does for fragments.

**Already true elsewhere.** A user's own `store --encrypt` already uses a fresh envelope per store, so those copies
already differ.

**Deliverables.** Measure, in simulation with outsourcing colluders:

- the detection rate of each option;
- the cost of each option;
- the report changes each needs.

Record the decision in the design note. If adopted, implement it in this step. This is a local clarification, not a
CR2SE defect, so no bug report is filed unless the review finds one.

*Tests:* if adopted, copies differ byte for byte, each decrypts with the node key, checks compare against the right
holder's bytes, and an outsourcing colluder fails checks.

### 27. Repair when predicted availability for the next window falls below target, with hysteresis

Today a copy is replaced only after it expires or fails a check. Carbonite showed that repairing on every transient
absence wastes bandwidth, while waiting too long risks loss.

**The new trigger.** On every maintenance pass and every presence change, compute the item's predicted availability
for the next window W (default 24 h) from the current states: who is online now, and how long the others have been
away. Use steps 8, 9, 16 and 17.

- Below the target: add holders by greedy marginal gain (step 21) until availability reaches target_high.
- target_high is defined in log-odds: logit(target_high) = logit(target) + δ, with δ = 0.5 by default. This hysteresis
  stops repairs from flapping. In plain numbers, 99 % becomes about 99.4 %.

**Returning holders.** A holder that comes back after an absence counts again at once. Its copy was never dropped, only
discounted while it was away, as in Carbonite's reintegration. Lazy repair in the sense of Giroire et al. falls out of
the prediction, without a separate threshold.

**Bound.** Repairs per item are rate-limited, so a network-wide outage does not drain credits.

*Tests:*

- a short absence of one holder triggers no repair;
- a long absence of several triggers one;
- the hysteresis prevents oscillation;
- the rate limit holds during a simulated outage.

### 28. Let low-value holders' renewals lapse when the remaining set still meets every target

**Value of a holder.** When a holder's renewal is due, compute its marginal value: V · (A(S) − A(S without i)) over
the horizon.

**Renew or lapse.** The node renews when the holder is needed for any target (availability, durability, retrieval
time), or when its value exceeds its renewal cost. Otherwise it lets the lease lapse. This removes the
over-provisioning that fixed counts cause on reliable fleets.

The marginal value is the holder's exact last-member contribution. A Shapley value would split the credit fairly but is
not needed for this decision.

*Tests:* an over-provisioned set sheds holders down to the target; a set exactly at the target renews everything; a
lapse never takes a set below target_high.

### 29. Decide and record how Reed–Solomon coding is provided

The choice is between:

- the `reed-solomon-erasure` crate, pure Rust by default, widely used;
- a local systematic Cauchy Reed–Solomon over GF(2⁸), about 300 lines.

Weigh:

- correctness evidence;
- unsafe code and SIMD features;
- license;
- maintenance;
- binary size;
- the AGENTS.md rule on deliberate dependencies.

Record the decision and the reason in `Cargo.toml` and the design note.

*Done when:* the decision is recorded and, for a crate, `Cargo.lock` is updated in its own commit.

### 30. Encode sealed items into k-of-n fragments with systematic Reed–Solomon and test vectors

**Fragments.** Split the sealed item into k data shards, padded to equal size, and compute n − k parity shards. Each
fragment carries a small sealed header:

- item ID;
- k, n and the shard index;
- original length;
- shard hash.

Any k fragments rebuild the item, and the item's hash is verified after decoding.

**Bounds.**

- Fragments obey the 16384-byte Storage maximum, so coding also lets items grow up to k × 16 KiB.
- n ≤ 64.
- k ≤ n − 1.

*Tests:*

- every k-subset of a 6-of-10 code decodes;
- k − 1 fragments refuse;
- a corrupt fragment is detected by its hash and excluded;
- fixed vectors are checked against the independent Python codec in `interop/python/`, extended with a small reference
  Reed–Solomon.

### 31. Store fragments as separate leases and report them without overstating CR2SE redundancy

Each fragment is one Storage agreement at a distinct holder, placed through the existing wanted flow. The replica book
gains an item kind, `coded(k, n)`, with fragments and their leases. The report must stay honest under
[CR2SE Redundancy](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/Redundancy.md):

- It shows `fragmentsNeeded` (k), `fragmentsConfirmed` and the target separately.
- **redundant** means the item survives the loss of any one holder: confirmed fragments at distinct domains ≥ k + 1.
  This mirrors "at least two agreements" for replicas.
- It never calls a coded item `target satisfied` merely because n fragments were requested.

The predicted availability and durability are shown beside the observed state, and labelled as predictions.

*Tests:* states for every count around k and k + 1; fragments at one domain count once; process test (step 44).

### 32. Choose code parameters and holders together at least cost

For k = 1..k_max (default 8), run step 21 with fragment size ⌈size / k⌉ and per-fragment prices. Keep the cheapest
feasible (k, S).

- When costs are within 5 %, prefer smaller k. It needs fewer simultaneous peers to read, and retrieval-time
  constraints usually favour it.
- Report the alternatives (step 38).

On fleets of phones, coding should win by large factors, about 3× in the table of step 1. On reliable servers,
replication should win. The simulation (step 43) confirms both.

*Tests:* reliable fleets choose k = 1; flaky fleets choose k > 1 when allowed; k_max = 1 disables coding.

### 33. Adjust the wanted offering price with a bounded supply-and-demand controller

The wanted offering's `creditsPerObject` is a price for holding data, and it can follow the market. Once per period P
(default 1 h):

- if items have waited longer than T_wait below target (unmet demand), raise the price by a factor 1 + η;
- if fulfil offers were turned away because nothing needed a holder (excess supply), lower it by 1 − η;
- clamp to [minPrice, maxPrice], with η = 0.1 by default.

This is a damped tâtonnement. Bounded multiplicative steps avoid oscillation, and the clamp keeps it finite.

The Board is republished only when the price changes. New prices apply to future agreements only, as CR2SE requires.

*Tests:*

- unmet demand raises the price to the cap;
- excess supply lowers it to the floor;
- the price is unchanged in balance;
- at most one Board change per period.

### 34. Persist reliability state in a versioned, bounded, owner-only file that is never silently replaced

Write `reliability.json` in the node root, the same way the [observation store](../../src/composition/node/observation_store.md)
is written:

- strict `version: 1`;
- atomic write through a private temporary file;
- owner-only permissions;
- `Corrupt` on an unreadable or oversized file, which is never overwritten silently;
- flushed when dirty and at shutdown.

**Contents.**

- Watched peers keep full profiles: hazards, age factors, bitmaps and evidence.
- Other peers keep only overall counters.
- Fractional decayed counts are stored as fixed-point integers (millionths).
- The file is bounded at 16 MiB. Aging matches the observation table: idle peers' profiles are dropped after 90 days.

Node backup does **not** include it. It is a cache of observations and is rebuilt over time, and restoring stale
presence profiles would mislead.

*Tests:*

- round trip;
- bounds;
- unknown members refused;
- corruption refused untouched;
- a crash between flushes loses at most the unflushed events.

### 35. Add validated `policy.json` members for targets, confidence, horizon and model bounds

Add a `reliability` section. Every member is optional, has a finite range and is refused when inconsistent, like the
existing parameters.

| Member | Default | Range |
| --- | --- | --- |
| `mode` | `"count"` | `"count"`, `"target"` |
| `availabilityTarget` | 0.99 | 0.5..0.999999 |
| `availabilityMode` | `"average"` | `"average"`, `"everyHour"` |
| `durabilityTarget` (per year) | 0.999999 | 0.9..1 − 10⁻¹² |
| `confidence` | 0.9 | 0.5..0.999 |
| `horizonSeconds` | 2592000 (30 days) | 1 hour..1 year |
| `repairWindowSeconds` | 86400 | 300..horizon |
| `repairMarginLogit` | 0.5 | 0..5 |
| `presenceHalfLifeSeconds` | 1209600 | 1 day..1 year |
| `successHalfLifeSeconds`, `failureHalfLifeSeconds` | 7776000, 31536000 | 1 day..10 years, failure ≥ success |
| `scoreQuantile` | 0.05 | 0.001..0.5 |
| `minimumTradingScore` | 0.5 | 0..1 |
| `autoTrust` | false | |
| `exposurePerPeer`, `exposureTotal` | 1000, 100000 | 0..2⁶⁴−1, per-peer ≤ total |
| `explorationPercent` | 5 | 0..50 |
| `minCheckSeconds`, `maxCheckSeconds` | 600, 604800 | 60..1 year, min ≤ max |
| `maxHolders`, `maxFragmentsNeeded` | 32, 8 | 1..64, k ≤ holders − 1 |
| `itemValue` | 10000 | 1..2⁶⁴−1 |
| `creditValues` | `{}` | issuer ID → positive integer |
| `wantedPrice` | absent | `{min, max, step percent, periodSeconds}` |

Update the [parameter reference](../../docs_technical/policy/PARAMETERS.md), `talksphere help policy` and the CLI tests
together.

*Tests:* every member's bounds and cross-member rules; the defaults reproduce count mode exactly, checked by comparing
the existing policy tests' outputs.

### 36. Add `node-ctl peer-stats` showing a peer's presence profile and scores with intervals

`node-ctl peer-stats --peer ID` prints JSON. It contacts no one. It reports:

- **Presence:** observed hours, the profile as 24 hourly availabilities with 90 % intervals (and the 168-bucket form
  under `--week`), mean session length, the fit score of step 7, P(member) and last seen.
- **Scores:** retention, payment and responsiveness, as quantile and mean with evidence counts.
- **Rates:** loss rate.
- **Performance:** latency and throughput medians and 90th percentiles.
- **Relationships:** failure-domain mates, current exposure and limit, and whether trust is pinned or automatic.

Peer-supplied text never appears.

*Tests:* the output shape; unknown peers; pinned trust; and a CLI help test.

### 37. Add `node-ctl availability` reporting predicted availability, durability and retrieval time of held items

`node-ctl availability [--item ID | --lease HEX | --placement HEX]` prints, for each item or for the named one:

- observed state, as in `replicas`;
- predicted time-average and every-hour availability over the horizon, at the policy confidence and as means;
- durability over the horizon and the mean time to data loss;
- retrieval-time median and 90th percentile;
- the next window's prediction, which is what triggers repair;
- each holder's marginal contribution.

Every value is labelled as a prediction under the stated model.

*Tests:* the output shape, and agreement with the library functions on a fixed state.

### 38. Add `node-ctl availability-plan` answering how to reach a requested availability and what it costs

This is the command that answers "I want this available 99 % of the time; how?":

```text
node-ctl availability-plan --size BYTES --target 0.99 [--every-hour] [--durability 0.999999]
                           [--confidence 0.9] [--horizon-seconds N] [--within SECONDS]
                           [--candidates holders|providers|ID,...]
```

It contacts no one and spends nothing. It returns options sorted by expected cost, each with:

- the code (k, n) and the chosen holders;
- predicted availability, both conservative and mean;
- durability;
- retrieval-time probability;
- expected credits per day by issuer and in common value;
- why each holder was chosen.

When the target is unreachable it says so, with the best achievable value and the largest gap. For example: "the
candidates reach 97.2 %; peers like the median candidate would need 6 more", computed by adding synthetic median peers.

*Tests:*

- feasible, infeasible and coded cases on fixed states;
- options are sorted by cost;
- the plan is deterministic.

### 39. Apply the engine to the node's own Storage leases with placement and repair

Today the predictive engine maintains only items this node hosts at clients. Extend it to the node's own data:

```text
node-ctl store-target --file FILE --target 0.99 [...] --max-spend N
```

The command:

1. plans as step 38 does, among fetched providers;
2. stores the sealed copies or fragments as individual `store --encrypt` operations, each validated, journaled and
   charged once;
3. records the set in the lease catalog as one TalkSphere item;
4. keeps it maintained by steps 24–28 within a spending bound per day.

**Observing providers.** Providers are reached through kept contacts, so presence is observed through connection
upkeep.

**Backup.** Node backup gains the item grouping, so a restored node can rebuild from any k fragments.

*Tests:* library and process tests. A provider goes offline long enough that a repair creates a new lease elsewhere,
within the spending bound, and the item can still be retrieved.

### 40. Choose Messaging and publication hosts from a requested availability

`message-send`, `page-publish` and `feed-post` gain `--target P [--confidence C]` as an alternative to naming `--via`.
The node:

1. chooses hosts among known hosting servers with step 21 (k = 1, since the signed placements are identical);
2. places them as today;
3. reports the predicted availability beside each server's result.

There is no automatic repair: placements are signed by their publisher and renewed by the operator. Absence of a
placement at one host still proves nothing, as CR2SE says.

*Tests:* host choice on fixed states; `--via` and `--target` are mutually exclusive; the CLI help is updated.

### 41. Extend the simulation with realistic churn, time zones, correlated domains, departures, cheaters and Sybil clusters

The existing [simulation](../../src/composition/node/sim/mod.md) gains these model elements:

- Weibull sessions (shape 0.5–0.8);
- hourly hazard modulation with per-client time-zone offsets;
- households and carrier outages, as correlated domains;
- permanent departures;
- data loss;
- cheaters that drop data;
- outsourcing colluders;
- Sybil clusters: many identities, one machine.

The engine's real code runs inside it: estimators, prediction, selection, scheduling, repair and coding. Network and
Storage stay modelled.

Three fleet profiles are added, with documented parameters:

- **reliable servers;**
- **phones:** about 33 % online, diurnal;
- **mixed.**

*Tests:* reproducibility from the seed; each new element measurably changes the outcomes in its own scenario test.

### 42. Show in simulation that predicted availability is calibrated against realized availability

For many seeded runs, record each item's prediction (step 17) and the availability it then actually had over the
horizon. Produce:

- a **calibration table:** predicted bins against realized means;
- the **Brier score;**
- the **coverage:** the share of item-horizons whose realized availability met the conservative prediction.

**Acceptance.** For targets of 99 % at 90 % confidence, the realized availability reaches 99 % in at least 88 % of
item-horizons, on every fleet profile.

If the check fails, the model is corrected first (a two-phase repair stage, wider priors, stronger domain detection).
Thresholds are never loosened to pass. Results go into `docs_technical/reliability/SIMULATIONS.md`.

### 43. Compare cost with the fixed-count policy at equal realized availability and record the results

For each fleet profile, find the cheapest fixed count that reaches the same realized availability as target mode. That
is the existing sweep. Compare credits per item-day, number of checks, repairs and bandwidth. Separately, report:

- coding versus replication;
- predictive repair versus repair-on-loss;
- deterrence-driven check rates versus fixed rates;
- the cost of 99 %, 99.9 % and 99.99 % on each profile (a "price of nines" curve).

The results and the parameters behind them go into `SIMULATIONS.md`. The design note's defaults are revised if the
results call for it.

### 44. Exercise presence, scoring, planning and predictive repair across real node processes

Add a `reliability_process` test with real nodes and the test clock offset:

- clients connect and disconnect on schedules, and `peer-stats` shows matching profiles;
- one client fails a check and its automatic trust drops while pinned peers' trust does not;
- `availability-plan` gives a feasible plan;
- `store-target` places it, a provider goes away and predictive repair creates a replacement within the spending
  bound;
- a coded item is rebuilt from k fragments after its sealed original is removed from the node;
- `reliability.json` survives a restart and a corrupted copy is refused.

### 45. Write user and technical documentation, measure coverage and update the roadmap

- **User docs.** Add `docs_user/availability.md`: what the numbers mean, how to ask for a target, how to read
  `availability-plan`, and why "99 %" is a prediction. Link it from the user guide.
- **Technical docs.** `docs_technical/reliability/` holds the design note, the simulations and the acceptance evidence.
- **Contract files.** Write a companion `.md` for every new public Rust file and a README for the new composition
  folder.
- **CLI.** Detailed help for every new command and option, with tests.
- **Coverage.** Above 80 %, measured by [docs_technical/coverage.md](../../docs_technical/coverage.md).
- **Checks.** All the required checks pass.
- **Roadmap.** Mark milestone 24 complete in [the roadmap](../PLAN.md) only then.

## Risks and limits

- **Local view.** The node knows only what it observed. A peer that is always online for others but rarely reachable
  from here is, correctly, rarely available *to this node*.
- **Hidden correlation.** Correlation the node cannot observe stays: two servers in one data centre with independent
  presence until the data centre burns. Domain detection catches what presence shows, and prefixes add some diversity.
  Users needing protection against such events should choose providers they know are independent. CR2SE Redundancy says
  the same.
- **Small data.** Hourly cells are sparse for weeks. Shrinkage and confidence quantiles make the node cautious rather
  than wrong, and the calibration step tests exactly that.
- **Adversaries.** A peer can be online deliberately, but presence is the very service being paid for, so that is not
  cheating. A peer cannot fake checks without the bytes, given per-holder sealing (step 26). Whitewashing gains nothing
  (step 11). Many identities on one machine are merged when their presence coincides (step 13). A patient attacker who
  runs many independent machines can still gain placements. It is then actually providing the service, and exposure
  limits bound the loss.
- **Privacy.** Presence profiles describe people's routines. They stay owner-only in the node root, bounded and aged
  out, are excluded from backups and are never published.

## Future work

These are recorded here so they are not lost. They are not part of this milestone.

- **Opinions from others.** Use published Discovery trust records, weighted by this node's trust in each evaluator,
  through a personalized, capped, flow-based method, and never above first-hand thresholds. The Sybil results of
  [Traupman](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2007/EECS-2007-75.html) and
  [MeritRank](https://arxiv.org/abs/2207.09950) argue for caution.
- **Cheaper repair.** Regenerating codes cut repair bandwidth when the original is not kept
  ([Network Coding for Distributed Storage Systems](https://arxiv.org/abs/0803.0632)).
- **Faster retrieval.** Hedged retrieval in production, asking k + h holders after a 95th-percentile delay
  ([The Tail at Scale](https://research.google/pubs/pub40801/)).
