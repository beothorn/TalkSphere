# Full-feature PoC plan

Roadmap milestone 23. In progress.

**Goal.** Show the whole CR2SE draft working between independent TalkSphere nodes, as the upstream
[PoC guide](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/PoC.md) describes, with every result traceable to a test that ran:

- **The end-to-end story with three identities**, ending in recovery on replacement hardware while a provider is offline.
- **The full feature matrix.**
- **The end-to-end acceptance cases** [AT-E01 to AT-E08](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/AcceptanceTests.md#end-to-end-acceptance).
- **Injected crashes and abuse** across processes.
- **Interoperability:** the published vectors reproduced by a second, independently written codec.
- **Reproducible build, run and restore instructions** and a PoC report.

Pinned at [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5).

**What already exists.** Every module and optional family is implemented and has its own acceptance evidence. The
minimum node has process evidence for AT-E01, AT-E04 and AT-E05. AT-E02, AT-E03 and AT-E06 have library evidence
only: wanted Storage, encrypted replicas and third-party settlement exist in the modules, but no node command uses them
end to end. AT-E07 is covered piecewise by the per-family process tests, and AT-E08 by `tests/node_api_process.rs`.

**What is missing:**

- **Recovery:** node-level key and catalog backup and restore.
- **Encrypted objects:** storing an object encrypted to the node's own key at independent providers.
- **Third-party credits:** paying with them at node level and through the Node API.
- **Process control:** a controllable clock and injected crash points for node processes.
- **Node API:** retained expectations so its checks can conclude, and a real Transport CANCEL.
- **Interoperability:** an independent second codec.
- **Reporting:** one combined report.

**Scope.** This milestone proves the draft end to end; it does not add new features. These earlier follow-ups stay
out unless the matrix needs them:

- File Sharing: background downloads, parallel multi-host fetching and automatic record republication;
- Computation: more runtimes and stronger isolation;
- the `retryAfterSeconds` implementation of [#13](https://github.com/beothorn/CR2SE/issues/13).

Step 1 records any that turn out to be needed. Production performance, a security review and larger networks remain
separate work, as the guide says.

**Profiles.** Minimum-profile and full-feature results are reported separately, as AGENTS.md and the guide require.

## Checklist

- [x] **1.** Inventory every feature-matrix row and AT-E case against existing evidence and list the gaps.
- [x] **2.** Add a test-only clock offset and named crash points to node processes, off in release builds.
- [x] **3.** Build a three-identity process harness for Alice, Bob and Carol.
- [x] **4.** Exercise AT-E02 between processes: earn credits through wanted Storage, gain trust and spend them back.
- [x] **5.** Store an object encrypted to the node's own key at two independent providers with node-ctl.
- [x] **6.** Back up a node's identity and recovery catalog to an owner-only directory with a CLI command.
- [x] **7.** Restore a node from that backup on a fresh root with no copy of the data.
- [x] **8.** Exercise AT-E03: recover the object from Carol with Alice offline, then restore redundancy elsewhere.
- [x] **9.** Pay for a service with third-party credits through a signed single-invocation transfer.
- [x] **10.** Exercise AT-E06 between processes, including refusal, loss, forgery and payment-ID reuse.
- [x] **11.** Support third-party payment in the Node API ports.
- [x] **12.** Keep invocation expectations so Node API checks can buy evidence and conclude.
- [x] **13.** Send Transport CANCEL when a client cancels an open exchange.
- [x] **14.** Run the crash matrix at the five injection points across processes.
- [x] **15.** Run the abuse cases across processes.
- [x] **16.** Exercise AT-E07 as one full-family workflow over processes.
- [x] **17.** Extend AT-E08 to two Node API clients with separate permissions and a session dropped after commit.
- [x] **18.** Close the remaining feature-matrix gaps from the inventory, one module per commit.
- [x] **19.** Capture golden byte fixtures of Peer Protocol records, values, quotes, failures, controls and Node API exchanges.
- [x] **20.** Write an independent Python codec that reproduces every published vector and golden fixture.
- [x] **21.** Drive a node through the Node API from an independent Python client.
- [x] **22.** Write a reproducible build, run and restore runbook and check it on a fresh checkout.
- [x] **23.** Write the PoC report and measure coverage with every required check.

## Details

### 1. Inventory every feature-matrix row and AT-E case against existing evidence and list the gaps

**Done**: [docs_technical/poc/MATRIX.md](../../docs_technical/poc/MATRIX.md). Every gap it found is already a step of this plan; no CR2SE contradiction was found.

Create `docs_technical/poc/MATRIX.md`. It has one row per demonstration in the guide's full feature matrix and one per AT-E
case. Each row names:

- the test that runs it, with its command;
- its profile: minimum or full-feature;
- its scope: process, endpoint or library;
- any gap.

A row counts as evidence only when a test asserts it, as "Completion evidence" requires. Review the guide and
AcceptanceTests.md for contradictions while doing so, and report confirmed defects upstream as AGENTS.md says. The
gaps feed step 18; anything this plan does not foresee is added there before implementation starts.

### 2. Add a test-only clock offset and named crash points to node processes, off in release builds

**Done** in `src/test_hooks.rs`, documented in [docs_technical/poc/TESTING.md](../../docs_technical/poc/TESTING.md). Every composition wall-clock read goes through `test_hooks::unix_now`. The five crash points sit in the Services coordinator (admit, supply_input, decide(Commit), commit) and in Peer Protocol's result sender, so one variable crashes either the provider or the requester. Release builds are kept normal by `cfg!(debug_assertions)`; that is a compile-time branch, not a runtime test. Nodes that talk to each other must share one offset.

Expiry, renewal and stale-expiration cases need time to pass, and crash cases need the process to die at an exact
point.

- **Clock:** with `cfg(debug_assertions)`, the node reads `TALKSPHERE_TEST_CLOCK_OFFSET_SECONDS` into the clock it
  hands to its owners.
- **Crash points:** `TALKSPHERE_TEST_CRASH_AT=<point>` aborts the process at that point:
  - `before_acceptance`;
  - `during_input`;
  - `before_commit`;
  - `after_commit`;
  - `during_result`.
- **Release builds** ignore both variables. A test checks that. The node logs a warning when either is active.

Neither is an authenticated networking substitute; both only change the local process. Document both in the testing
guide, not in user help.

### 3. Build a three-identity process harness for Alice, Bob and Carol

**Done**: `tests/support/cast.rs` (`Cast`, `Configs`).

Extend `tests/support` with a `Cast` of three nodes:

- **Alice:** reachable, providing Storage and wanted Storage.
- **Bob:** outbound-only.
- **Carol:** a reachable provider with her own ledger.

The harness gives each node its own clock offset and finite grants, with trust set explicitly. It provides helpers to
crash, restart, replace and log-scan any node. Later steps use it.

### 4. Exercise AT-E02 between processes: earn credits through wanted Storage, gain trust and spend them back

**Done**: `at_e02_bob_earns_alice_credits_and_spends_them_back` in `tests/poc_process.rs`. Alice trusts Bob by operator command after seeing the settled contribution; a policy-driven trust raise is already covered by the policy tests.

- Alice publishes wanted Storage paid in Alice credits. Bob holds none, trusts Alice and fulfils it with `node-ctl
  fulfil`.
- Assert the roles: requester Alice, provider Bob, issuer Alice.
- Assert Bob owns exactly the price.
- Alice raises Bob's trust after checking the contribution through the policy observation. Bob then spends the earned
  credits at Alice.
- Assert both nodes' views agree.

### 5. Store an object encrypted to the node's own key at two independent providers with node-ctl

**Done.** `node-ctl store --encrypt` seals with the generic identity envelope (148 bytes of overhead) through a new `SelfEnvelope` on the node authority; the catalog records `cr2se.identity-envelope.v1`, and `retrieve` decrypts a whole object after its hash verifies. This needed the node's Identity decrypt capability raised from 64 bytes (key agreement only) to 65536 bytes per call, so whole envelopes can be opened.

Add `node-ctl store --encrypt`. It seals the file to the node's persistent encryption key with the existing generic
envelope before hashing, and records the encryption format in the lease catalog. `retrieve` decrypts after the hash
and the authentication tag verify. Storing at Alice and at Carol makes two independent replicas. Two leases at one
provider never count as two (AT-E03). Test the seal round trip, tampering and catalog fields.

### 6. Back up a node's identity and recovery catalog to an owner-only directory with a CLI command

**Done**: `talksphere node-backup` in `src/composition/node/backup.rs`. The backup also carries the replica data key and the credits owned at each cataloged provider, so a restored node can pay for retrieval.

Add `talksphere node-backup --node-root DIR --output NEW_DIR`. It copies the protected identity keys and a recovery
catalog into a new owner-only directory. The catalog holds each lease's provider ID, endpoint, lease ID, hash,
encryption format and expiry. The backup holds private keys, so:

- its directory, files and help say so plainly;
- the command refuses an existing output directory;
- nothing is logged.

Passphrase encryption of backups is out of scope. The plan records it as a known limit, because the crate has no
password KDF and adding one is a separate decision. Test permissions, contents and refusal cases.

### 7. Restore a node from that backup on a fresh root with no copy of the data

**Done**: `talksphere node-restore`. A failed restore leaves no `public-id`, so the root cannot be started.

Add `talksphere node-restore --backup DIR --node-root NEW_ROOT [--config FILE]`. It creates a node root with the same
identity and the restored catalog, and no object data. Refuse:

- an existing root;
- a backup whose keys do not match its catalog owner;
- a damaged backup.

Test that the restored node proves the same identity to peers.

### 8. Exercise AT-E03: recover the object from Carol with Alice offline, then restore redundancy elsewhere

**Done**: `at_e03_bob_recovers_on_a_fresh_node_with_alice_offline` in `tests/poc_process.rs`, with Dave as the new provider. The byte check verifies the envelope's first version byte. The rule that two leases at one provider never count twice is shown as distinct providers in the catalog; the library ST-13 test asserts the counting rule itself.

The full end-to-end story:

1. Bob stores the encrypted object at Alice and Carol, backs up, and checks and renews with `expectedExpiresAt`.
2. Bob's root and Alice are destroyed.
3. Bob is restored on a fresh root, retrieves from Carol in ranges, verifies, decrypts and compares.
4. Bob stores at a third identity. The replica count rises only after that store's complete result.

Logs show issuer-specific balances and prices, but no keys or plaintext.

### 9. Pay for a service with third-party credits through a signed single-invocation transfer

**Done** in `src/composition/node/payments.rs`, shared with the Node API. A provider's Storage offering may name `offering.creditIssuer` (this requires `credits.thirdParty`). `node-ctl store --issuer CONTACT` learns the fee from a declined quote and binds a fresh transfer. After the commit it submits and confirms that transfer, and reports `transferFee` and `settlementState`. The provider's maintenance pass confirms owed payments at the issuer; for that, the Ledger gains `unresolved_payments`.

Use Peer Protocol's single-invocation payment binding at node level:

- the node obtains the issuer's fee;
- it signs a fresh transfer order as the owner of the credits;
- it binds the transfer to the invocation;
- it reports the service result separately from settlement.

Add `--issuer ID` to the paid node-ctl commands that can use it, with the fee counted inside `--max-spend`. Test
exact fees and the separation of service output from payment state.

### 10. Exercise AT-E06 between processes, including refusal, loss, forgery and payment-ID reuse

**Done**: `at_e06_*` in `tests/poc_process.rs`. These cover a settled payment (Carol 91-style books, Bob owning the price once), a refused transfer (unsettled, no claim) and a lost issuer answer. The lost answer uses a sixth crash point, `after_transfer`: it is unknown to Alice and confirmed by Bob after Carol restarts. A forged forwarded receipt and a reused payment ID cannot be produced through any node command, since the node always generates fresh IDs and confirms only from the issuer. They stay asserted by the settlement and LG-09 library tests.

Alice buys from Bob with Carol's credits: price 7, fee 2, a transfer of 9. Carol records Alice 91 and Bob 7, and Bob
marks the invocation settled once. In separate scenarios:

- Carol refuses;
- the issuer's response is lost (a crash point);
- a forwarded receipt is forged;
- a payment ID is reused.

None leaves a false settled state, and none re-executes the service.

### 11. Support third-party payment in the Node API ports

**Done**: `an_application_pays_with_third_party_credits` in `tests/node_api_process.rs`.

Replace the adapter's `unsupported` for third-party issuers with the step 9 path. The module already returns
`transfer_fee` and `settlement_state`. Test API-13 against real nodes.

### 12. Keep invocation expectations so Node API checks can buy evidence and conclude

**Done** in `src/composition/node/api/expectations.rs`. Node API Storage stores are now also validated and cataloged like `node-ctl` stores; without that, Storage refuses to check them. A Storage byte check of such a lease buys the evidence and concludes, and other checks stay `inconclusive`. Tested in `tests/node_api_process.rs`.

Keep, per client, the expectations that a Node API invocation's contract defines for its check, such as a stored
object's hash or a sampled byte. Keep them bounded and durable, and never in a session blob. With them, `service.check`
buys evidence and computes `pass` or `fail`; without them it stays `inconclusive`. Test API-11 with a paid Storage
byte check over real nodes.

### 13. Send Transport CANCEL when a client cancels an open exchange

**Done.** `Bridge::cancel_stream` queues a CANCEL (reason Cancelled) for a locally opened stream; the node link's `Cancel` command reaches it, and `Link::open` now returns the stream. A cancel before the exchange opens ends `cancelled`. After it opens, unpaid work ends `cancelled`, a provider failure that arrives first is reported as itself, and paid work is `outcome_unknown` because a closed stream cannot show that nothing was accepted. `tests/node_api_process.rs` checks that the provider logs a peer-originated Cancelled closure.

Add a `Cancel` command to the node link. The node loop cancels the exchange's stream through the bridge, so the Node
API sends Transport CANCEL instead of abandoning the exchange. A cancel that arrives before any accepted effect ends
`cancelled`; otherwise the result stays `outcome_unknown` or is the real result. Test API-14 over real nodes.

### 14. Run the crash matrix at the five injection points across processes

**Done** in `tests/crash_process.rs`: 30 cells (Storage, Messaging and Computation; provider and requester; five points). The requester never passes `during_result`, so those three cells check that the request simply succeeds. The matrix found one defect: a requester that crashed mid-operation came back with no record of it, although the provider had charged. The control journal now records each operation as pending before it starts and stores pending as unknown, so after a restart the operation is listed by `outcomes --unknown` and never retried. Every cell also checks that the charge is at most one price, a maintenance pass changes nothing, a recorded lease is retrievable, and a fresh request is charged exactly once on top.

For a Storage store, a Messaging placement and a Computation, crash the provider, and separately the requester, at each
step 2 point. After restart, check that:

- balances never underflow;
- claims and transfers never apply twice;
- accepted leases survive;
- an uncertain result is reported `outcome_unknown` and never silently retried.

This extends AT-E04 from Storage to one family per price model.

### 15. Run the abuse cases across processes

**Done** in `tests/abuse_process.rs` (four tests). Two findings shape it:

- Storage measures retention in elapsed time, and an unverified reboot interval cannot expire data, so the step 2 clock moved ahead across a restart leaves a lease active. The test asserts that, then waits the real 60 s for expiry.
- The node has no command for the Messaging no-quote retry that returns a recorded removal. A fresh invocation repeating the original removal ID is never applied or charged twice; the requester reports it `outcome_unknown`. The recorded-result path stays covered by MS-08 and MS-12 at library and endpoint level.

Malformed and extreme input is driven through the Node API, the process boundary a local application reaches; peer-level malformed records stay covered by the Peer Protocol library vectors.

Run the guide's abuse list against real nodes:

- Messaging recovery and removal with the original ID and with a conflicting ID;
- renewal with a stale expiration (step 2 clock);
- two spends that each fit but together exceed the balance;
- uint64 maxima and price overflow;
- invalid Base64, duplicate JSON fields and malformed schemas;
- large lengths, refused before allocation;
- unauthorized lease and message IDs refused without revealing existence.

### 16. Exercise AT-E07 as one full-family workflow over processes

**Done**: `poc_process::at_e07_every_family_in_one_workflow`. Each paid Bob operation is checked against the balance change at every issuer; a message read pays one extra credit for the discovery it repeats, which its reply does not report. Content that asks for payment (a file, page, post and message) authorizes no spending, and Bob ends with no unknown outcomes.

One test with Alice, Bob and Carol:

- index signed addresses and a share record, locate a host, and fetch a Files manifest and pieces;
- publish and read a feed and a static root with one asset;
- place, discover and recover a signed message;
- run computations ending in a result, a language error and a time limit.

Assert exact hashes, signatures, per-operation charges and that no description or returned content authorizes
further spending.

### 17. Extend AT-E08 to two Node API clients with separate permissions and a session dropped after commit

**Done**: `node_api_process::a_dropped_session_leaves_the_commit_and_the_other_client_isolated`. The provider charges exactly one store and still shows it after a restart. When the dropped session's cancel beats the result, the client's own record of its credits can stay at the old amount (never below the provider's charge): the provider is the authority and the outcome was never reported, as in AT-E04. A second client with a 1000-credit allowance gets `invalid_handle` for the first's blob and `resource_limit` above its allowance, including at the uint64 maximum, with nothing charged.

Two clients with different allowances run a full Storage exchange. The first drops its session after the remote
commit. Assert:

- the provider obligation and both nodes' accounting survive the blob cleanup;
- the second client cannot reach the first's blobs or use its budget;
- uint64 values survive the adapter.

### 18. Close the remaining feature-matrix gaps from the inventory, one module per commit

**Done**: after steps 2 to 17 the matrix lists no module gap; the only open rows are the second codec and the golden fixtures (steps 19 to 21). Nothing needed a new feature.

Each gap from step 1 gets a test, and, when behavior is missing, the smallest change that makes it pass. One commit per
module, each updating `docs_technical/poc/MATRIX.md`. A gap that needs a new feature is reported to the user before it is built.

### 19. Capture golden byte fixtures of Peer Protocol records, values, quotes, failures, controls and Node API exchanges

**Done** in `fixtures/poc/` (see its README). Real bytes come from a debug-only record tap (`TALKSPHERE_TEST_RECORD_TAP`) on real node processes: a third-party store with its quote, acceptance, result and Ledger transfer controls and a refusal. Typed values and framing come from the library encoders and are reproducible byte for byte. Claim controls are not captured (they need an issued claim certificate); library tests cover them.

Record real bytes from TalkSphere nodes into `fixtures/poc/`. They cover:

- control and body records, including bodies crossing frame boundaries;
- every typed value, including `18446744073709551615`, the int64 minimum, empty bytes, multi-byte UTF-8 and signed
  zero;
- quotes, failures, and transfer and claim controls;
- Node API blob exchanges.

Each fixture carries its logical meaning and any balance change, so a second codec can compare more than formatting.

### 20. Write an independent Python codec that reproduces every published vector and golden fixture

**Done** in `interop/python/` (see its README), run by `tests/interop_python.rs` with Python 3.14.4 and `cryptography` 46.0.5. It was written from the specification text alone and reproduces the Transport, Cryptography, Peer Protocol, Discovery, Public Feeds and Public File Sharing vectors and every fixture. The test prints `SKIPPED` when the prerequisites are missing and fails instead under `REQUIRE_PYTHON_INTEROP=1`. Discovery share and trust records, Feeds attachments and the larger Files manifests have no published vector and are not covered.

Write `interop/python/`, using only the Python standard library plus `cryptography`, from the CR2SE specification
alone and without reading TalkSphere's Rust. It reproduces:

- the Transport and Cryptography vectors;
- the Discovery, File Sharing and Feeds canonical vectors;
- the Peer Protocol encoding vectors;
- the step 19 fixtures, byte for byte.

A Rust integration test runs it when `python3` and the package are present, and otherwise reports it as skipped, never
as passed. Record the Python version used.

### 21. Drive a node through the Node API from an independent Python client

**Done**: `interop/python/node_api_client.py` and `tests/interop_python_api.rs`. Both clients drive one node with the same script (connection, definition, a Computation result, a result returned as a blob and read into a file, an over-limit request, an unknown operation and an invalid request) and every line is identical apart from node-chosen handles and measured milliseconds. A wrong token gives exit status 1 in both. Cancellation is not in the script, because the clients send one request at a time; `node_api_process` covers it.

`interop/python/node_api_client.py` repeats the API walkthrough against a real node: session, blobs, invoke, cancel and
errors, written from the Node API specification. Its results are compared with `examples/node_api_client.rs`.

### 22. Write a reproducible build, run and restore runbook and check it on a fresh checkout

**Done**: [docs_technical/poc/RUNBOOK.md](../../docs_technical/poc/RUNBOOK.md) and the runnable [story.sh](../../docs_technical/poc/story.sh). Followed on a fresh clone: it builds in 2 m 33 s, the story exits 0 and the PoC suites pass. The check found one defect (a test needed an example binary that a partial `cargo test --test` run does not build), fixed in its own commit; both transcripts are kept in [docs_technical/poc/transcripts/](../../docs_technical/poc/transcripts/README.md).

`docs_technical/poc/RUNBOOK.md` covers:

- toolchain and versions;
- building;
- starting Alice, Bob and Carol;
- running the story;
- backing up, destroying and restoring;
- running every test.

It is checked by following it from a clean clone into a new directory, and the transcript is kept with the report.

### 23. Write the PoC report and measure coverage with every required check

**Done**: [docs_technical/poc/REPORT.md](../../docs_technical/poc/REPORT.md); the root README and the roadmap are updated. Final checks: fmt and clippy clean, `cargo test --locked` 1715 passed with 0 failed, build and help succeed, production line coverage 92.73% (56925/61391).

`docs_technical/poc/REPORT.md` records:

- the implemented service versions and runtime pairs;
- the CR2SE revision;
- the matrix results, with minimum and full-feature reported separately;
- the AT-E outcomes;
- the failure-injection results;
- the interoperability results;
- known limits;
- the restore procedure.

Update the root README and the roadmap, run every command AGENTS.md requires and measure production coverage.
