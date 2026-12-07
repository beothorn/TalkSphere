# Full client journey plan

Roadmap milestone 17. Complete: all 28 steps are implemented; see the [acceptance evidence](../../docs_technical/client-journey/ACCEPTANCE.md), the
[walkthrough](../../docs_technical/client-journey/WALKTHROUGH.md) and the [Android handoff](../../docs_technical/client-journey/HANDOFF.md).

## Checklist

- [x] **1.** Reconcile the journey with the PoC story and the completed evidence.
- [x] **2.** Add bounded node configuration for each optional service family.
- [x] **3.** Compose several families in one node registry and Board.
- [x] **4.** Give owners the node's protected identity as signer and agreement holder.
- [x] **5.** Install the Messaging family in server and client nodes.
- [x] **6.** Install the Hosted Publications family in server and client nodes.
- [x] **7.** Install the publisher-served Page and feed families in reachable nodes.
- [x] **8.** Publish each node's identity encryption credential on its Board.
- [x] **9.** Let outbound-only clients earn server credits across every installed family.
- [x] **10.** Extract redundancy rules from Storage-specific replica records.
- [x] **11.** Protect server-hosted content as sealed replica items.
- [x] **12.** Recover hosted content from client replicas after local loss.
- [x] **13.** Exclude failed holders and expose the credit float that maintenance needs.
- [x] **14.** Add durable client catalogs for messages, publications and subscriptions.
- [x] **15.** Add commands to send messages to several servers.
- [x] **16.** Add commands to receive and manage messages.
- [x] **17.** Add commands to publish and update hosted pages.
- [x] **18.** Add commands to read pages from several servers.
- [x] **19.** Add commands to post to feeds.
- [x] **20.** Add commands to follow and read feeds.
- [x] **21.** Document every new command and option in overview and detailed help.
- [x] **22.** Run the journey across two servers and several clients.
- [x] **23.** Exercise client disconnection, server restart and replica repair.
- [x] **24.** Exercise unknown outcomes, quota refusals and insufficient credits.
- [x] **25.** Verify logs and replies exclude secrets, plaintext and content.
- [x] **26.** Simulate the journey at scale with the policy harness.
- [x] **27.** Publish an operator walkthrough of the journey.
- [x] **28.** Complete the journey acceptance evidence and handoff.

## Baseline, scope and review

