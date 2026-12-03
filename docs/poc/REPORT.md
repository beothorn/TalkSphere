# Full-feature PoC report

TalkSphere against the CR2SE [PoC guide](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/PoC.md)
at upstream revision [`e8efdd6`](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5), for
TalkSphere 0.1.0 (see `git log` for the commit). Production performance, security review, larger network behavior and
stronger storage proofs remain separate validation work, as the guide says. Everything here ran on one Linux host over
loopback.

## Implemented service versions and runtime pairs

| Identifier | Version | Role in the node |
|---|---|---|
| `cr2se.peer` (Peer Protocol binding) | 1 | every paid exchange and Ledger control |
| `cr2se.storage` | 1 | default offering of every node; also the wanted offering |
| `cr2se.messaging` | 1 | optional `messaging` section |
| `cr2se.hosted-publication` | 1 | optional `hostedPublications` section |
| `cr2se.page` | 1 | publisher-served pages |
| `cr2se.open-social-messaging` | 1 | feeds |
| `cr2se.discovery` | 1 | optional `discovery` indexer |
| `cr2se.public-file-sharing` | 1 | optional `files` host |
| `cr2se.computation` | 1 | optional `computation` section |
| Node API | 1 | optional `nodeApi` section |

Computation runtime pair: `("javascript", "ECMAScript 2024")`, evaluated by the Boa engine in one worker process per
evaluation, killed at its deadline (see the [Computation README](../../src/modules/computation/README.md)). No other pair
is offered.

## Matrix results

The [matrix](MATRIX.md) maps every demonstration of the guide to the test that asserts it. All rows pass; no row is a gap.

- **Minimum profile (M):** the eight required modules (Identity, Cryptography, Transport, Peer Protocol, Board and Services,
  Ledger, Storage). AT-E01, AT-E04 and AT-E05 and the M rows pass, including across real processes.
- **Full-feature (F):** every module operation beyond the minimum: third-party settlement, claims, Computation, Messaging,
  Hosted Publications, Discovery, Public Files, Public Feeds, Static Pages and the Node API. All F rows pass.

A row counts only when an assertion ran. "Library" evidence runs real modules in one process; "process" evidence runs
separate `serve` processes over real TCP.

## End-to-end outcomes

| Case | Result | Test |
|---|---|---|
| AT-E01 minimum useful node | pass | `node_process` |
| AT-E02 contribution and role reversal | pass | `poc_process::at_e02_*` |
| AT-E03 replacement-device recovery | pass | `poc_process::at_e03_*` |
| AT-E04 local crash versus remote uncertainty | pass for Storage, Messaging, Computation | `crash_process` |
| AT-E05 optional capabilities | pass | `node_process`, `files_process` |
| AT-E06 issuer-mediated settlement | pass: settled, refused, lost answer | `poc_process::at_e06_*` |
| AT-E07 full family workflow | pass | `poc_process::at_e07_*` |
| AT-E08 application interface | pass, two clients and a dropped session | `node_api_process` |

## Failure injection

Debug-only hooks ([TESTING.md](TESTING.md)) crash a node at `before_acceptance`, `during_input`, `before_commit`,
`after_commit` and `during_result` (and an issuer after a transfer). `crash_process` runs 3 families (Storage fixed price,
Messaging with release credits, Computation metered) x 5 points x provider and requester = 30 cells. In every cell no
balance underflowed, the provider charged at most once, a maintenance pass changed nothing, a recorded lease stayed
retrievable and an interrupted request was recorded as unknown and never retried. A fresh request afterwards was charged
exactly once. Cells where the crashing side never passes the point (`during_result` on a requester) check that the request
succeeds.

Abuse cases (`abuse_process`): stale expiry, conflicting and original removal IDs, concurrent spends that exceed the
balance (at most one charged), uint64 maxima, price overflow, invalid Base64, duplicate JSON members, oversize lines and
blobs, and unauthorized IDs refused identically to absent ones. Cancellation sends Transport CANCEL and the provider
observes it.

