# Public File Sharing plan

Roadmap milestone 19. All 25 steps are implemented; see the [acceptance evidence](../../src/modules/file_sharing/ACCEPTANCE.md).

Use the pinned [Public File Sharing specification](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md),
[input contract](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/inputs/README.md), [output contract](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/outputs/README.md),
[pseudocode](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/pseudocode/README.md) and [FS acceptance cases](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/acceptanceTests/README.md)
at [cbe4e31](https://github.com/beothorn/CR2SE/tree/cbe4e31056b98311f0e2b05075057038373a9062), together with the
[Discovery share records](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/discovery/README.md#6-share-records)
and the TalkSphere [Discovery handoff](../../src/modules/discovery/HANDOFF.md). The 70-byte canonical manifest vector and its
share ID `8faf21bb...fbd1` were recomputed independently and match. Planning against 554246b found three defects, reported as
[0016](../../CR2SE%20bugs/0016-file-sharing-share-unavailable-code.md) ([#21](https://github.com/beothorn/CR2SE/issues/21)),
[0017](../../CR2SE%20bugs/0017-file-sharing-download-pseudocode-order.md) ([#22](https://github.com/beothorn/CR2SE/issues/22)) and
[0018](../../CR2SE%20bugs/0018-file-sharing-catalog-pseudocode.md) ([#23](https://github.com/beothorn/CR2SE/issues/23));
all three are fixed upstream in [d2b54e3](https://github.com/beothorn/CR2SE/commit/d2b54e3f6ae1299cb5b474cbfa82cd3c7a96cd0b) and
[cbe4e31](https://github.com/beothorn/CR2SE/commit/cbe4e31056b98311f0e2b05075057038373a9062), the pinned revision.

## Checklist

- [x] **1.** Settle the three reported File Sharing defects upstream and pin the resulting revision.
- [x] **2.** Choose the finite profile limits that fit the Services value budget.
- [x] **3.** Validate File Sharing offerings and their exact fractional prices.
- [x] **4.** Validate canonical path components and the canonical file order.
- [x] **5.** Compute piece layouts with checked arithmetic.
- [x] **6.** Encode, decode and validate canonical manifests.
- [x] **7.** Build manifests from local files and directory trees without following links.
- [x] **8.** Validate operation inputs and download range arithmetic.
- [x] **9.** Import shares into a durable host store only after complete verification.
- [x] **10.** Answer manifest requests with exact length quotes.
- [x] **11.** Answer consecutive piece downloads from immutable share snapshots.
- [x] **12.** Sign and page the host's catalog of positive share records.
- [x] **13.** Check manifest, download and catalog results locally on the requester.
- [x] **14.** Serve paid File Sharing operations through Services and Ledger.
- [x] **15.** Recover File Sharing operations across coordination failures.
- [x] **16.** Bind File Sharing invocations to Peer Protocol with the unavailability code.
- [x] **17.** Keep verified pieces durably so downloads resume.
- [x] **18.** Download one share from several hosts under per-host spending bounds.
- [x] **19.** Extract verified trees into a destination without escapes or aliases.
- [x] **20.** Add File Sharing to node configuration, the registry and the Board.
- [x] **21.** Publish hosted shares to Discovery indexers and locate hosts for a share.
- [x] **22.** Add `node-ctl` commands to share, catalog, fetch and download files.
- [x] **23.** Exercise File Sharing between authenticated server and client processes.
- [x] **24.** Document the module and expose discoverable help.
- [x] **25.** Publish acceptance evidence and the remaining-milestone handoff.

## Details

Keep protocol code under `src/modules/file_sharing/`, organized by responsibility: `manifest/` for paths, pieces and the
canonical codec, `host/` for the share store, snapshots, import and catalog, `download/` for the requester's piece store,
multi-host retrieval and extraction, and `service/` for the Services adapter, client and recovery. Composition goes in
`src/composition/node/families/files.rs`. Share records come from the Discovery codec; a running indexer is never
required (FS-14). Every implementation step includes unit tests for its happy and failure paths; integration boundaries
also get cross-module tests.

### 1. Settle the three reported File Sharing defects upstream and pin the resulting revision

Done. Reports 0017 and 0018 were pseudocode corrections with no wire change (d2b54e3): a download locates the share and its
stored manifest before any reservation, a manifest request needs the 70-byte bound, and catalog pages hold only current,
available, host-signed records and carry `more`. Report 0016 was settled with the Peer Protocol code `share_unavailable` for a
share the host does not hold; a host may still conceal with `not_available`, which never asserts absence (cbe4e31). The three
issues are closed and the reports marked resolved.

### 2. Choose the finite profile limits that fit the Services value budget

The node's Services values are bounded at 65536 bytes, while the specification allows 4 MiB pieces and 16 MiB downloads. Decide
the profile: piece size 16384 bytes (the specification's minimum), `maximumDownloadBytes` 16384 (one piece per invocation) and
`maximumManifestBytes` within the budget, which bounds a share to roughly 1000 pieces (about 16 MiB). Record the decision and
its reason in the module README; check first whether Peer Protocol detached bodies let a larger download value pass, and
widen the limits only if every layer is shown to carry them. Offerings from other hosts with larger limits remain valid, and
this node requests ranges that fit its own bound, but a piece can never be split: a share built elsewhere with pieces larger
than this node's download bound cannot be downloaded by it at all. That is an accepted known limit for compatibility; it is
reported as such (a refused range, never a partial download), documented in the module README and help, and listed in the
step 25 known limits.

### 3. Validate File Sharing offerings and their exact fractional prices

Recognize `cr2se.public-file-sharing` version 1 with pricing model `cr2se.public-file-sharing.v1`, the `cr2se.identity`
precondition, `minimumPrice` and `catalogPrice` of at least one, two fractional factors with nonzero denominators, every
`info` field in range, and no fixed Board `price`. Compute `max(M, ceil(N × n / d))` exactly and refuse an offering whose
maximal prices overflow uint64. Add the pinned section 16 definition to the standards catalogue. Cover FS-05's 101 bytes at
1/100 (price 2) and FS-12's invalid offerings.

### 4. Validate canonical path components and the canonical file order

Accept components of 1 to 255 bytes of shortest-form UTF-8, rejecting `.`, `..`, U+0000-U+001F, U+007F, slash and reverse
solidus. Order paths component by component in unsigned byte order, and reject duplicates and a file path that prefixes
another. Never reorder received records. Cover the path cases of FS-03.

### 5. Compute piece layouts with checked arithmetic

Accept only power-of-two piece sizes in 16384 to 4194304, compute piece counts as `1 + (S - 1) div P` (zero for an empty file),
refuse counts above 2^32-1, and derive offsets and lengths with checked arithmetic. Cover FS-02's piece sizes and the 40000-byte
example of section 17.

### 6. Encode, decode and validate canonical manifests

Encode `CR2SEPFS || u8(1) || u32be(pieceSize) || u32be(fileCount) || records` exactly, and decode with every length checked
before allocation, bounded by the caller's limit, rejecting truncation, trailing bytes, wrong piece counts and non-canonical
order; require re-encoding to reproduce the bytes. The share ID is SHA-256 of the exact bytes. Match the pinned vector (FS-01).

### 7. Build manifests from local files and directory trees without following links

Walk a file or a directory tree through file descriptors, skip symbolic links without following them, read each regular file
once to compute piece and file hashes, sort the records and build the manifest. Detect a file that changes during construction
(size or modification metadata before and after) and refuse rather than publish hashes the host cannot serve. Cover FS-02 with
the 16385-byte `a.bin` and empty `empty` fixture and the symlink case of FS-03.

### 8. Validate operation inputs and download range arithmetic

Parse `manifest`, `download` and `catalog` with exactly their own fields; check `70 <= maximumManifestBytes <= limit`, the
subtraction-safe range `pieceCount <= filePieceCount - firstPiece`, a positive count, a non-empty file, and
`1 <= D <= maximumDownloadBytes`. Cover every FS-07 rejection.

### 9. Import shares into a durable host store only after complete verification

Copy (or hard-snapshot) a built share into owner-only host storage: the manifest and each file's bytes, written to temporary
files, verified piece by piece and by file hash, and published atomically under the share ID. A share is advertised only
when every byte verifies; withdrawal removes it for future requests. Bound the hosted shares and bytes. Cover FS-04.

### 10. Answer manifest requests with exact length quotes

Locate the share before acceptance (`shareUnavailable` otherwise, report 0017), refuse a manifest larger than either limit,
quote the exact length as the `manifestBytes` pricing input and return exactly the stored bytes. Cover FS-05.

### 11. Answer consecutive piece downloads from immutable share snapshots

Locate the share and its manifest before acceptance, derive `D` and the price from that manifest, and quote it as
`downloadBytes`. Read exactly the requested pieces from an immutable snapshot that stays valid even if the share is withdrawn
after acceptance, and re-verify each piece hash while reading so corrupted storage becomes a service failure, never a charged
wrong result. Cover FS-06 and the snapshot part of FS-14.

### 12. Sign and page the host's catalog of positive share records

Sign one positive Discovery share record per advertised share with the node identity, re-sign before expiry, and serve pages
ordered by share ID after an exclusive cursor with the immediate `more` rule, only records with `available`, a current
lifetime and skew within the offering (report 0018). On withdrawal, sign a newer negative record for indexers. Cover FS-10 and
the withdrawal part of FS-11.

### 13. Check manifest, download and catalog results locally on the requester

Manifest: length within the bound, SHA-256 equals the share ID, then canonical parse. Download: exact metadata and length,
each piece hash. Catalog: every record a valid canonical positive share record signed by the authenticated provider, unique
ordered share IDs after the cursor, time bounds against `catalogAt`, the limit and `more`. Return pass, fail or inconclusive
with no remote check and no `checkPrice`. Cover FS-08, FS-11 and FS-12.

### 14. Serve paid File Sharing operations through Services and Ledger

Register a provider adapter whose assessment states the exact `manifestBytes` or `downloadBytes` factor, and a requester
client that prices from its own knowledge: the manifest length it accepts and the range it derives from its verified
manifest, never the provider's word alone. Results are accepted only when the local check passes. Follow the Discovery and
Hosted Publications adapters.

### 15. Recover File Sharing operations across coordination failures

Reads change nothing, but a staged result must be answered exactly once after a lost reply and a restart. Join SV-09 with a
journaled staged result per operation key, as Discovery queries do, and inject faults at every coordination boundary.

### 16. Bind File Sharing invocations to Peer Protocol with the unavailability code

Carry the three operations as invoke-mode exchanges with the `manifestBytes` and `downloadBytes` pricing inputs Peer Protocol
already names, and send `share_unavailable` for a share the host does not hold; a requester treats only that code as absence. Add a `Remote` that plans each
operation at the requester's exact price. Test over authenticated in-process endpoints, including truncated data.

### 17. Keep verified pieces durably so downloads resume

Record each verified piece by `(share ID, file index, piece index)` in an owner-only requester store, never reuse it under
another share, and mark a file complete only after its whole-file hash passes. After an interruption, request only missing
pieces. Cover FS-08 and FS-09.

### 18. Download one share from several hosts under per-host spending bounds

Spread missing pieces across the hosts given or found, each under its own offering, issuer, price and spending bound; skip a
host after a refusal or a failed check, and never retry an ambiguous accepted invocation automatically. Cover the multi-host
part of FS-09.

### 19. Extract verified trees into a destination without escapes or aliases

Write files beneath one destination opened as a directory descriptor, creating components without following links, refusing
names the platform cannot represent, case or Unicode aliases that collide, reserved names and existing files, and publishing
each file atomically after verification. Never execute content. Cover FS-13 for Linux and record which platform cases are
refused rather than mapped.

### 20. Add File Sharing to node configuration, the registry and the Board

Add a `files` section to `node.json` (`{}` for the profile defaults of step 2) with capacity for hosted shares and bytes.
Install the requester everywhere and the host only with a section, so nothing is advertised that does not work; nodes without
the section stay unchanged.

### 21. Publish hosted shares to Discovery indexers and locate hosts for a share

Index a hosted share's positive record at chosen indexers on the operator's command (the Discovery `index` path), and find
hosts for a share ID with `locateShare` or the iterative lookup, resolving each host's address separately before connecting.
Withdrawal indexes the newer negative record.

### 22. Add `node-ctl` commands to share, catalog, fetch and download files

Add `files-share --path PATH`, `files-withdraw --share HEX`, `files` (local state), `files-catalog --via CONTACT --max-spend N`,
`files-manifest --share HEX --via CONTACT --max-spend N` and `files-download --share HEX --output DIR (--via CONTACTS |
--locate) --max-spend N`, each bounded by the exact price and the total, with unknown outcomes journaled. Add detailed help
for every command and option.

### 23. Exercise File Sharing between authenticated server and client processes

With two hosting servers, an indexer and an outbound-only client: share a directory tree, publish its record, locate it,
download pieces from both hosts, interrupt and resume, extract safely, fail a check on a corrupted host copy, and refuse
unavailable shares without charge. Check at trace level that logs hold no key bytes or file content.

### 24. Document the module and expose discoverable help

Write the module README (purpose, status, callers, dependencies, boundaries, profile limits, upstream links, build, run and
test), companion documents for every public contract, the root README, a `talksphere help files` topic and an operator
walkthrough generated from a real run.

### 25. Publish acceptance evidence and the remaining-milestone handoff

Map FS-01 to FS-14 to tests and commands, report measured coverage, list known limits (including the step 2 profile and that shares with pieces above this node's download bound cannot
be downloaded), and note what Computation, Node API and the full-feature PoC need from File Sharing. Mark roadmap milestone 19
complete only then.
