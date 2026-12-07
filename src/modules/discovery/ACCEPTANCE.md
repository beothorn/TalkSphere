# Discovery acceptance evidence

Upstream: CR2SE [554246b](https://github.com/beothorn/CR2SE/tree/554246ba529f6f25e5a7d18350715f1d4d1ae69b), Discovery
[acceptance cases](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/discovery/acceptanceTests/README.md).
Run everything with `cargo test --locked`; the focused commands are below.

| Case | Evidence | Command |
|---|---|---|
| DI-01 canonical vectors | Pinned address vector reproduced byte for byte; share and trust vectors computed independently (Python `hashlib` and `cryptography`) match; record ID excludes the signature. `codec::record::tests::the_address_vector_is_exact`, `the_share_and_trust_vectors_are_exact` | `cargo test --locked --lib discovery::codec` |
| DI-02 endpoints | IPv4, IPv6 and DNS forms, ports 1 and 65535, every listed rejection, canonical unsigned order. `codec::endpoint::tests::*`, `record::tests::address_endpoint_sets_are_validated` | same |
| DI-03 validation | Wrong key, modified bytes, bad signature, truncation, share byte 2, score above one billion, `issuedAt >= expiresAt` (CR2SE bugs/0013), unknown domain; scores 0 and 1e9 valid. `record::tests::invalid_records_are_rejected`, `trust_score_bounds_are_valid` | same |
| DI-04 currency | The four boundary cases and overflow. `currency::tests::*` | `cargo test --locked --lib discovery::currency` |
| DI-05 atomic index | Price 8, acceptance order, `storedUntil` 1040 and 1020, random IDs, all-or-nothing on duplicates, bad signatures, limits and write failure; restart keeps exact bytes. `index::tests::a_valid_batch_is_accepted_atomically`, `an_invalid_batch_leaves_nothing`, `index::store::tests::*`, `service::tests::an_index_batch_runs_through_services_with_its_exact_charge` | `cargo test --locked --lib discovery::index discovery::service` |
| DI-06 supersession | Newer record answers lookups while the older placement keeps its bytes; repeated paid indexing makes separate placements. `index::tests::placements_survive_supersession` | same |
| DI-07 equivocation | Latest selection, tied records ordered by ID, result-limit refusal. `index::tests::identity_lookups_expose_equivocation`; process: `equivocation_withdrawal_and_retention_are_observable` | `cargo test --locked --test discovery_process` |
| DI-08 shares | Withdrawal, tied positive and negative, distance order, complete groups. `index::tests::share_lookups_return_complete_host_groups`; process withdrawal | same |
| DI-09 trust | Exact subject, evaluator order, complete groups, zero kept, no averaging, empty paid answer. `index::tests::trust_lookups_never_combine_scores` | `cargo test --locked --lib discovery::index` |
| DI-10 keys and candidates | Raw identity key (CR2SE bugs/0012), hashed share and trust keys, big-endian XOR, complete candidate groups within `indexerLimit` (CR2SE bugs/0014). `keys::tests::*`, `index::tests::candidates_are_complete_groups_by_distance` | `cargo test --locked --lib discovery::keys` |
| DI-11 identities | Exclusive cursor, immediate `more`, price 2 for empty pages, observations local only. `index::tests::identities_page_with_an_exclusive_cursor` | `cargo test --locked --lib discovery::index` |
| DI-12 trust listing | Three-part cursor through ties, partial cursors refused uncharged. `index::tests::trust_lists_page_through_ties`, `request::tests::malformed_requests_are_rejected` | same |
| DI-13 retention check | Free, passes the exact bytes, one allowance, refused the second time, unauthorized and expired refused, `discovery_record_unavailable` consumes the allowance and fails (CR2SE bugs/0015). `check::tests::retention_outcomes_are_exact`, `index::tests::retention_evidence_requires_entitlement`, `peer_protocol::engine::endpoint::tests::discovery::the_included_retention_check_runs_once_and_reports_lost_bytes`; process restart and loss | `cargo test --locked --lib endpoint::tests::discovery` |
| DI-14 local checks | Pass for honest answers; fail for wrong price, selector, order, superseded, expired, foreign, damaged, duplicated or oversized results and inconsistent `more`; inconclusive for an unusable request. `check::tests::*` | `cargo test --locked --lib discovery::check` |
| DI-15 iterative lookup | Separately bounded queries, nearest first, cycles, budgets, unreachable and tampered candidates, caps. `lookup::tests::*`; process `a_client_finds_and_reaches_servers_it_was_not_configured_with` | `cargo test --locked --lib discovery::lookup` |
| DI-16 recovery and independence | SV-09 at every coordination boundary with native files; a staged lookup keeps its result; codecs used without an indexer; nodes without a `discovery` section unchanged. `service::tests::an_index_batch_reopens_at_every_boundary`, `a_staged_lookup_keeps_its_result_across_a_restart`, `composition::node::offering::tests::*` | `cargo test --locked --lib discovery::service` |

Process evidence over real `serve --node-root` processes (`tests/discovery_process.rs`): three indexers in a chain, a
client configured with one server that resolves a second, looks up a third through a referral and authenticates it at its
signed endpoint; exact prices; a zero-bound query refused without charge; equivocation and withdrawal visible; a
retention check that passes after the indexer restarts and fails after the indexer loses the bytes; trust records
publishing exact local trust; and trace-level logs without key bytes.

## Coverage

Measured with the [production coverage procedure](../../../docs_technical/coverage.md) (`cargo llvm-cov`, every suite
instrumented, all tests passing): 93.30% of production lines in the repository (48144/51600) and 92.41% of the
Discovery module, its node composition and commands (3395/3674 lines in files under a `discovery` path).

## Known limits

- Discovery is exercised only between TalkSphere nodes; no independent implementation was available.
- A node advertises only endpoints it is given (its listening address by default); NAT traversal is out of scope.
- Republishing an own record before it expires is an explicit operator command; nothing spends automatically.
- The included check allowance is counted by the Services coordinator's retained operation records; finished records
  beyond its finite operation limit are not kept forever.
- Candidate beliefs come from Boards this node validated; an indexer that never fetched a peer's Board does not refer to it.