First planned on 2026-11-22 in 17 steps; revised on 2026-11-25 in 28 against
the completed modules and [CR2SE 24c1cf1](https://github.com/beothorn/CR2SE/tree/24c1cf1a427ff655f17bdb27d7f3e38d9885264a).
It builds on [peer policy](../12_Peer_policy/PLAN.md),
[Messaging](../11_Messaging_module/PLAN.md), [Static Pages](../15_Static_pages/PLAN.md)
and [Public Feeds](../16_Public_feeds/PLAN.md). Hosted Publications was accepted
upstream in [3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584) and
[CR2SE #14](https://github.com/beothorn/CR2SE/issues/14) closed on 2026-11-26.

- [PoC topology, policy and end-to-end story](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/PoC.md#topology-and-initial-policy).
- [Redundancy](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/Redundancy.md).
- [Messaging example: redundant delivery](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/messaging/README.md#17-example-redundant-delivery).
- [Hosted Publications](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/hosted-publications/README.md).

This proves, entirely over CR2SE and before Android work starts, that clients
that only connect outward can use TalkSphere servers to exchange messages, publish
pages and post to feeds, and pay with their own resources.

- **Servers:** S1 and S2 accept connections and provide Messaging and hosted
  publications, so content placed at both survives the loss of one.
- **Clients:** several client-profile nodes stand in for phones: they never
  accept incoming connections, connect to both servers and go offline at times.
- **Credits:** clients earn server-issued credits by providing Storage and spend
  them at that server. A finite bootstrap grant stays an option, off by default.
- **Redundancy:** each server keeps hosted data as replica sets at clients.
  Tests use a small target; the planned default of about ten is simulated.

Clients are driven through `node-ctl`. Every command maps directly to CR2SE
requester operations; profile appearance, subscriptions and history stay in the
client catalogs and never in the server.

Out of scope: interoperability with other implementations, Discovery (clients
exchange contact QR codes or IDs), the Node API, public file sharing and
computation.

## Execution rules

Follow [AGENTS.md](../../AGENTS.md) in each step: unit tests with failure and
boundary cases, process tests where behavior crosses processes, help with every
new command, companion contracts and production coverage above 80%
([procedure](../../docs_technical/coverage.md)). Keep composition under `src/composition/`,
CLI behavior under `src/cli/` and protocol fixes in their owning modules. Commit
each verified step separately. Search upstream issues before filing a confirmed
protocol defect and keep the record under [CR2SE bugs](../../CR2SE%20bugs/README.md).

Dependencies: 2-4 precede 5-8; 10 precedes 11-13; 14 precedes 15-20; 22-25 need
all earlier steps.

## Details

### 1. Reconcile the journey with the PoC story and the completed evidence

Map each journey goal to existing evidence from the minimum node, peer policy,
Messaging, pages and feeds, and list what only the composed journey proves in
`docs_technical/client-journey/ACCEPTANCE.md`. Pin the accepted revision 3219a71, then correct handoff notes that are out of date (the `contentSize`
pricing change the Hosted Publications handoff calls unpushed is now upstream as
5432a68). Documentation only.

### 2. Add bounded node configuration for each optional service family

Extend `node.json` with optional `messaging`, `hostedPublications`, `pages` and
`feeds` sections holding offering terms and finite capacity; an absent section
installs nothing, so existing roots keep their behavior. Validate against the
Services value budget and the family term parsers before any effect. Show the
sections in `node-show`. Test defaults, unknown members, bounds and old files.

### 3. Compose several families in one node registry and Board

Replace the Storage-only catalogue and offering preparation with a composite
that tries each installed family's standard (the `Recognized` helper of
`examples/feeds/owners.rs`, moved to composition and reused by the examples).
Publish every installed offering after recovery. Generalize the stale Board
withdrawal, which today handles only Storage, to every family. Test each
combination, a withdrawn family, and a definition no family recognizes.

### 4. Give owners the node's protected identity as signer and agreement holder

`owners::open` receives only the public identity today. Pass it one shared
`NodeIdentity` from the same protected store Transport authenticates with, without
a second open of the locked store. Test that signing and agreement work while the
node runs and that no private key reaches a reply or log.

### 5. Install the Messaging family in server and client nodes

Open the store and journal, recover the participant, register provider and
client, and call `service::recovery::resume` before publication, in the order of
the Messaging handoff. Fill `ReleasePolicy` and `PendingLimits` from peer policy
and issue release credits through the Ledger. Client-only nodes register the
requester alone. Test present, absent, crash and reopen.

### 6. Install the Hosted Publications family in server and client nodes

Compose it the same way, following the Hosted Publications handoff, with release
credits and the per-publisher limit. Cite the accepted revision in help and
documentation. Test startup, recovery, refusal limits and
withdrawal.

### 7. Install the publisher-served Page and feed families in reachable nodes

Compose the direct `cr2se.page` and `cr2se.open-social-messaging` providers and
requesters for nodes that accept connections. A phone-profile client installs only
the requester side. Test each alone (PF-13) and together, and recovery before
publication.

### 8. Publish each node's identity encryption credential on its Board

Publish `identityEncryption` from the persistent encryption key with
`messaging::credential::field_value`, and make `fetch` report a contact's verified,
absent or invalid credential. An invalid credential leaves offerings usable and
never yields a key. Test all three and key stability across a restart.

### 9. Let outbound-only clients earn server credits across every installed family

Configure the server's wanted Storage and let clients fulfil it over their own
connection with the existing `fulfil`. The path exists; prove that credits earned
this way buy Messaging and hosted placements at that server. Test exact balances,
budget exhaustion and a disconnect during the store.

### 10. Extract redundancy rules from Storage-specific replica records

As the policy handoff requires, separate item, placement, confirmation and report
rules from Storage lease fields so Messaging and hosted placements reuse them.
Keep the book file format readable and replica behavior unchanged. Test old book
files and every counting rule.

### 11. Protect server-hosted content as sealed replica items

Register each committed placement, with the metadata needed to restore it, as a
replica item and drop the item when the placement ends. A sealed record must fit
one Storage object (16384 bytes, 41 of them sealing overhead) while hosted content
may itself be 16384 bytes, so split larger records into bounded, ordered,
hash-bound parts. Store the index durably before exposing an item. Test boundary
sizes, a failure between parts, removal and restart.

### 12. Recover hosted content from client replicas after local loss

Retrieve over the holders' connections, open with the node data key and verify
the plaintext hash before re-inserting through the family's own validation. Never
replace newer local state with an older replica, resurrect a removed placement or
repeat a charge or release. Recovery needs the replica book, index and key, so
state that they must survive or be backed up. Test a lost local copy, a tampered
replica, an offline holder and a partial set.

### 13. Exclude failed holders and expose the credit float that maintenance needs

Do not offer an item to a holder that failed a conclusive check on it, and show
in `replicas` the credits the node holds at each holder against what upcoming
checks and renewals cost. Do not acquire credits automatically. Test exclusion,
inconclusive checks (never exclusion) and an underfunded holder.

### 14. Add durable client catalogs for messages, publications and subscriptions

Persist placements with size, expiry and contact (also the `Placements` pricing
port); received messages deduplicated by `(senderId, messageId)`; subscribed
publishers with hosts, cursors, verified posts and conflicts. Bounded,
owner-only, atomic files scoped to the local identity. Test reopen, corruption,
foreign records, full catalogs and write failure. Catalog before acknowledging a
reply so a paid placement is never lost.

### 15. Add commands to send messages to several servers

`node-ctl message-send` resolves the contact's verified credential, encrypts once
and places the identical signed message at each chosen server, with a spending
ceiling per server and a total. Reading files and writing output stay on the
control client. Report each server separately. Test a missing credential, one
server failing, insufficient credit and an exact retry after a lost reply.

### 16. Add commands to receive and manage messages

`message-inbox` discovers pending messages at each server, `message-read`
recovers, verifies, decrypts and deduplicates to a new owner-only file, and
`message-status`, `message-renew`, `message-check` and `message-remove` act on
cataloged placements. Report timely checks through `Owners::observe`. Test
replicas, tampering, duplicates and release credits.

### 17. Add commands to publish and update hosted pages

`page-publish` and `page-update` build a manifest and resources from a local
directory (safe paths, no symlink escape, finite size), public or for named
readers, and place them at several servers with a ceiling, keeping each resource
as long as any manifest naming it. Test restricted access, partial placement,
update and removal.

### 18. Add commands to read pages from several servers

`page-get` picks the best verified version across servers, reports equivocation
and opens restricted content locally, writing to a new directory. Direct pages use
the same command against a publisher's offering. Test a stale host, omission, a
hostile path and an unauthorized reader.

### 19. Add commands to post to feeds

`feed-post` builds and signs one message with optional attachments and places it
at several servers or in the node's own direct feed; `feed-withdraw` removes local
or hosted copies. Test restricted posts, sizes, partial placement and retry with
the same message ID.

### 20. Add commands to follow and read feeds

`feed-follow`, `feed-unfollow`, `feed-read` and `feed-show` read hosted and direct
feeds within a budget, merge through the durable view and continue from stored
cursors. A missing host does not hide posts from another. Test merging,
conflicts, paging and restart.

### 21. Document every new command and option in overview and detailed help

Each command step adds its own help and CLI tests; this step completes the
`message`, `page` and `feed` topics, the overview, README examples, control
protocol companion and the node configuration reference, and checks that every
option spelling resolves.

### 22. Run the journey across two servers and several clients

In `tests/journey_process.rs`, run S1, S2 and the clients as separate processes.
Clients earn credits, publish pages and posts at both servers, read each other's,
and exchange encrypted messages while the recipient is offline, then remove a copy
for release credits. Assert every balance and redundancy state exactly.

### 23. Exercise client disconnection, server restart and replica repair

Disconnect during uploads and recovery, restart one server, stop one entirely and
delete one server's local hosted copy. Assert availability from the other server,
restoration from client replicas and no second charge.

### 24. Exercise unknown outcomes, quota refusals and insufficient credits

Lose replies after commit, exceed quotas and run out of credits for each family.
Unknown outcomes are never retried silently, refusals cost nothing, and release
credits and issuance apply once.

### 25. Verify logs and replies exclude secrets, plaintext and content

Run the journey at trace level and search logs, control replies and journals for
private keys, message plaintext, restricted content and other identities'
placement IDs.

### 26. Simulate the journey at scale with the policy harness

Add message, page and feed flows with churn and abusive peers, sweep replica target
and check cadence, and record results in `docs_technical/policy/SIMULATIONS.md`, labelled as
model figures.

### 27. Publish an operator walkthrough of the journey

Write `docs_technical/client-journey/WALKTHROUGH.md` with commands that were run and their
output; it is the reference for the Kotlin client.

### 28. Complete the journey acceptance evidence and handoff

Complete the acceptance record, write the Android handoff listing every CR2SE
operation and policy relied on, update the node and module handoffs, the roadmap
and README, run the full checks and record coverage and known limits.
