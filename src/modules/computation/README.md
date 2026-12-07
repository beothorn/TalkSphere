# Computation

Status: **complete** for this proof of concept (roadmap milestone 21, [plan](../../../plans/20_Computation_module/PLAN.md)).

Paid, time-bounded evaluation of requester-supplied JavaScript, following
[CR2SE Computation](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/computation/README.md)
(`cr2se.computation` version 1) at [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5).
A provider sells the evaluation of a source under a time limit. The requester reserves the maximum price at that limit;
the provider charges only for the measured time and returns the result text, the language error or the fact that the
limit was reached. Any node can buy; a node offers it only with a `computation` section in `node.json`, and runs code
only for identities its operator trusts. The requester can check a result by running the same input locally.

## How it works

1. **Terms** (`terms.rs`): an offering's metered pricing (minimum price plus a rate per billed millisecond), time range,
   source and result bounds and runtime pairs. Prices use exact ceiling arithmetic.
2. **Input** (`input.rs`): the language, its exact version, the source and the time limit. The provider refuses before
   acceptance, without a charge, anything it cannot run.
3. **Runtime** (`runtime/`): the launcher starts one worker process per evaluation, starts a monotonic clock as it hands
   over the source and kills the worker at the deadline. The worker evaluates with the engine and replies once.
4. **Completion** (`completion.rs`): the billed time is the measured time rounded up to whole milliseconds, at least 1 and
   at most the limit. A reached limit bills the limit at the maximum price; a result above `maximumResultBytes` is a
   billed `executionError`; a worker failure is no completion and is not charged.
5. **Service** (`service/`): the Services client and provider. The provider journals `Started` before the worker starts,
   so a crash never runs a source twice: the interrupted attempt is failed without a charge after the restart.
6. **Check** (`check.rs`): re-running a kept input locally with the same limit. Equal results pass; different results fail
   only when the requester declares the source deterministic; anything else is inconclusive.

## Engine decision

The JavaScript engine is [Boa](https://github.com/boa-dev/boa) (`boa_engine`, pinned to `=0.22.0` with default features
off):

- **It fits the crate.** Boa is pure Rust, so the crate keeps `unsafe_code = "forbid"` in its own code and needs no C
  toolchain.
- **It has no host facilities.** Without runtime extensions it is ECMAScript only: no files, network, timers, process or
  console. Tests check that `require`, `process`, `fetch`, `setTimeout` and similar names do not exist.
- **It matches the specification.** It returns a script's completion value and implements the ECMAScript `String`
  conversion; an empty source evaluates to `undefined`.

The pair is advertised as `("javascript", "ECMAScript 2024")`, because the engine passes the subset this module relies
on: evaluation values, `String` conversion, errors, and the empty source.

Alternatives considered:

- QuickJS or Lua bindings would be faster, but need a C toolchain and `unsafe` bindings.
- An external interpreter process (for example `node`) would make the advertised runtime depend on whatever is
  installed, and a peer-chosen runtime must never select a program.

Boa is the largest dependency in the crate: the release binary grew from 10.3 MiB to 23.9 MiB.
Starting a worker and evaluating a trivial source takes about 4 ms in a release build (9 ms in a debug build), and this
startup is part of the billed time.

## Safety layers

CR2SE requires no particular sandbox and leaves every security decision to the provider (section 16). TalkSphere layers
its own:

- **Who:** a node runs code only for requesters whose local trust reaches `minimumTrust` (at least 1, never 0). Paying
  is not enough. Trust is checked at assessment and again just before the worker starts. Untrusted requests are refused
  before acceptance and cost nothing.
- **How many:** at most `perIdentity` (1) computations per requester and `running` (2) on the node at once.
- **What it can reach:** Boa without extensions has no file, network, timer or process facilities.
- **Where it runs:** each evaluation is a separate `talksphere compute-worker` process started without a shell, with an
  empty environment, an owner-only working directory and no standard error.
- **What it can use:** before evaluating, the worker sets its own CPU-time limit (one second above the time limit),
  address-space limit (`memoryBytes`, 256 MiB), open-file limit and no core dumps. It also marks itself non-dumpable and
  asks to be killed if its parent dies.
- **How long:** the provider kills the worker's whole process group at the deadline.

What this does not protect against: a bug in Boa or in the kernel that lets source escape the process; side channels
(timing, cache, memory pressure on the host); and denial of service within the limits a trusted requester is allowed.
Run computation only for identities you trust.

## Responsibilities and boundaries

- **Callers:** node composition (`composition/node/families/computation.rs`) installs the client on every node and the
  provider when configured. The `compute` and `compute-check` control commands buy and check computations. The hidden
  CLI command `compute-worker` runs one evaluation.
- **Dependencies:** Board (offerings), Services (the coordinator, pricing and settlement), Peer Protocol (`wire.rs` plans
  invocations), Messaging pricing helpers, the Ledger (only through composition, for trust), and Boa.
- **Why the boundaries:** the module knows nothing about trust scores, files or processes beyond its own worker. Trust
  is a decision passed in (`Admission::trusted`), the worker program is passed in (`launcher::Worker`), and the module
  executes nothing that a peer names: a runtime pair from a peer is only compared with the installed list. Services, not
  this module, decides commitment and settlement; this module only stages exactly one record per accepted attempt.

## Build, run and test

```sh
cargo build --locked
cargo test --locked --lib computation
cargo test --locked --lib endpoint::tests::computation
cargo test --locked --test computation_process
docs_technical/computation/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
```

See `talksphere help computation`, the [walkthrough](../../../docs_technical/computation/WALKTHROUGH.md) and the
[acceptance evidence](ACCEPTANCE.md).
