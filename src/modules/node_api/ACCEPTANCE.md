# Node API acceptance evidence

Upstream: CR2SE [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5), Node API
[acceptance cases](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/node-api/acceptanceTests/README.md) API-01 to API-15. Module tests use fake ports over real socket pairs
(`operations_tests.rs`); the process test repeats the flow with real modules (`tests/node_api_process.rs`).

| Case | Evidence | Command |
|---|---|---|
| API-01 session authorization | Version 1 and a token open a session reporting the four limits; wrong and malformed tokens, an operation before opening and version 2 are refused and close the session without node details; only loopback addresses can be configured. `sessions_open_only_with_version_1_and_a_token`, `tokens::tests::*`, `composition::node::api::config::tests::sections_are_validated`; process: wrong token, version 2, revoked client | `cargo test --locked --lib node_api` |
| API-02 lines and correlation | A request split at every boundary, including inside a multi-byte character, is processed once; several in one read are answered by ID; a slow request finishes after a fast one; progress events have no `id` or `ok`. `framing::tests::*`, `responses_correlate_out_of_order`, `metadata_and_values_are_exact` | same |
| API-03 parser and ID limits | Invalid UTF-8, duplicate members, malformed JSON, depth 33, 1048577 bytes, a 129-byte ID and a duplicate active ID close the session; 1048576 bytes and a 128-byte ID are accepted; unknown operations get `unknown_operation`. `framing::tests::*`, `envelope::tests::*`, `parse_failures_and_duplicates_close_the_session` | same |
| API-04 blob lifecycle | The exact create/write/finish/read/close sequence, reading at the end, the empty blob. `blobs::tests::the_blob_lifecycle`, `blobs_over_the_wire` | same |
| API-05 blob validation and quotas | Gaps, overlaps, writes past the length, empty and 65537-byte chunks, read lengths 0 and 65537, offsets past the end, non-canonical Base64, early finish, unfinished reads and writes after finishing are refused without change; session and node quotas give `resource_limit`. `blobs::tests::*`, `blobs_over_the_wire` | same |
| API-06 ownership and pinning | Another session's blob and connection are `invalid_handle`; a pinned blob cannot be closed until its invocation ends; handles are never paths; ending a session deletes its blobs. `sessions_own_their_handles`, `values::tests::*`; process: dropped session | same |
| API-07 connections | Open with the expected ID, list (own connections only), ping, close; bad ports, another identity and a refused destination fail without a handle. `connections_are_scoped`; process: pinned connection, ping, list | same |
| API-08 metadata and translation | The Board keeps U64_MAX unrounded; arguments with U64_MAX, int64 minimum, negative zero, inline bytes and text and byte blobs reach the port exactly; large results become blobs. `values::tests::*`, `metadata_and_values_are_exact`; process: Board, definition, 5000-byte store from a blob, a text-blob result | same |
| API-09 budgets and issuer | Missing issuer or bound, a changed service, a quote above the bound, the per-request cap, the total budget and a foreign blob are refused before spending; a metered final price is settled (Computation: reserved 2, charged 1). `invocations_respect_issuer_bound_and_budget`, `budgets::tests::*`; process: cap, exhausted tiny client, budgets after a restart | same |
| API-10 offer | An offer reaches an installed provider and is `unsupported` otherwise; nothing is installed. `offers_and_checks`; node: only wanted Storage within the resource price | same |
| API-11 checks | The check result is computed locally with its price; a zero bound is allowed; a service without a remote check is `unsupported`; the node answers `inconclusive` without expectations. `offers_and_checks` | same |
| API-12 Ledger operations | Balance, transfer (121-byte order, 32-byte key, 64-byte signature, maximum fee), transfer lookup and redemption pass exact values; wrong lengths are refused. `ledger_operations_are_exact`, `peer_protocol::tests::claim::*` | same |
| API-13 third-party results | `transfer_fee` and `settlement_state` (settled and unsettled) are returned beside the service result and counted against the budget. `invocations_respect_issuer_bound_and_budget` (module); `an_application_pays_with_third_party_credits` over real nodes | same |
| API-14 cancellation and session loss | Cancel is acknowledged separately and the request still ends with its own `cancelled`; cancelling an unknown ID is false; a dropped session cancels its work and deletes its blobs. `cancellation_and_session_loss`; process: cancelled computation, dropped session | same |
| API-15 large output and diagnostics | Result blobs are created only after the whole result validated and removed if they do not fit; no response or log contains a token or computed text. `values::tests::results_encode_with_blobs`; process: log scan | `cargo test --locked --test node_api_process` |

## Coverage

Production line coverage, measured with the [coverage procedure](../../../docs_technical/coverage.md): 56158/60320 = 93.10% for the
crate, and 1884/2173 = 86.70% for the Node API module and its composition.
