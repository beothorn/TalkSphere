# Client journey acceptance evidence

Status: in progress ([plan](../../plans/14_Client_journey/PLAN.md), roadmap milestone 17). This record starts as the gap inventory of
plan step 1 and becomes the acceptance matrix in step 28.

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
