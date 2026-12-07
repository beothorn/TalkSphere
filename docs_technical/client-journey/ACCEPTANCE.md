# Client journey acceptance evidence

Status: complete ([plan](../../plans/14_Client_journey/PLAN.md), roadmap milestone 17, all 28 steps). The gap inventory below was
written in step 1; the matrix after it is the executed evidence. Run the journey with
`cargo test --locked --test journey_process` (7 tests, about two minutes) and follow the [walkthrough](WALKTHROUGH.md).

Upstream: [CR2SE 3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584), in which Hosted Publications
version 1 is accepted ([beothorn/CR2SE#14](https://github.com/beothorn/CR2SE/issues/14) closed). Sources:
[PoC topology and story](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/PoC.md#topology-and-initial-policy),
[Redundancy](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/Redundancy.md),
[Messaging redundant delivery](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/messaging/README.md#17-example-redundant-delivery).

## Goals against existing evidence

| Journey goal | Already proven | Only the composed journey proves |
| --- | --- | --- |
| Outbound-only clients reach servers and are reached back | Peer policy: `server_calls_an_outbound_only_client_over_its_own_connection`, reconnect and ping tests ([policy acceptance](../policy/ACCEPTANCE.md)) | The same connections carrying Messaging, hosted publications and replica traffic |
| Clients earn server credits by providing Storage | `a_client_earns_credits_by_fulfilling_wanted_storage` | Spending those credits on Messaging and hosted placements at the same server |
| Encrypted messages to an offline recipient, at two providers | Messaging exercise: four nodes in one process ([guide](../messaging/EXERCISE.md)); `service::crash` | Separate `serve` processes, credentials published on Boards, operator commands, a durable inbox |
| Profile pages that phones publish at several hosts | Pages exercise: publisher that only dials out, two hosts in one process ([guide](../pages/EXERCISE.md)) | `node-ctl` publishing from a directory and reading across real servers |
| Feeds: posting, following and a merged view | Feeds exercise: direct and hosted modes, merge ([guide](../feeds/EXERCISE.md)) | Durable subscriptions and cursors, merged view across restarts |
| Servers keep hosted data at client replicas | `a_server_keeps_a_replica_set_at_outbound_clients_and_repairs_it` (opaque items) | Hosted messages and publications as items, and **recovery** after local loss (not implemented anywhere yet) |
| Failures never charge twice; unknown outcomes stay unknown | Minimum node AT-E04, per-module SV-09 crash tests | The same across families and processes in one deployment |
| Logs and replies leak no secrets or content | `logs_and_replies_exclude_secrets_and_foreign_metadata` (Storage) | Message plaintext, restricted publications and encryption keys at trace level |

## Gaps the journey closes

1. `serve --node-root` installs only Storage; `owners::open` receives no signing or agreement authority. Steps 2 to 7.
2. No node publishes `identityEncryption`. Step 8.
3. The replica book carries Storage lease fields, and nothing recovers an item from replicas. Steps 10 to 13.
4. A replica is one Storage object of at most 16384 bytes, 41 of them sealing overhead, while hosted content may be 16384 bytes. Step 11.
5. No durable requester catalog for messages, publications or subscriptions; examples keep them in memory. Step 14.
6. No operator commands for messages, pages or feeds. Steps 15 to 21.

## Out-of-date notes corrected

- The Hosted Publications handoff called the Peer Protocol `contentSize` pricing input a local unpushed commit; it is upstream in
  [5432a68](https://github.com/beothorn/CR2SE/commit/5432a68), and the three recorded questions are settled in 3219a71.

## Executed evidence

Process tests are in `tests/journey_process.rs`; every node is a separate `serve --node-root` process and every client only
connects outward.

| Journey goal | Evidence |
| --- | --- |
| Servers provide the families named in `node.json`; every node installs every requester; Board lists only installed providers | `composition::node::owners` tests (Messaging, hosted, direct page and feed present, absent and withdrawn; PF-13 direct publisher alone); `families::config` and `families::standards` unit tests |
| Each node publishes a verified `identityEncryption` credential; `fetch` reports verified, absent or invalid | owner test `a_direct_publisher_serves_its_page_and_feed_alone`, `commands::peer` unit test, `node_process` fetch assertion |
| Outbound-only clients earn server credits by providing Storage and spend them on Messaging | `earned_credits_buy_messaging_and_hosted_content_is_protected` (no grant; exact balances) |
| Encrypted messages to an offline recipient at two servers; read once; receipt; removal for release credits once | `the_journey_across_two_servers_and_several_clients`, `a_message_reaches_an_outbound_only_recipient_through_a_server` |
| Profile pages published by a phone at two servers, read as the best verified version | `pages_and_feeds_reach_readers_from_two_servers`, the composed journey test |
| Feed posts at two servers and a direct feed, merged once with conflicts apart | `pages_and_feeds_reach_readers_from_two_servers`; `client::follows` unit tests (cursors, conflicts, reopen) |
| Restricted pages and posts open only for the audience | `logs_and_replies_exclude_secrets_plaintext_and_content` |
| Servers protect hosted content as replica items at clients (split parts, crash-safe index) | `replicas::protect` unit tests; earned-credits and composed journey tests (protected, handed to a contributing client, target met) |
| A server rebuilds hosted content after losing its own copy, from a client's replica | `hosted_content_survives_restart_loss_and_a_stopped_server` (store and local sealed part deleted; paid retrieval from the holder; nothing charged again); `protect` restore unit tests (tampered copy refused, expired never restored, newer state never replaced) |
| Restart keeps hosted content; a stopped server only hides its own copies | the same test |
| Failed holders are excluded; the maintenance credit float is visible | `a_failed_check_removes_the_replica_and_lowers_trust` (failed holder refused on its next offer), `a_server_keeps_a_replica_set_at_outbound_clients_and_repairs_it` (underfunded before funding, covered after); `book` unit tests |
| Unknown outcomes are journaled and never retried; quota and credit refusals cost nothing | `unknown_outcomes_quota_refusals_and_insufficient_credits` |
| Redundancy rules exist once and count distinct holders | `replicas::report` tests including copies at one holder; `client::placements` replica test |
| Durable client catalogs (placements, inbox, subscriptions) | `client::durable`, `placements`, `inbox`, `follows` unit tests (reopen, foreign or damaged files, bounds, write failure) |
| Logs and replies exclude private keys, the data key, plaintext, restricted content and foreign placement IDs | `logs_and_replies_exclude_secrets_plaintext_and_content` (trace level on all four nodes) |
| Help for every new command and option | `tests/cli.rs` `journey_help_lists_family_sections_and_commands`; `cli::node_ctl` parsing tests |
| The journey at scale | [simulation results](../policy/SIMULATIONS.md#client-journey-content-flows) (model figures) |

## Known limits

1. **TalkSphere to TalkSphere only.** Family offerings are selected by the identifiers TalkSphere publishes; no other
   implementation was exercised.
2. **Recipient keys travel out of band.** A phone cannot fetch another phone's Board, so senders use the credential the
   recipient shares (`node-ctl credential`); Discovery is out of scope.
3. **Reading a message costs one extra discovery**, to obtain the payload hash the signed recovery request names.
4. **Publisher-side placements are not renewed or removed by command** for hosted pages and posts; they expire. Messages have
   status, renew and remove.
5. **A lost store reply is never resolved automatically.** It stays `unknown_outcome`; a late commit at the server is not
   adopted into the sender's catalog.
6. **Release credits are mirrored once after the committed removal**; a crash between the two needs `own` to reconcile.
7. **Recovery needs the server's replicas directory and data key.** A server that loses its whole node root cannot rebuild
   hosted content; a removal made after the last maintenance pass but before a loss can come back once and then expires.
8. **The contribution rate bounds redundancy.** The simulation shows high targets are rarely met when content arrives faster
   than clients offer to hold it.
9. **Finite profile.** Linux only; payloads, hosted content and page resources at most 16384 bytes; pages at most 32 files;
   feed reads examine at most 64 posts per source.

## Final checks

Run from the repository root on 2026-11-26: `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`,
`cargo test --locked` (2852 tests in 66 suites, all passing), `cargo build --locked`, `cargo run --locked -- --help`,
`talksphere help journey` and `docs_technical/client-journey/walkthrough.sh`. Production line coverage: **90.56%** (42800/47262) with every
suite instrumented; see [coverage.md](../coverage.md) for the per-folder figures and why the command handlers read low.
