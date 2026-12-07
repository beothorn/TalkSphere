# Implementation plan

Implement one module at a time against
[CR2SE](https://github.com/beothorn/CR2SE). The initial baseline is revision
[`8e848eb2e70ef7cd4490a753f9e647fdddcd99fd`](https://github.com/beothorn/CR2SE/tree/8e848eb2e70ef7cd4490a753f9e647fdddcd99fd).
Recheck the upstream module contracts and acceptance tests at each step.

A module is complete only when its contracts and failure behavior are
implemented, unit tests and applicable upstream vectors/acceptance cases pass,
and build/run documentation and discoverable CLI help are current. Document
language-independent protocol defects in [`CR2SE bugs/`](../CR2SE%20bugs/README.md).
Use dependency substitutes to preserve module-by-module development; substitutes
do not demonstrate network authentication or interoperability.

The first module to implement has a
[detailed Transport plan](1_Transport_module/PLAN.md), with single-sentence
checklist steps followed by matching details in the same order. Its folder
number starts at 1 because project setup is already complete; Transport remains
step 2 in this roadmap. The next module has a
[Cryptography plan](2_Cryptography_module/PLAN.md), in folder 2 and roadmap step 3;
all 22 steps are complete, including real primitives, bounded recipient envelopes,
secret lifecycle checks and the Transport adapter; see its [acceptance evidence](../src/modules/cryptography/ACCEPTANCE.md).

Transport substeps 1–24 are complete with injected Identity/Cryptography and
real TCP adapter tests. The [acceptance matrix](../src/modules/transport/ACCEPTANCE.md)
records local evidence and later native supplements. The completed
[server integration evidence](../docs_technical/transport-integration/ACCEPTANCE.md) covers
Linux runtime and real peers; later modules remain required for a minimum useful node.

Identity now has a [detailed plan](3_Identity_module/PLAN.md) in module folder 3,
using upstream revision `d40b6278f24430e814d7fa82094f57261bfcac9f`. The detailed
checklist records all 30 completed steps and verified evidence; see its acceptance matrix
for direct binding, protected Linux storage and recovery scope.
Confirmed new protocol defects are also filed upstream under the contributor instructions.

## Setup and required node modules

- [x] **1. Project setup.** Cargo application/library, module layout, Rust
  gitignore, contributor instructions, protocol bug directory/template, CLI
  overview and detailed help, unit/integration tests, build/run instructions,
  editor tasks and an explicitly unimplemented Transport scaffold.
- [x] **2. [Transport module](1_Transport_module/PLAN.md).** Implement bounded frame codecs, fragmented and
  coalesced I/O, handshake and integrity orchestration, bidirectional streams,
  exact stream-ID allocation, half-close, cancellation, ping, GOAWAY, deadlines
  and resource limits. Exercise upstream TR-01 through TR-15 with test-owned
  socket, clock, Identity and Cryptography adapters. Keep authentication
  substitutes test-only; real-crypto vector checks now pass through the step 3 adapter.
- [x] **3. [Cryptography module](2_Cryptography_module/PLAN.md).** Implement specified primitives and canonical
  constructions, fixed vectors, key lifecycle, content encryption and tamper
  rejection. Use established cryptographic libraries and bounded inputs.
- [x] **4. [Identity module](3_Identity_module/PLAN.md).** Implement identity creation, protected credentials,
  binary/text formats, contact representation and signing capabilities. Verify
  round trips, normalization, invalid input and expected-identity checks.
- [x] **5. [Transport integration milestone](4_Transport_integration/PLAN.md).** Compose real Identity with
  the implemented Cryptography adapter and connect two local nodes in both directions.
  Extend the passing cryptographic vectors to full server integration. Reject
  tampering and replay before dispatch; complete TR-01 through TR-15.
- [x] **6. [Board module](5_Board_module/PLAN.md).** Publish atomic provided/wanted offerings and definition
  snapshots, using Services schema formats without requiring its runtime.
  Direct-call implementation and Linux persistence are complete; validate consistency,
  unknown metadata and unsupported required semantics with the
  [Board evidence matrix](../src/modules/board/ACCEPTANCE.md). BD-09 local quote/payment
  integration is supplemented by Services; network exchange remains Peer Protocol work.
- [x] **7. [Ledger module](6_Ledger_module/PLAN.md).** Implement exact issuer-specific balances, trust,
  finite grants, bounded reservations, settlement, transfer/claim controls,
  durable state and replay protection. Direct-call implementation, protected Linux
  persistence, inspection and [Ledger evidence](../src/modules/ledger/ACCEPTANCE.md)
  cover concurrent spending and restart; Services verifies local coordination and
  Peer Protocol now exercises independent authenticated network controls/settlement.
- [x] **8. [Services module](7_Services_module/PLAN.md).** Implement typed schemas, handler registration,
  authority, quotes/pricing, provided/wanted roles and durable coordination
  with Board/Ledger through contracts. Local direct/serialized coordination, protected
  recovery and [acceptance evidence](../src/modules/services/ACCEPTANCE.md) are complete;
  the paid-check timeout ambiguity in upstream issue #10 remains explicit. Network
  application binding is now verified by Peer Protocol; standard-family providers
  remain later milestones.
- [x] **9. [Peer Control / Peer Protocol module](8_Peer_Protocol_module/PLAN.md).** Bind metadata, quotes, service
  invocation and ledger control to Transport streams. Implement canonical
  records, detached bodies and exact value codecs; match encoding vectors and
  reject malformed data without silently retrying accepted operations. All38 detailed
  steps are complete; the [acceptance matrix](../src/modules/peer_protocol/ACCEPTANCE.md)
  covers real custom-node/process work, checks, wanted roles, independent issuer
  settlement and persistent issuer replay. Standard families, global paid-check
  timeout ambiguity and the persistent minimum node retain their documented scope.
  See the [Storage handoff](../src/modules/peer_protocol/HANDOFF.md).
- [x] **10. [Storage module](9_Storage_module/PLAN.md).** Implement requester/provider store, ranged
  retrieval, renewal guards, removal, expiration and paid byte checks, with
  authorization, durable leases and hash verification. Keep local persistence
  independent of the paid Storage service. All 38 detailed steps are complete for the finite native Linux loopback
  profile; upstream issues [#10](https://github.com/beothorn/CR2SE/issues/10),
  [#11](https://github.com/beothorn/CR2SE/issues/11) and
  [#12](https://github.com/beothorn/CR2SE/issues/12) are resolved. The ordinary `serve` profile does not install
  paid Storage. See the [Storage handoff](../src/modules/storage/HANDOFF.md).
- [x] **11. [Minimum useful node milestone](10_Minimum_node/PLAN.md).** Compose the eight required modules
  with authorized local control and configured contacts. Demonstrate a paid
  nonempty store, restart and verified paid retrieval between two identities,
  then renewal/check/removal, finite credits, failures and concurrent spends.
  Run with every optional module absent; advertise only working capabilities.
  All 25 detailed steps are complete for the finite Linux minimum profile: two separately operated
  `serve --node-root` processes demonstrate AT-E01 and its failure cases. See the
  [node handoff](../src/composition/node/HANDOFF.md) and [acceptance evidence](../docs_technical/minimum-node/ACCEPTANCE.md).
- [x] **12. [Peer policy and admission](12_Peer_policy/PLAN.md).** Isolate every decision CR2SE leaves
  to local policy (admission, quotas, trust, bootstrap and earned credits,
  replica targets, check and repair cadence, connections) behind contracts with
  parameters in one validated file. Admit unconfigured peers, call clients over
  the connections they opened, keep server-hosted data at client replicas, and
  add a deterministic simulation harness for tuning. All 23 detailed steps are complete for
  the finite Linux Storage profile. See the [policy handoff](../src/composition/policy/HANDOFF.md) and
  [acceptance evidence](../docs_technical/policy/ACCEPTANCE.md).

## TalkSphere-required modules and client journey

These modules are optional in CR2SE's minimum profile but required by
TalkSphere, whose clients (for example a messenger app) use messages, profile
pages and feeds through TalkSphere servers over CR2SE only.

- [x] **13. [Messaging module](11_Messaging_module/PLAN.md).** Add signed/encrypted placement, recipient
  discovery/recovery, receipts, renewal, release/removal, status, checks and
  retries with durable replay guards. Completed in 38 steps (revised after peer policy): engine, Services adapter and requester client, Peer Protocol requester intents, crash recovery across Services/Ledger/Messaging files, Identity-backed decryption and an authenticated four-node exercise with replicas (one OS process).
- [x] **14. [Hosted pages and feeds in CR2SE](13_Hosted_publications/PLAN.md).** Specification work in
  CR2SE: let any provider host publisher-signed pages and feed posts, public or
  encrypted for chosen readers, reusing Messaging placements, so publishers
  that cannot accept connections (phones) can publish. Done in 16 steps: specification pushed to CR2SE and proposed in
  [beothorn/CR2SE#14](https://github.com/beothorn/CR2SE/issues/14); accepted upstream in [3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584) and the issue closed.
- [x] **15. [Static Pages module](15_Static_pages/PLAN.md).** Implement hosted pages and the existing
  publisher-served pages as accepted in milestone 14, reusing the Messaging
  placement implementation. Completed in 24 steps: the Hosted Publications service
  (signing and vectors, the restricted envelope, exact prices, durable placements, store, list, get, renew,
  remove with release credits, byte checks, Services adapter and client, crash recovery, Peer Protocol intents,
  best-known version and equivocation) and the Static Pages module (canonical paths, media types, the page manifest,
  hosted page assembly and the publisher-served `cr2se.page`), with an authenticated exercise of a publisher that
  only dials out and two hosts. Hosted Publications is now accepted upstream; see the
  [Hosted Publications acceptance](../src/modules/hosted_publications/ACCEPTANCE.md),
  [Static Pages acceptance](../src/modules/pages/ACCEPTANCE.md) and [handoff](../src/modules/hosted_publications/HANDOFF.md).
- [x] **16. [Public Feeds module](16_Public_feeds/PLAN.md).** Implement hosted feeds and the existing
  publisher-served feeds as accepted in milestone 14, with signed posts,
  attachments, cursors and local merging. Completed in 17 steps: canonical messages and attachments with independent
  vectors, signing and provenance, the durable feed and local publication, selectors and cursors, byte-bounded pages,
  the publisher-served `cr2se.open-social-messaging` service with its local check, Peer Protocol exchange and SV-09
  recovery, hosted feed posts (HP-09) with a multi-host reader, merging, and an authenticated exercise of both delivery
  modes. Hosted Publications is now accepted upstream; see the
  [Public Feeds acceptance](../src/modules/public_feeds/ACCEPTANCE.md) and [handoff](../src/modules/public_feeds/HANDOFF.md).
- [x] **17. [Full client journey](14_Client_journey/PLAN.md).** Over CR2SE only, two servers and several
  outbound-only clients: clients earn credits by providing Storage, exchange
  encrypted messages, publish and read profile pages and feeds, and each server
  saves its hosted data at client replicas and retrieves it after loss.
  Completed in 28 steps: per-family node configuration, one registry and Board for every family, a shared node authority and
  published encryption credential, Messaging, Hosted Publications and the direct page and feed in node roots, extracted
  redundancy rules, protection of hosted content as sealed replica parts with restore after local loss, failed-holder
  exclusion and a visible credit float, durable client catalogs, `node-ctl` message, page and feed commands, process tests over
  two servers and three outbound-only clients (earning, restarts, loss and repair, unknown outcomes, refusals, privacy at trace
  level), journey flows in the simulation, an operator walkthrough and an Android handoff; see the
  [acceptance evidence](../docs_technical/client-journey/ACCEPTANCE.md).

## Optional CR2SE modules and full-feature PoC

These modules are optional in CR2SE's minimum profile and not yet required by
TalkSphere. Implement each independently and register only complete capabilities.

- [x] **18. [Discovery module](17_Discovery_module/PLAN.md).** Add signed records, paid atomic indexing, bounded
  iterative lookup, cursors, retention checks and equivocation handling, so clients
  can find servers they were not configured with. Completed in 24 steps against
  [554246b](https://github.com/beothorn/CR2SE/tree/554246ba529f6f25e5a7d18350715f1d4d1ae69b),
  which fixes the four defects found while planning
  ([#17](https://github.com/beothorn/CR2SE/issues/17) to [#20](https://github.com/beothorn/CR2SE/issues/20)): record
  codecs with independent vectors, durable atomic placements, lookups and listings with complete tied groups, local and
  included retention checks (with the new `discovery_record_unavailable` code), Services and Peer Protocol bindings with
  SV-09 recovery, bounded iterative lookup, a `discovery` section in node roots, `node-ctl` Discovery commands and
  process tests; see the [acceptance evidence](../src/modules/discovery/ACCEPTANCE.md) and
  [File Sharing handoff](../src/modules/discovery/HANDOFF.md).
- [x] **19. [Public File Sharing module](18_Public_file_sharing/PLAN.md).** Add canonical manifests, signed
  catalogs, paid ranges, resumable multi-host retrieval, safe paths and
  piece/file verification; reuse Discovery record formats through contracts. Completed in 25 steps against
  [cbe4e31](https://github.com/beothorn/CR2SE/tree/cbe4e31056b98311f0e2b05075057038373a9062), which fixes the three defects
  found while planning ([#21](https://github.com/beothorn/CR2SE/issues/21) to [#23](https://github.com/beothorn/CR2SE/issues/23)):
  canonical manifests with the pinned vector, link-safe building, a verified share store and signed catalog, paid
  manifest, download and catalog operations with local checks and recovery, `share_unavailable` over Peer Protocol,
  resumable multi-host downloads, safe extraction, a `files` section in node roots, `node-ctl` file commands and process
  tests; see the [acceptance evidence](../src/modules/file_sharing/ACCEPTANCE.md) and
  [handoff](../src/modules/file_sharing/HANDOFF.md). Shares with pieces above 16 KiB cannot be downloaded.
- [x] **20. [Large public shares](19_Large_file_sharing/PLAN.md).** Remove the practical share size limit as torrents
  do. Completed in 23 steps against [42213c7](https://github.com/beothorn/CR2SE/tree/42213c7764ef7e29c8512741ad25269a9d754a03),
  which settles [#24](https://github.com/beothorn/CR2SE/issues/24) as File Sharing version 2 (hash-tree manifests and
  range proofs). The milestone added:
  - compaction of finished Services and Ledger operations, and chunked coordinator storage;
  - 4 MiB downloads and manifests, with sparse resumable piece files;
  - in-place hosting and extraction by move;
  - version 1 and version 2 offerings side by side, building version 2 by default;
  - per-request deadlines, progress and a free-space check;
  - prices of one credit per MiB, and trust-based limits on downloads in progress;
  - a multi-gigabyte crash-and-resume test across two hosts.

  See the [acceptance evidence](../src/modules/file_sharing/ACCEPTANCE.md).
- [x] **21. [Computation module](20_Computation_module/PLAN.md).** Add an explicitly authorized, bounded runtime,
  exact metered pricing/reservations, timeout/error results and local checking. Completed in 17 steps against
  [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5), which settles
  [#25](https://github.com/beothorn/CR2SE/issues/25) (conversion is timed) and
  [#26](https://github.com/beothorn/CR2SE/issues/26) (results are bounded). The milestone added:
  - JavaScript evaluated by the pinned pure-Rust Boa engine, one self-limiting worker process per computation;
  - metered prices with the maximum reserved and the measured time settled;
  - exactly-once execution across crashes;
  - admission only for trusted identities, with per-identity and node-wide bounds;
  - `node-ctl compute` and `compute-check`;
  - Services running provider executions outside its coordinator lock.

  See the [acceptance evidence](../src/modules/computation/ACCEPTANCE.md).
- [x] **22. [Node API module](21_Node_API_module/PLAN.md).** Add authenticated local client access, versioned
  JSON-line messages, bounded blobs, session-scoped handles, cancellation and
  explicit spending/issuer authority. Completed in 22 steps against
  [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5). The milestone added:
  - a loopback listener, off unless `node.json` has a `nodeApi` section;
  - per-client tokens (only their hashes are stored) and durable per-client spending budgets;
  - every version 1 operation over the existing Peer Protocol requester plans, with session-owned blobs;
  - `talksphere node-api-token` and an example client;
  - a process test against real nodes.

  The specification review found no defects. Peer Protocol claim redemption now works without an expected claim ID.
  See the [acceptance evidence](../src/modules/node_api/ACCEPTANCE.md).
- [x] **23. [Full-feature PoC and portability](22_Full_feature_PoC/PLAN.md).** Complete the upstream feature
  matrix with three identities, independent encrypted replicas, retained keys
  and recovery catalog, recovery on replacement hardware with a provider
  offline, crash injection and uncertain-delivery tests. Cross-check canonical
  bytes with an independent codec/implementation. Publish reproducible build,
  run and restore instructions, version coverage, results and known limits.
  Planned in 23 steps against [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5),
  starting from an inventory of every matrix row and AT-E case against existing evidence.
  All 23 steps are complete; see the [report](../docs_technical/poc/REPORT.md), [matrix](../docs_technical/poc/MATRIX.md) and
  [runbook](../docs_technical/poc/RUNBOOK.md).

## TalkSphere reliability engine

TalkSphere's own way of making the decisions CR2SE leaves to each identity. It changes no CR2SE wire value.

- [ ] **24. [Trust and availability engine](23_Trust_and_availability/PLAN.md).** Replace fixed trust steps and
  fixed replica counts with a small, measured, statistical engine. It learns from first-hand evidence:
  - each peer's weekday/weekend online pattern and how quickly it returns;
  - departures, losses, payments and speed;
  - which identities are one machine.

  From these it predicts availability and durability at a stated confidence, and it places replicas sealed per holder
  at least cost to meet a requested target, for example "99 % over 30 days". `node-ctl availability-plan` says
  beforehand what a target costs. Every algorithm was first tested in simplified simulations in
  [research/](../research/README.md). That research replaced coding with replicas, made per-holder sealing mandatory
  and showed the current holder choice costs 4–6× more. Planned in 37 steps; step 1 (research) is done.
