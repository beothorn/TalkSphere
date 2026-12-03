# Full-feature PoC matrix

Every demonstration in the CR2SE [PoC guide's full feature matrix](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/PoC.md#full-feature-matrix)
and every [end-to-end acceptance case](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/AcceptanceTests.md#end-to-end-acceptance),
at [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5), mapped to the TalkSphere evidence that asserts it. Case IDs
(for example `ID-07`) refer to the module's ACCEPTANCE file, which names each test and its command. A row counts only
when a test asserts it; "library" means the assertion runs on real modules in one process, "process" means separate
`serve` processes over real TCP.

Profiles: **M** is the minimum useful node (eight required modules), **F** the full-feature PoC. Status: **pass** (a
test asserts it), **gap** (step of the [plan](../../plans/22_Full_feature_PoC/PLAN.md) that closes it).

## Feature matrix

| Module | Demonstration | Profile | Evidence | Scope | Status |
|---|---|---|---|---|---|
| Identity | Creation | M | ID-04, ID-05; `identity_cli`, `identity_persistence` | library, process | pass |
| Identity | Binary/text round trip and case normalization | M | ID-01, ID-02, ID-03 | library | pass |
| Identity | Contact QR | M | ID-07, ID-08 | library | pass |
| Identity | Expected-ID mismatch | M | ID-06; TR-04; transport-integration expected-identity refusal | library, process | pass |
| Identity | Same-identity connection | M | transport-integration same-identity evidence; LG-03 | process, library | pass |
| Cryptography | Key binding | M | CR-02, CR-03 | library | pass |
| Cryptography | Generic self/recipient encryption | M | CR-04, CR-05, CR-10, CR-11 | library | pass |
| Cryptography | Tampered header/tag rejection; no plaintext before authentication | M | CR-06, CR-07, CR-08, CR-09 | library | pass |
| Transport | Fragmented/coalesced reads; parity and exact stream sequence | M | TR-02, TR-07, TR-09 | library, process | pass |
| Transport | Half-close, cancel, GOAWAY, resource limits, replay/tag failure | M | TR-05, TR-06, TR-09, TR-10, TR-12, TR-15; transport-integration | library, process | pass |
| Peer Protocol | Metadata requests; quote hash; fixed and metered bounds | M/F | PP-05, PP-06, PP-07; CO-02 | library, endpoint | pass |
| Peer Protocol | Detached bytes/text; malformed offsets | M | PP-01 to PP-04 | library, endpoint | pass |
| Peer Protocol | Wanted-role reversal | M | PP-10; `a_client_earns_credits_by_fulfilling_wanted_storage` | endpoint, process | pass |
| Peer Protocol | Failure versus unknown outcome | M | PP-09, PP-09A; minimum-node AT-E04 | endpoint, process | pass |
| Board and Services | Provided/wanted offerings; separately retrieved definitions; field descriptions | M | BD-01 to BD-05, BD-07; SV-01, SV-07 | library | pass |
| Board and Services | Unknown optional metadata; unsupported required semantics; stale terms | M | BD-06, BD-09; SV-02, SV-03, SV-11 | library | pass |
| Ledger | Spend provider credits; issue requester credits; independent issuer balances | M | LG-01, LG-02, LG-03 | library, process | pass |
| Ledger | Transfer quote, fee, signature and replay | F | LG-07 to LG-10; PP-12, PP-13; `poc_process::at_e06_*` | library, endpoint, process | pass |
| Ledger | Encrypted claim redemption | F | LG-11, LG-12; PP-12 | library, endpoint | pass |
| Ledger | Finite bootstrap; concurrent reservations | M | LG-04, LG-06; policy bootstrap tests | library, process | pass |
| Node API | Token/version rejection; JSON-line limits; out-of-order responses | F | API-01 to API-03 | library, process | pass |
| Node API | Session-owned blobs; no cross-session handles | F | API-04 to API-06 | library, process | pass |
| Node API | Cancellation | F | API-14 | library, process | pass; the provider observes Transport CANCEL |
| Node API | Spending/issuer bounds | F | API-09; API-13; `node_api_process::an_application_pays_with_third_party_credits` | library, process | pass |
| Storage | Store; partial/full retrieve; renewal guard; removal; paid byte check | M | ST-02, ST-05, ST-07, ST-08, ST-10; minimum-node AT-E01 | library, process | pass |
| Storage | Expiry | M | ST-06, ST-09; `abuse_process::stale_and_expired_*` | library, process | pass; a wall-clock jump across a restart does not expire a lease (retention is elapsed time), so the process case waits the real 60 s |
| Storage | Hash mismatch; authorization | M | ST-03, ST-04, ST-05 | library, process | pass |
| Storage | Independent replicas | F | ST-13; `poc_process::at_e03_*` | library, process | pass |
| Computation | Result; language error; time limit; exact ceiling price; maximum reservation | F | CO-02 to CO-07A; `computation_process` | library, process | pass |
| Computation | Unsupported runtime; local independent check | F | CO-01, CO-10; `computation_process` | library, process | pass |
| Messaging | Plain/encrypted placement; recipient-only discovery/recovery; sender signature | F | MS-01 to MS-07, MS-14, MS-15; client journey | library, process | pass |
| Messaging | Both recovery signatures; same-ID retry; pending/recovered renewal | F | MS-06, MS-07, MS-08, MS-10, MS-16 | library | pass |
| Messaging | Release-credit quote and idempotent removal; status; byte check; replicas | F | MS-09, MS-11, MS-12, MS-13, MS-17; client journey | library, process | pass |
| Hosted Publications | Public and restricted publications; vector signatures and envelopes | F | HP-01 to HP-04, HP-07 | library, process | pass |
| Hosted Publications | List order/cursor and hidden-item parity; get bounds | F | HP-04, HP-05, HP-06 | library | pass |
| Hosted Publications | Page manifest and resources; feed posts; sequence selection and equivocation | F | HP-08, HP-09, HP-10; client journey | library, process | pass |
| Hosted Publications | Renewal; release-credit removal; byte check; replicas | F | HP-11 to HP-15; client-journey replica tests | library, process | pass |
| Discovery | All three signed record kinds; paid atomic index | F | DI-01 to DI-06; `discovery_process` | library, process | pass |
| Discovery | resolveIdentity; locateShare; findTrust; listIdentities; three-field listTrust cursor | F | DI-07 to DI-12 | library, process | pass |
| Discovery | Included retention check; tied equivocation; bounded iterative lookup | F | DI-07, DI-13, DI-15 | library, process | pass |
| Public Files | Canonical multi-file manifest; signed catalog | F | FS-01 to FS-03, FS-10, FS-11 | library, process | pass |
| Public Files | Paid manifest and piece ranges; multi-host resumption | F | FS-05 to FS-09, FS-17; `files_process`, `files_large` | library, process | pass |
| Public Files | Piece/file hash validation; safe paths | F | FS-08, FS-13, FS-16 | library, process | pass |
| Public Feeds | Signed publication; attachments; latest/since/interval reads; exclusive cursor | F | PF-01 to PF-07 | library, process | pass |
| Public Feeds | Response-byte bounds; empty paid page; merged local feed | F | PF-08, PF-09, PF-12; client journey | library, process | pass |
| Static Pages | Local root publication; path/media validation; fixed-price bounded retrieval | F | PG-01 to PG-06 | library, process | pass |
| Static Pages | Immutable response snapshot; local hash check; separately paid assets | F | PG-07, PG-09, PG-11 | library, process | pass |
## End-to-end acceptance

| Case | Profile | Evidence | Status |
|---|---|---|---|
| AT-E01 minimum useful node | M | `node_process` (store "abc", restart, retrieve, renew, check, remove) | pass |
| AT-E02 contribution and wanted-role reversal | M | `poc_process::at_e02_bob_earns_alice_credits_and_spends_them_back` | pass |
| AT-E03 replacement-device recovery | F | `poc_process::at_e03_bob_recovers_on_a_fresh_node_with_alice_offline`; library ST-13, ID-10 | pass |
| AT-E04 local crash versus remote uncertainty | M | minimum-node AT-E04; SV-09 in every family | pass across processes for Storage, Messaging and Computation (`crash_process`) |
| AT-E05 optional capabilities and shared formats | M/F | minimum-node AT-E05; `files_process` without a Discovery runtime | pass |
| AT-E06 issuer-mediated settlement | F | `poc_process::at_e06_*` (settled, refused, lost answer); library settlement tests (forged receipt, reused ID) | pass |
| AT-E07 full family workflow | F | `poc_process::at_e07_every_family_in_one_workflow`; per-family process tests | pass |
| AT-E08 standard application interface | F | `node_api_process` (both tests) | pass |

## Crash and abuse cases (guide)

| Case | Evidence | Status |
|---|---|---|
| Crash at five points; no underflow, no double apply, leases survive, no silent retry | SV-09 matrices per family (library); minimum-node lost result and provider crash (process); `crash_process` (3 families x 5 points x 2 sides) | pass |
| Messaging recovery/removal with original and conflicting IDs | MS-08, MS-12 (library, endpoint); `abuse_process::messaging_ids_*` | pass; a repeated original removal ID is never applied or charged twice, but the node has no command for the no-quote retry that returns the recorded result, so it reports `outcome_unknown` |
| Renewal with stale expiration | ST-07, MS-10 (library); `abuse_process::stale_and_expired_*`, `abuse_process::messaging_ids_*` | pass |
| Two spends that together exceed the balance | LG-04 (library); `abuse_process::two_spends_*` | pass |
| uint64 maxima, price overflow, invalid Base64, duplicate JSON, malformed schemas, large lengths | PP-02, PP-03, PP-04, PP-07, SV-02, SV-03, API-03, API-08 (library); `abuse_process::the_node_api_refuses_*` through the Node API | pass |
| Unauthorized lease/message IDs without existence disclosure | ST-04, MS-04 (library, process for Storage); `abuse_process::messaging_ids_*` | pass |

## Interoperability

| Item | Status |
|---|---|
| Transport, Cryptography, Discovery, File Sharing, Feeds and Peer Protocol vectors reproduced by TalkSphere | pass (module acceptance) |
| Independent Node API client | `interop/python/node_api_client.py`, compared with `examples/node_api_client.rs` by `interop_python_api`; pass |
| Same vectors reproduced by a second, independently written codec | `interop/python`, run by `interop_python` (Transport, Cryptography, Peer Protocol, Discovery address, Feeds message, Files manifest); pass |
| Golden fixtures of new Peer Protocol records and Node API exchanges | `fixtures/poc/` written and checked (step 19); the Python codec reproduces them (step 20) |

## Specification review

Reading the guide and AcceptanceTests.md against the module specifications found no contradiction to report. The
required behaviors above are all specified; the gaps are TalkSphere composition, not protocol.
