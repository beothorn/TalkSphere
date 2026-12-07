# Computation acceptance evidence

Upstream: CR2SE [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5), Computation
[acceptance cases](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/computation/acceptanceTests/README.md)
CO-01 to CO-11, including CO-07A added when issues #25 and #26 were settled.
Run everything with `cargo test --locked`; focused commands are below.

| Case | Evidence | Command |
|---|---|---|
| CO-01 exact runtime and source | The advertised pair is accepted with its maximum price; another version, a case-changed or malformed language, a pair that is not installed, a source above the offering's or the local bound and a limit outside the range are refused before anything runs; an empty source is accepted. `input::tests::inputs_are_validated_before_acceptance`, `service::tests::refusals_and_failures_are_uncharged` | `cargo test --locked --lib computation::input` |
| CO-02 price vectors and finite reservation | 60000 ms reserves 60, 1201 ms costs 2, 1 ms costs 1, rate 0 with minimum 3 costs 3; zero, inverted, duplicate, foreign-issuer, fixed-price, check-price and overflowing offerings are refused. `terms::tests::*` | `cargo test --locked --lib computation::terms` |
| CO-03 result completion | A result at 1200.1 ms bills 1201 ms for 2 credits and releases 58 of the 60 reserved; the result is the language's String conversion, not printed output (there is no console). `completion::tests::results_and_errors_bill_measured_time`, `service::tests::every_outcome_settles_its_metered_price`, `runtime::engine::tests::*` | `cargo test --locked --lib computation::service` |
| CO-04 measured interval | The clock starts as the source is handed to the worker, so worker startup and parsing are billed; conversion to text happens in the worker before it replies, so it is billed, a conversion that throws is an execution error and one that never ends reaches the limit; 0 ms and 0.1 ms bill 1 ms; only the monotonic clock is used. `runtime::launcher::tests::replies_deadlines_and_failures`, `completion::tests::*`, `runtime::engine::tests::errors_and_bounds` | `cargo test --locked --lib computation::runtime` |
| CO-05 language errors | Syntax errors and thrown values are billed `executionError` completions with an optional bounded diagnostic, not service failures. `runtime::engine::tests::errors_and_bounds`, `completion::tests::results_and_errors_bill_measured_time`; process: a thrown error | `cargo test --locked --test computation_process` |
| CO-06 limit and race precedence | A reply at or after the deadline is `timeLimitReached` billing the limit at the maximum price, even observed late; the worker group is killed at the deadline. `runtime::launcher::tests::replies_deadlines_and_failures`, `completion::tests::limits_and_failures`; process: an endless loop at 1500 ms costs 2 | same |
| CO-07 completion shape and price | Unknown and empty outcomes, missing result, result with diagnostic, error with result, limit with result or diagnostic, billed 0 or above the limit, wrong or non-maximum prices and wrong types are refused; an empty result and an extension field are valid. `completion::tests::records_are_validated` | `cargo test --locked --lib computation::completion` |
| CO-07A result size bound | With `maximumResultBytes` 16, 16 bytes are a result and 17 bytes (or the worker's too-large reply) a billed `executionError` at 1201 ms for 2; a received result above the bound is refused; an offering without the bound is refused. `completion::tests::oversized_results_are_execution_errors`, `terms::tests::invalid_offerings_are_refused`; process: a 52-byte result above 32 | same |
| CO-08 execution boundary and startup failure | Peer source cannot reach host facilities (no require, process, fetch, timers), name a program or install a runtime; a worker that cannot start, dies or replies badly is an uncharged service failure; the worker limits its CPU, memory, files and core dumps itself. `runtime::engine::tests::no_host_facilities_exist`, `runtime::launcher::tests::*`, `service::tests::refusals_and_failures_are_uncharged`; real worker: `tests/cli.rs` `the_compute_worker_serves_one_request` | `cargo test --locked --test cli` |
| CO-09 no silent re-execution | `Started` is journaled before the worker starts; at every SV-09 cut and after a crash during a run the source runs at most once, the interrupted attempt is failed without a charge, and a new invocation is a separate, separately priced attempt. `service::tests::a_computation_reopens_at_every_boundary`, `a_crash_during_a_computation_never_runs_it_twice`; process: a provider killed mid-run | `cargo test --locked --lib computation::service` |
| CO-10 independent check matrix | (42,42,deterministic) pass, (42,43,deterministic) fail, (42,43) inconclusive, (42,limit) inconclusive, (error,42) inconclusive, (42,unavailable) inconclusive, a missing runtime inconclusive; the provider is never contacted and nothing is refunded. `check::tests::the_check_matrix`; process: `compute-check` passes and an endless loop is inconclusive at no cost | `cargo test --locked --lib computation::check` |
| CO-11 concurrency and recovery | While one computation of a requester runs, another is refused before acceptance; completions and charges stay correlated; Services runs a provider's execution outside its coordinator lock so a long computation never blocks other operations. `service::tests::running_computations_are_bounded`, `services::tests::runtime::execution_runs_outside_the_coordinator_lock` | `cargo test --locked --lib computation::service` |

Process evidence over real `serve --node-root` processes (`tests/computation_process.rs`): a provider with a
`computation` section and two outbound-only clients. The trusted client runs a value, a thrown error, an endless loop
and an oversized result at metered prices, refuses a bound below the maximum, checks a result locally (pass) and an
endless loop (inconclusive) at no cost. The untrusted client, which holds credits, is refused without charge. The
provider is killed during a computation; after its restart the attempt is failed, uncharged and not run again, and new
work is served. No log of any node contains the source or result text. A trivial computation is billed about 10 ms
in a debug build (a worker runs a trivial source in about 4 ms in a release build), which is the worker's startup and
Boa's initialization.

Over real Peer Protocol endpoints between two engines (`endpoint::tests::computation`), each outcome settles its metered
price, a worker failure costs nothing, and refusals before acceptance (unadvertised pair, limit outside the range, bound
below the maximum, source above the provider's bound) are uncharged.

## Coverage

Production line coverage, measured with the [coverage procedure](../../../docs_technical/coverage.md): 54124/57958 = 93.38% for the
crate, and 1340/1478 = 90.66% for the Computation module with its composition, control commands and kept computations.

## Known limits

- One runtime: JavaScript on Boa. Boa is slower than the common engines, so the same source costs more time here.
- The safety layers are defence in depth for trusted requesters, not a sandbox against a determined attacker.
- The provider's measurement includes worker startup. That is allowed (section 3) and small, but it varies with the
  host's load.
- Kept computations (32) are the requester's only record for checks; the provider keeps no input.
