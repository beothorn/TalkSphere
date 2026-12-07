# Large public shares plan

Roadmap milestone 20, complete (23 of 23 steps). Implemented against the pinned
[42213c7](https://github.com/beothorn/CR2SE/tree/42213c7764ef7e29c8512741ad25269a9d754a03), which adds File Sharing version 2
([section 23](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/file-sharing/README.md#23-version-2-service-hash-tree-manifests)).

**Goal.** As with torrents, a share has no practical size limit: a 43 GB file shares with 16 KiB pieces, and a download
that stops resumes where it stopped, from the same hosts or different ones. Today a share is capped at about 16 MiB
(see [the File Sharing profile](../../src/modules/file_sharing/profile.md)).

**Where the cap comes from.** Planning against
[cbe4e31](https://github.com/beothorn/CR2SE/tree/cbe4e31056b98311f0e2b05075057038373a9062) found two causes:

- **Protocol.** A version 1 manifest lists 32 bytes per piece and moves in one unresumable invocation
  ([§6](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md#6-canonical-manifest), [§12](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md#12-manifest-operation)). A 43 GB
  file with 16 KiB pieces needs an 84 MB manifest. This is reported as
  [0019](../../CR2SE%20bugs/0019-file-sharing-manifest-bounds-share-size.md)
  ([#24](https://github.com/beothorn/CR2SE/issues/24)), with a proposed hash-tree manifest (version 2).
- **TalkSphere.** The Services coordinator and the Ledger keep every finished operation and refuse new ones after 4096,
  or earlier once retained results fill 16 MiB of state. CR2SE allows this history to be compacted
  ([Ledger](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/ledger/README.md#reservation-and-persistence)). Download values are capped at 64 KiB, so pieces above
  16 KiB can't be downloaded. Downloaders keep one file per piece, and hosts copy every shared byte into their store.

Steps 2 to 12 fix the local causes and need no protocol change. Together they make large version 1 shares work when built
with large pieces: about 512 GiB with 4 MiB pieces and a 4 MiB manifest. Steps 13 to 18 need step 1's settled version 2
format and remove the dependency on piece size. Steps 19 to 23 make long transfers usable and prove them.

## Checklist

- [x] **1.** Settle the version 2 hash-tree manifest upstream and pin the resulting revision.
- [x] **2.** Show with failing tests that a node stops accepting paid operations after a fixed number.
- [x] **3.** Compact finished Services coordinator operations while keeping their replay guards.
- [x] **4.** Compact settled Ledger reservations and releases while keeping their replay guards.
- [x] **5.** Persist coordinator and Ledger changes without rewriting their whole state each time.
- [x] **6.** Add a benchmark that runs a hundred thousand paid downloads between two local nodes.
- [x] **7.** Store downloaded pieces in one sparse file per shared file with a durable piece log.
- [x] **8.** Carry download data and manifests as bounded detached bodies of up to 4 MiB.
- [x] **9.** Keep result hashes and piece references in journals instead of piece data.
- [x] **10.** Raise the download bound to 4 MiB so shares with any valid piece size download.
- [x] **11.** Raise the manifest bound to 4 MiB for version 1 shares.
- [x] **12.** Serve hosted shares from their original files instead of copying them.
- [x] **13.** Compute piece hash trees and range proofs that match the pinned vectors.
- [x] **14.** Encode, decode and build version 2 manifests that match the pinned vectors.
- [x] **15.** Keep each hosted file's hash tree on disk so hosts build proofs quickly.
- [x] **16.** Return range proofs with version 2 downloads and verify them before storing pieces.
- [x] **17.** Offer File Sharing version 2 beside version 1 in offerings, the Board and Discovery.
- [x] **18.** Build version 2 shares with 16 KiB pieces by default while still downloading version 1 shares.
- [x] **19.** Move verified files into the destination instead of copying them when possible.
- [x] **20.** Report download progress and keep long downloads running until finished or stopped.
- [x] **21.** Choose default prices and host capacity that suit multi-gigabyte shares.
- [x] **22.** Download a multi-gigabyte share from two hosts across an interruption in a process test.
- [x] **23.** Update documentation, help and acceptance evidence and remove the size limit from the known limits.

## Details

### 1. Settle the version 2 hash-tree manifest upstream and pin the resulting revision

Done in [42213c7](https://github.com/beothorn/CR2SE/commit/42213c7764ef7e29c8512741ad25269a9d754a03), which closes
[#24](https://github.com/beothorn/CR2SE/issues/24). The settled rules are:

- **Service version.** Version 2 is service version 2, using the version 1 pricing model.
- **Manifest records.** Each file record carries the RFC 9162 root of its piece hashes; an empty file's root is
  SHA-256 of the empty string. The smallest manifest is 102 bytes.
- **Range proofs.** Every download returns the roots of the largest subtrees outside the returned range, left to right:
  at most 64 hashes, never priced.
- **Offerings.** Each offering hosts only its own manifest version and answers the other version with
  `share_unavailable`. A requester holding only a share ID asks version 2 first.
- **Discovery.** Share records are unchanged, because the share ID commits to the version byte.
- **Vectors.** Roots for 0, 1, 2, 3 and 5 leaves, five proofs over file `T`, and two 102-byte manifests with their share
  IDs. Two independent implementations reproduce all of them, and the proof bound was checked exhaustively up to 299
  leaves.
- **Acceptance cases.** FS-15 to FS-18.

Report 0019 is resolved.

### 2. Show with failing tests that a node stops accepting paid operations after a fixed number

The coordinator's admission (`services/runtime/admission.rs`) refuses with `Limit` once `records.len()` reaches
`limits.operations` (4096), and nothing removes a record. Each record also keeps its complete result, so 16 KiB downloads
fill the 16 MiB `state_bytes` after about 1000 operations. The Ledger reservation table (`ledger/reservation.rs`) has the
same cap. Add tests that drive completed operations past each cap, with small limits so they run quickly, and confirm they
fail today. Mark them `#[ignore]` in this commit, with a comment naming steps 3 and 4. A long-running Storage or Messaging
node is affected too, so add one realistic Messaging case.

**Done.** `without_compaction_the_operations_limit_refuses_new_work` (Ledger) and `lifetime_capacity_keeps_results`
(Services) show the cap. They were written together with the fix rather than committed ignored first. Two process
suites (`node_process`, `journey_process`) then exposed the recovery consequence handled in step 3.

### 3. Compact finished Services coordinator operations while keeping their replay guards

Generic invocations have no cross-connection replay guarantee
([Services](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/services/README.md#success-failures-and-interruption)), and an operation key includes the connection and stream instance. A record
can therefore be removed once it is settled (committed or aborted with its Ledger effect applied), its result has been
handed to the caller, and its connection is closed. Recovery for an uncertain outcome must still find it: an unresolved
record is never removed. The check that missing history is no authorization to reuse a key still applies: keep a
compact guard, such as a per-connection-instance high-water mark or a bounded set of retired keys, so that a compacted key
is refused, not accepted again. Unignore the Services tests from step 2. Add tests for a restart after compaction, for a
retired key that is refused, and for an uncertain operation that survives compaction.

**Done** in `services/runtime/compaction.rs`:

- `release` removes a committed or aborted work record and its Ledger binding, and retires the key with the phase it
  ended in. The requester's composition calls it right after reading a committed result; the provider calls it once the
  result is copied into its sender.
- A retired key is refused at admission. `resume` answers it with its final phase, because family journals (Storage
  first) recover their own records by key after a restart.
- Check records (they count included-check allowances) and replayable Messaging and Hosted Publications records are kept.
- A full record set first drops aborted records. Messaging nodes therefore still accumulate replayable records until
  their own removal; this is listed as a remaining limit.

### 4. Compact settled Ledger reservations and releases while keeping their replay guards

Ledger may compact "historical accounting … when it no longer protects obligations, retries, or balances". Transfer replay
IDs and consumed claims are kept for the life of the ledger, as required. Remove a reservation and its release once they
are settled and the coordinator has compacted the matching operation. Keep the same retired-key guard as step 3 so that
`accounting.status` can't report a compacted key as unknown. Unignore the Ledger tests, and test balances across
compaction and restart.

**Done** in `ledger/compaction.rs`: `forget` removes aborted or confirmed committed bindings and keeps third-party
payments and early-release records. Retired keys are bounded, persisted only when present, and refused by `reserve`.

### 5. Persist coordinator and Ledger changes without rewriting their whole state each time

Every save re-encodes and rewrites the whole record map (`services/runtime/mod.rs`), and the Ledger does the same with its
state image. Even when compacted, accounts, trust, transfers and claims stay, so each download pays for rewriting them
twice. Append each change to a checksummed log, then fold it into a snapshot at a size threshold. Keep the existing
strict loader rules: a torn final entry is discarded, and anything else that is malformed is refused. Test crash points
between append, sync and snapshot.

**Done for the coordinator.** Its store keeps the image as content-defined chunks named by hash plus a small index,
so a phase change rewrites only the chunks next to the changed fields. Unchanged chunks are recognised by comparing bytes,
not re-hashing them. The coordinator also keeps its encoded image in memory instead of encoding it at every check and save.

The design changed from the plan: chunks replace an append log, because they leave the image format and its strict loader
unchanged. The Ledger keeps its whole-image store. Its image stays small once File Sharing's settlement effect is the
result's hash (step 9) rather than the result itself.

### 6. Add a benchmark that runs a hundred thousand paid downloads between two local nodes

This shows that steps 2 to 5 removed the operation cap and gives a throughput baseline in MiB/s for steps 7 to 10. Run it
as an ignored test or a separate bench target documented in the module README, never in the default test run. Record
results, without machine-specific paths, in the acceptance evidence.

**Done:** `tests/files_bench.rs`, run with
`cargo test --locked --release --test files_bench -- --ignored --nocapture`. Measured on an Intel i5-5257U with the nodes
in tmpfs, for a 32 MiB share:

- **Before these steps:** 0.06 MiB/s. Each 16 KiB download paid about 20 durable image rewrites on each node, and the
  command ended at its 60-second control deadline.
- **After steps 2–10:** 3.8 MiB/s. Each 4 MiB download now costs about 1 s of CPU, mostly copying and hashing the result.

The benchmark asserts completeness and exact bytes, never a speed.

### 7. Store downloaded pieces in one sparse file per shared file with a durable piece log

The download store (`file_sharing/download/pieces.rs`) writes one file per piece, which is 2.6 million files for 43 GB, and
lists all missing pieces at once. Instead:

- write each verified piece at its offset in a per-file partial file, sync it, then append its index to a piece log;
- fold the log into a bitmap now and then;
- on restart, rebuild the set from the bitmap and log, treat a piece logged without its data as missing, and keep
  re-verifying pieces when reading them;
- iterate missing ranges lazily instead of collecting every pair.

Read pieces from the old layout once and migrate them into the new one. Test interruption between write, sync and log,
damage to a stored piece, and resuming with a different set of hosts.

**Done.** The downloader walks the missing runs once per run instead of re-scanning every piece for each request.

### 8. Carry download data and manifests as bounded detached bodies of up to 4 MiB

Every Services value is bounded by a 64 KiB budget today (`composition/node/owners.rs`). Peer Protocol already moves
detached bodies, but its endpoint state is bounded at 1 MiB. Let File Sharing carry `data` and `manifest` as detached
bodies of up to 4 MiB plus framing, with a node-wide bound on bodies in flight so memory stays finite. Keep the 64 KiB
budget for every other value and family. Test the exact bound, one byte over it, the in-flight cap, and a body interrupted
partway, which is an uncharged failure.

**Done.** File Sharing has its own 4 MiB plus 64 KiB value budget. The coordinator's limits allow eight such values
in flight. Peer Protocol engine grants are sized by the Services limits. One stream may buffer one value: Transport has
no flow control, so `--buffered-bytes` now defaults to 4521984 and the bridge's per-stream input is raised to match. The
endpoint fills its output in one turn rather than one 64 KiB record per turn.

### 9. Keep result hashes and piece references in journals instead of piece data

The File Sharing host journal and the coordinator retain each staged result, so 4 MiB downloads would hold up to 1 GiB.
For a download, retain the share, range and result hash, and regenerate the exact bytes from the immutable share when a
lost reply is answered. If the share has since been withdrawn or damaged, that is a service failure and is not charged. Test
answering a lost reply after a restart and after withdrawal.

**Done, with a design change from the plan:**

- **Prepared entries.** They still store their whole result, as raw bytes rather than hexadecimal, because a staged read
  must survive the withdrawal of its share.
- **Committed entries.** They record the request and the result's hash. After a restart the result is regenerated and
  kept only if it matches; when the share is gone, the entry keeps only its committed outcome.
- **Settlement effect.** The provider's effect is now the result's SHA-256, so neither the Ledger nor the coordinator
  copies the piece data as an effect.
- **Journal size.** It keeps 16 finished entries instead of 256.

### 10. Raise the download bound to 4 MiB so shares with any valid piece size download

Set `MAXIMUM_DOWNLOAD_BYTES` to 4194304, the largest piece the specification allows. The downloader requests as many
consecutive pieces as fit, subject to spending bounds. This removes the known limit that shares built elsewhere with pieces
above 16 KiB can't be downloaded. Test 16 KiB, 1 MiB and 4 MiB piece shares, and a final short piece.

**Done.** A 4 MiB download of 256 16 KiB pieces is one paid invocation.

### 11. Raise the manifest bound to 4 MiB for version 1 shares

At 4 MiB pieces this allows version 1 shares of about 512 GiB, which suits peers that don't support version 2 yet. Test the
bound and the error for a larger manifest. Version 2 manifests are bounded by file count and path length, not share size.

**Done.** The manifest bound is 4 MiB.

### 12. Serve hosted shares from their original files instead of copying them

`files-share` copies every byte into the host store (`host/store.rs`), which doubles disk use. Add a reference mode that
records each file's path and identity (device, inode, size, modification time) and reads pieces from it. Pieces are
already re-verified on read. Keep the copy mode for removable or changing sources. A source that changed or disappeared
makes the host withdraw the share and fail the current download without charging it. Test modification, replacement by a
symlink, and deletion while a download runs.

**Done.** In-place shares are the default; `--copy` keeps a copy. Stamps come from the build, so nothing is read twice.
In-place shares do not count toward the byte capacity, which bounds only the store's own copies.

### 13. Compute piece hash trees and range proofs that match the pinned vectors

Add a `tree` module under `file_sharing/manifest/` with roots, proofs for a consecutive range, and proof verification,
using checked arithmetic up to `2^32-1` leaves. Test every pinned vector, all ranges of small trees exhaustively, and every
mutation of a proof (a flipped bit, a missing hash, an extra hash, reordered hashes).

**Done** in `manifest/tree.rs`. The tree's subtree and proof logic works over any level store (`Levels`), so hosts
serve proofs from files.

### 14. Encode, decode and build version 2 manifests that match the pinned vectors

Extend the codec so it accepts version 1 and version 2 manifests, enforcing each version's canonical rules, and build
version 2 manifests by streaming file bytes. Memory is bounded by tree height, not piece count. Test the pinned
manifest vector and a manifest of a large sparse file built without reading it all into memory.

**Done.** `build_version` returns the piece hashes for the host's trees. The builder keeps them in memory: 32 bytes
per piece, about 84 MB for 43 GB at 16 KiB pieces. Every build also returns per-file stamps for step 12.

### 15. Keep each hosted file's hash tree on disk so hosts build proofs quickly

Store each file's tree layers beside the share, about 64 bytes per piece (168 MB for 43 GB at 16 KiB pieces). Verify them
against the root when loading, and rebuild them if they are missing. Test damaged tree files and proof time, which grows
with the logarithm of the piece count.

**Done.** The host keeps each file's tree in `tree-N` (about 64 bytes per piece) and checks it against the root when
it is written. Reads verify pieces against the tree's leaves, and a damaged tree fails reads.

### 16. Return range proofs with version 2 downloads and verify them before storing pieces

Hosts add `proof` to version 2 download outputs. Requesters hash the returned pieces, verify the proof against the file's
root before storing anything, and drop the host for a bad proof as they already do for bad bytes. Price counts data only.
Run the pinned acceptance cases, including a range fetched from two hosts.

**Done.** Responses carry `proof`. The requester contract checks it before Services accepts a result. The downloader
stores a range only when its proof verifies and records each proven piece hash.

### 17. Offer File Sharing version 2 beside version 1 in offerings, the Board and Discovery

Advertise and register both versions as step 1 settles them. Publish version 2 share records the way the pinned Discovery
revision requires. A requester picks the version matching the manifest it holds. Test mixed hosts where one offers only
version 1.

**Done.** A `files` section publishes `public-files` (version 1) and `public-files-v2` (version 2), each with its
pinned definition, client and provider; one engine and participant serve both. A share of the other version is
`share_unavailable`, catalogs list their own version, and recovery resumes both. Discovery records are unchanged.

### 18. Build version 2 shares with 16 KiB pieces by default while still downloading version 1 shares

`files-share` builds version 2 by default, and `--manifest-version 1` and `--piece-size` remain for compatibility.
Existing hosted version 1 shares keep serving. Test both versions end to end, plus a node restart between them.

**Done.** `files-share` builds version 2 unless `--manifest-version 1` is given. Manifest requests ask version 2
first and version 1 after an uncharged `share_unavailable`; this probe is not recorded as a host failure. Downloads go to
the offering of their manifest's version. `files-catalog` takes `--version`.

### 19. Move verified files into the destination instead of copying them when possible

Extraction (`download/extract.rs`) copies every file. When the partial file and the destination are on one filesystem,
rename it into place under the existing rules: no replacing, no following links, no crossing mounts. Otherwise copy it and
verify it again. Test both paths and a destination that already holds the name.

**Done.** A file is verified completely and then moved into place on the same file system, otherwise copied; a share
with moved files leaves the download store.

### 20. Report download progress and keep long downloads running until finished or stopped

A 43 GB download runs for hours, so add `node-ctl files-status SHARE` for pieces held, bytes, spending and hosts in use.
Make sure no control or request timeout ends `files-download` early, and that interrupting it leaves verified pieces for
the next run. Update help and CLI tests together.

**Done, with a smaller design than the plan.** `files-download` stays a command that returns when the download ends,
but nothing ends it early:

- Each paid request has the full control request time, instead of a deadline counted from the command's start.
- `node-ctl` waits up to 30 days for `files-download`.
- `node-ctl files` reports stored and total pieces and bytes, and whether a download is running.
- A second `files-download` of the same share is refused while one runs. Otherwise closing a terminal and running the
  command again would pay twice for the same pieces.
- An interrupted download, including a crashed node, resumes with only the missing pieces.

Downloads that continue in the background after the node restarts are left open in the handoff.

### 21. Choose default prices and host capacity that suit multi-gigabyte shares

At the current default of 1/256 credit per byte, 43 GB costs about 168 million credits, and the default capacity is
256 MiB. Choose defaults that make gigabyte shares reasonable, such as a per-MiB rate, and have reference-mode shares
count against capacity. Document how operators change these settings. Test configuration validation at the new bounds.

**Done:**

- **Price.** One credit per MiB moved, at least one per request. A 43 GB share costs about 41000 credits, within a
  node's default issuance.
- **Disk space.** The downloader's store no longer has a byte cap. Instead a download is refused when it begins if it
  does not fit the free disk space.
- **Copies.** The host's byte capacity bounds only copied shares.
- **Files per share.** Up to 16384 instead of 256, since a version 2 manifest is about 100 bytes per file.
- **Trust** (added at the user's request). Having credits is not enough to occupy a host: an identity the host does not
  trust may have one download in progress there, and a trusted one the policy's `pending` quota (8 by default). A request
  beyond that is refused before acceptance with `resource_limit` and costs nothing.

### 22. Download a multi-gigabyte share from two hosts across an interruption in a process test

Use sparse files so no real data has to be generated. Build a share of several GiB on two hosts, start downloading from
both, kill the downloader partway, resume with only the other host, and extract and compare hashes. Run it ignored by
default and documented in `docs_technical/files/`. Record one manual run with a share over 40 GB in the acceptance evidence,
including the time taken and the throughput.

**Done:** `tests/files_large.rs`, ignored by default, run with `TMPDIR` on a disk:

- Two hosts serve one sparse file in place as a version 2 share.
- The downloader fetches from both, is killed after a quarter of the pieces and restarts.
- It fetches only the missing pieces from the second host and extracts a file equal to the source byte for byte.

Recorded 4 GiB run: 256 MiB from two hosts at 1.70 MiB/s, a crash, then 3.75 GiB from one host at 1.54 MiB/s, extracted
byte for byte. The run exposed and fixed two defects: one unknown outcome dropped a host for the rest of the run, and a
host offering cached beyond the 300-second Board cache lifetime failed every later request locally. A run over 40 GB was
not possible on the test machine: the downloader keeps a real copy, and only 16 GB were free.

### 23. Update documentation, help and acceptance evidence and remove the size limit from the known limits

Update the module README, `profile.md`, companion files, the handoff, `talksphere help files`, the root README and the
roadmap. Remaining limits, such as the file count per share and other implementations' support for version 2, stay listed.
Run every command required by AGENTS.md and measure production coverage.

**Done.** Module README, profile, companion documents, handoff, acceptance evidence (FS-15 to FS-18, the benchmark and the
recorded 4 GiB run), `talksphere help files` and `help node-ctl`, the root README, the regenerated walkthrough and the
roadmap are updated. Remaining limits stay listed: throughput, file count per share, version 2 support in other
implementations, and downloads that stop with the node. Checks: fmt, clippy -D warnings, 1607 tests passing with 2 ignored
benchmarks, build, `--help`; production coverage 93.39% (52577/56297) and 94.07% for File Sharing with the compaction and
chunked storage code (measured before the last two small downloader fixes, which have their own tests).