## Interoperability

- An independent Python codec ([interop/python](../../interop/python/README.md)), written from the specification text
  alone, reproduces the Transport, Cryptography, Peer Protocol, Discovery address, Public Feeds message and Public File
  Sharing manifest vectors, and every golden fixture in [fixtures/poc](../../fixtures/poc/README.md) (11 tests).
- A Python Node API client and the Rust example client produce identical output against one node.
- Golden fixtures hold real bytes: typed values at their extremes, a detached body at every cut point, quotes, a failure,
  Ledger transfer controls and a Node API blob exchange, each with its balance changes.

Python 3.14.4 and `cryptography` 46.0.5 were used. Without them these tests print `SKIPPED`, which is not a pass.

## Findings

The work found and fixed four defects, each in its own commit:

1. A requester that crashed mid-operation came back with no record of the paid operation. The control journal now records
   each operation as pending first and reads an interrupted one back as unknown.
2. Cancelling a Node API request abandoned the exchange instead of sending Transport CANCEL; it now sends it.
3. The runbook check found a test that needed an example binary a partial `cargo test --test` run does not build.

4. Found later by the [demo](../../demo/README.md): a restored node kept its owned credits only at providers where it held a
   lease, so credits earned or bought elsewhere (for example at a Discovery or Messaging server) were lost with the
   device, and so was the operator's trust. The backup now keeps every issuer the Ledger knows and every trust setting.

No CR2SE protocol defect was confirmed, so nothing was filed upstream.

## Known limits

- **Storage retention** is measured in elapsed time, so a wall-clock jump across a restart does not expire a lease; the
  expiry case waits the real 60 seconds.
- **Messaging retry:** a repeated removal or recovery sent as a fresh invocation is never applied or charged twice, but
  the requester reports it `outcome_unknown`. The no-quote retransmission that returns the recorded result exists in the
  library and endpoint tests; the node exposes no command for it.
- **Node API accounting after a dropped session:** when a dropped session's cancel beats the result, the client's own
  record of its credits can stay at the old amount. The provider is the authority and the outcome was never reported.
- **Claim controls** are covered by library and endpoint tests only; no golden fixture captures one, because it needs an
  issued claim certificate.
- **Fixtures from real nodes** carry that run's quotes, signatures and times, so they are parsed rather than reproduced
  byte for byte; values and framing fixtures are reproduced exactly.
- **Python coverage** has no published vectors for Discovery share and trust records, Feeds attachments or larger
  Public File Sharing manifests, so those are not independently reproduced.
- Single host, loopback only; Linux only; the test hooks exist only in debug builds.

## Restore procedure

Reproducible with [story.sh](story.sh) and described in [RUNBOOK.md](RUNBOOK.md) section 4: stop the node, run
`talksphere node-backup --node-root DIR --output BACKUP`, keep BACKUP as secret as the node (it holds private keys), and on a
new machine run `talksphere node-restore --backup BACKUP --node-root NEWDIR`. The restored node has the same identity,
replica key, lease catalog and owned balances, holds no stored objects, and retrieves them from providers, verifying
hashes and decrypting. Checked on a fresh clone: [transcripts](transcripts/README.md).

## Verification

Run from the repository root on the final commit of the milestone:

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --locked --all-targets -- -D warnings` | clean |
| `cargo test --locked` | exit 0; 1715 tests passed, 0 failed (library, every process suite and doctests) |
| `cargo build --locked` | success |
| `cargo run --locked -- --help`, `help backup`, `help node-ctl` | success |
| `cargo llvm-cov` per [coverage.md](../coverage.md) | **56925/61391 production lines = 92.73%** (above the 80% bound) |

The coverage run printed warnings for the profiles of nodes that were deliberately aborted at crash points; as the coverage
document explains, those captures are discarded and the figure comes from the valid ones. Line coverage is not proof of
branch completeness or of protocol conformance. The fresh-clone check of the runbook is in [transcripts](transcripts/README.md).
