# Computation plan

Roadmap milestone 21. Complete.

**Goal.** A node can offer paid, time-bounded evaluation of JavaScript source to peers it trusts, and any node can buy it,
check the result by running it again locally and adjust its trust. Use the pinned
[Computation specification](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/computation/README.md), [input contract](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/computation/inputs/README.md),
[output contract](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/computation/outputs/README.md), [pseudocode](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/computation/pseudocode/README.md) and
[CO acceptance cases](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/computation/acceptanceTests/README.md) at
[e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5).

**What already exists.** Services admits the metered `Price::Computation` (maximum price reserved, final price settled
from the billed duration). Its tests already settle literal upstream Computation records against a real Ledger. Peer
Protocol, Board, Ledger, trust policy and the family installation pattern are the same as for File Sharing.

**Defects found while planning.** Two, reported as
[0020](../../CR2SE%20bugs/0020-computation-result-conversion-timing.md) ([#25](https://github.com/beothorn/CR2SE/issues/25))
and [0021](../../CR2SE%20bugs/0021-computation-unbounded-result-size.md) ([#26](https://github.com/beothorn/CR2SE/issues/26)):

- the specification excludes result conversion from the billed interval, while the pseudocode includes it;
- results have no advertised size bound, and an oversized one becomes free computation.

**Safety stance.** CR2SE requires no sandbox and leaves every security decision to the provider (§16). TalkSphere
layers its own:

- a JavaScript engine with no file, network or process facilities;
- a separate worker process per evaluation, which limits its own CPU time, memory and open files before evaluating;
- termination at the deadline;
- execution only for identities the operator trusts.

None of this is claimed as a sandbox against a determined attacker.

## Checklist

- [x] **1.** Settle the two reported Computation defects upstream and pin the resulting revision.
- [x] **2.** Choose and pin the JavaScript engine and record why.
- [x] **3.** Validate Computation offerings and their exact metered prices.
- [x] **4.** Validate invocation inputs and runtime pairs before acceptance.
- [x] **5.** Evaluate one source in a separate worker process that limits itself first.
- [x] **6.** Time the execution interval on a monotonic clock and choose the outcome.
- [x] **7.** Bound result and diagnostic text as settled upstream.
- [x] **8.** Encode, decode and validate completion records.
- [x] **9.** Check completions locally by independent re-execution.
- [x] **10.** Serve Computation through Services with a reserved maximum and a metered final price.
- [x] **11.** Recover accepted computations without ever executing one twice.
- [x] **12.** Bind Computation invocations to Peer Protocol requester plans.
- [x] **13.** Admit computation only from identities the operator trusts.
- [x] **14.** Add a computation section to node configuration, the registry and the Board.
- [x] **15.** Add node-ctl compute and compute-check commands with their help.
- [x] **16.** Exercise computation between two node processes.
- [x] **17.** Document Computation, record acceptance evidence and measure coverage.

## Details

### 1. Settle the two reported Computation defects upstream and pin the resulting revision

**Done** in [e8efdd6](https://github.com/beothorn/CR2SE/commit/e8efdd6f8b33963faa2d891031de503becd7b5d5), which closes #25 and #26:

- **Conversion is timed.** Converting the evaluation value to result text is inside the timed interval: the clock
  stops at the result text, a conversion error is `executionError` and an unfinished conversion is `timeLimitReached`.
  A result or error observed at the limit loses to the limit.
- **Results are bounded.** Offerings advertise `maximumResultBytes`. A longer result text is a billed
  `executionError`, and requesters reject a `result` completion above the bound.

The new CO-04 conversion cases and CO-07A are pinned. Reports 0020 and 0021 are resolved.

### 2. Choose and pin the JavaScript engine and record why

**Done.** `boa_engine =0.22.0` with default features off; the decision and alternatives are in the [module README](../../src/modules/computation/README.md).


The crate forbids `unsafe` code and keeps dependencies deliberate, so the engine must be a safe Rust API. The proposal
is [Boa](https://github.com/boa-dev/boa) (`boa_engine`):

- **Fits the crate:** pure Rust, with no C toolchain.
- **No host facilities:** ECMAScript only. With no runtime extensions there are no file, network, timer or process APIs.
- **Matches the specification:** it returns the completion value of a script and implements the ECMAScript `String`
  conversion that §2 requires.

Pin an exact version. Advertise the pair `("javascript", "ECMAScript 2024")` only if the engine passes the
conformance subset this plan relies on: evaluation values, `String` conversion, errors, and empty source evaluating to
`undefined`. Otherwise advertise a version string naming the engine. Record the decision, the binary-size cost and the
alternatives (QuickJS or Lua bindings needing C, an external interpreter process) in the module README.

**Review point:** this adds the largest dependency so far.

### 3. Validate Computation offerings and their exact metered prices

**Done** in `computation/terms.rs` with the CO-02 vectors and every refused offering.


Add `src/modules/computation/` with `terms`:

- exact service, version and model;
- no fixed `price` and no `checkPrice`;
- every pricing and `info` field;
- minimum execution time no greater than the maximum;
- a non-empty runtime list with valid language identifiers and no duplicate pairs;
- the maximum price at the advertised maximum time must fit in `uint64`.

Prices use exact ceiling arithmetic. Pin the specification's example offering as a fixture and the CO-02 vectors as
tests: 60000 ms gives 60, 1201 ms gives 2, and rate 0 with minimum 3 gives 3. Also test a zero denominator, a zero
minimum and overflow.

### 4. Validate invocation inputs and runtime pairs before acceptance

**Done** in `computation/input.rs`. Unknown extension fields are ignored, as pseudocode §3 requires.


Parse the four input fields:

- **Language:** must match the identifier syntax, compared byte for byte; a different case is a different language.
- **Runtime pair:** must be advertised and installed.
- **Source:** valid UTF-8, no larger than the offering's limit and the local one. Empty source is allowed only when the
  runtime defines a value for it.
- **Time limit:** within the offering's range.
- **Maximum price:** must fit.

Nothing runs during validation. Test every CO-01 refusal.

### 5. Evaluate one source in a separate worker process that limits itself first

**Done** in `runtime/worker.rs` and `runtime/launcher.rs`, with the hidden `talksphere compute-worker`. The worker is also marked non-dumpable, because a core-dump helper configured as a pipe ignores the core size limit. `tests/cli.rs` runs the real binary on a value, an error, an oversized result, memory exhaustion and an endless loop.


Add a hidden `talksphere compute-worker` entry. It reads one request from stdin and, before evaluating, sets its own
limits with `setrlimit`: CPU seconds slightly above the time limit, address space, open files and no core dumps. It
then evaluates with the engine, converts the completion value with `String` and writes one bounded framed reply.

The parent starts the worker without a shell, with an empty environment and a private working directory, and kills it
at the deadline. A worker that dies, writes garbage or cannot start is an infrastructure failure, never a language
error. Test:

- a value, an exception, a syntax error and an infinite loop killed at the deadline;
- exhausting memory, and a worker that exits early;
- that no environment variable or file is visible.

### 6. Time the execution interval on a monotonic clock and choose the outcome

**Done** in `runtime/launcher.rs` (clock and deadline) and `completion.rs` (`from_observation`).


The parent's clock starts immediately before the worker is given the source and stops at the worker's reply or at the
deadline. The billed time is the measured time rounded up, at least 1 ms, and no more than the limit. The limit wins
unless the reply was observed strictly before it. Late output never changes the outcome or the price.

Worker startup is inside the interval (§3 counts runtime startup), so it is billed. Keep it short, and measure it in
step 16.

Test the CO-04 and CO-06 rules with a controllable clock and runtime: coarse zero readings, a reply exactly at the limit,
and delayed termination.

### 7. Bound result and diagnostic text as settled upstream

**Done.** The engine and worker bound results and diagnostics; an oversized result becomes the billed `executionError` with the diagnostic "result text exceeds maximumResultBytes".


Apply the settled #26 rule. The offering advertises the result bound the node can carry within its Services value
budget, and an oversized result ends as the settled billable outcome. Diagnostics are optional, truncated at a UTF-8
boundary and never parsed. Test the bound exactly, one byte over, invalid UTF-8 from the worker, and diagnostic
truncation.

### 8. Encode, decode and validate completion records

**Done** in `completion.rs`, with every CO-07 mutation and CO-07A.


Encode the three outcomes with their allowed fields. The requester validates:

- the field combinations;
- billed time within 1 and the limit;
- the exact recalculated price, no more than the accepted maximum;
- `timeLimitReached` billing the limit at the maximum price.

Test every CO-07 mutation and an empty result.

### 9. Check completions locally by independent re-execution

**Done** in `check.rs` with the CO-10 matrix; the trust feedback comes with the `compute-check` command (step 15).


`check(input, completion, deterministic)` re-runs the source with the local worker under the same pair and limit.

- `pass` when both results are equal byte for byte;
- `fail` only when they differ and the requester declared the source deterministic;
- `inconclusive` otherwise, including errors, time limits and an unavailable runtime.

It never contacts the provider and never refunds. Feed the outcome to local trust: a `fail` lowers it through the
existing policy event. Test the CO-10 matrix.

### 10. Serve Computation through Services with a reserved maximum and a metered final price

**Done** in `computation/service/` with `standard.rs`. Services now runs a provider's `execute` outside its coordinator lock, so a computation running for seconds does not block other operations. Tests settle every outcome against a real Ledger.


Add the provider adapter and requester client:

- **Assessment:** quotes the exact maximum price. The requester's own calculation must match it.
- **Execution:** journals the attempt before starting the worker, runs it once and stages the completion record.
- **Settlement:** Services settles the final price and releases the rest of the reservation.

Reuse the Services computation fixture and test Ledger settlement for each outcome: CO-03 settles 2 of 60 and releases
58.

### 11. Recover accepted computations without ever executing one twice

**Done.** `Started` is journaled before the worker starts; `ComputationProvider::recover` aborts interrupted attempts and `service::recovery::resume` delivers the coordinator's decisions. Tests cover every SV-09 cut and a crash during a run.


The participant journal records an attempt before the worker starts.

- **After a crash:**
  - an attempt with a recorded completion is resumed from that completion;
  - an attempt that started without one becomes an uncharged service failure.

  Neither is executed again (CO-09).
- **Lost reply:** the outcome is unknown, as for every other service.
- **Withdrawn runtime:** a runtime removed before execution makes the accepted attempt an uncharged failure.

Run the Services SV-09 cuts. Test an external counter that must increment exactly once.

### 12. Bind Computation invocations to Peer Protocol requester plans

**Done** in `computation/wire.rs`, with an endpoint test between two engines.


Add `wire`, the requester's `Remote::invoke(input, bound)`. It plans one invocation with the maximum price
calculated locally from the offering and the spending bound. Add an endpoint test between two engines for each outcome
and for refusals before acceptance.

### 13. Admit computation only from identities the operator trusts

**Done** in `service/provider.rs` (`Admission`). Trust and capacity are checked at assessment and again before the worker starts; the trust threshold itself comes from node configuration (step 14).


Running code is the riskiest service a node offers. By default:

- **Untrusted identities:** a node refuses computation from them before acceptance, uncharged, as `resource_limit`.
  Paying is not enough.
- **Trusted identities:** limited to one running computation per identity and a node-wide concurrency bound (default 2).
- **Operator setting:** the trust needed is configurable as `minimumTrust` in the computation section. The operator
  may lower it, but zero is refused.

Test refusal of an untrusted peer with no charge, the per-identity and node-wide bounds, and a trusted peer being
admitted.

### 14. Add a computation section to node configuration, the registry and the Board

**Done.** `minimumTrust` is a top-level member of the section (millionths of local trust, 1 to 1000000); `running`, `perIdentity` and `memoryBytes` (256 MiB) are capacity members. Result text defaults to 64 KiB, and Computation values use their own 262144-byte budget.


`node.json` gets an optional `computation` section with:

- pricing;
- time limits;
- source and result bounds;
- runtimes from the installed set;
- `minimumTrust`;
- capacity.

Defaults: 1 credit per second, minimum price 1, 1 ms to 10 s, and 64 KiB of source. A node with the section publishes the
offering after checking it can run every advertised pair (pseudocode §3). Every node registers the requester client.
Test configuration validation, publication and a node without the section.

### 15. Add node-ctl compute and compute-check commands with their help

**Done.** Each validated input and record is kept in `client/computations` for checks; a check's `pass` or `fail` is recorded as a local trust observation of the provider. Help topic: `talksphere help computation`.


- **`compute`:** `--via CONTACT`, `--language L`, `--language-version V`, `--file FILE` (or `--source TEXT`),
  `--max-ms N` and `--max-spend N`. It reserves, invokes, prints the completion record with its price and keeps the
  input and record for checks.
- **`compute-check`:** `--operation ID` and `[--deterministic]`. It re-runs locally and prints the check outcome.

Result and diagnostic text are printed as JSON strings, never interpreted. Update the overview, `help compute`, the
option topics and the CLI tests together.

### 16. Exercise computation between two node processes

**Done** in `tests/computation_process.rs`. Every listed case passes. The untrusted client is refused by the provider's peer policy (trust 0) before Computation sees the request. Worker startup measured 8 to 12 ms billed for a trivial source in a debug build. The test also found that `compute`/`compute-check` replaced an "unsupported operation" placeholder in a control test, which now checks their parameter errors.


A host with a computation section and a trusted client run:

- `1+1` (result `2`, price from billed time);
- a thrown error (`executionError`);
- an infinite loop (`timeLimitReached` at the maximum price);
- an oversized result;
- a local `compute-check` that passes.

Also:

- an untrusted client is refused without charge;
- a crash of the host mid-run never executes the source twice;
- logs never contain the source or result text.

Measure worker startup and record it.

### 17. Document Computation, record acceptance evidence and measure coverage

**Done.** Module README (engine decision, safety layers and their limits), companion documents, ACCEPTANCE (CO-01 to CO-11 including CO-07A), HANDOFF, [walkthrough](../../docs_technical/computation/WALKTHROUGH.md), root README section and roadmap. All required checks pass and 1650 tests pass (2 ignored). Production line coverage is 54124/57958 = 93.38%, and the Computation code (module, composition, commands and kept computations) is 1340/1478 = 90.66%. The release binary grew from 10.3 MiB to 23.9 MiB with Boa; a release worker runs a trivial source in about 4 ms.


Write the module README (purpose, dependencies, the engine decision, the safety layers and what they do not protect
against), the companion documents, ACCEPTANCE (CO-01 to CO-11), HANDOFF, a walkthrough, the root README section and the
roadmap. Run every command required by AGENTS.md and measure production coverage.
