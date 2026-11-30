# 0019: File Sharing manifests make share size depend on piece size and move in one unresumable transfer

- Status: resolved
- Affected CR2SE module(s): Public File Sharing (and the Discovery share records that name its shares)
- Upstream revision: [cbe4e31](https://github.com/beothorn/CR2SE/tree/cbe4e31056b98311f0e2b05075057038373a9062)
- Specification/contract/pseudocode/vector sections: [§4 Pieces](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md#4-pieces),
  [§6 Canonical manifest](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md#6-canonical-manifest), [§10 Offering limits](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md#10-offering-limits-and-shape),
  [§12 Manifest operation](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md#12-manifest-operation), [§13 Download operation](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md#13-download-operation)
- Upstream issue/fix: [#24](https://github.com/beothorn/CR2SE/issues/24), fixed in [42213c7](https://github.com/beothorn/CR2SE/commit/42213c7764ef7e29c8512741ad25269a9d754a03)

## Problem and evidence

The module's goal (§1) is to "verify pieces independently so downloads can resume or use several hosts". That holds for
file bytes but not for the manifest. A version 1 file record lists every piece hash (§6), so the manifest grows by 32 bytes
for every piece: 1/512 of the data at the 16 KiB minimum piece size, 1/131072 at the 4 MiB maximum. The manifest is
returned whole by one `manifest` invocation (§12), and it can only be checked once all of it has arrived, against
`SHA-256(manifest) = shareId`. So:

- the manifest can't be resumed, split across hosts, or checked part by part; a broken transfer is a new paid invocation
  for the whole manifest;
- the size of a share is bounded by the largest single value both peers will carry, multiplied by piece size / 32;
- small pieces, which are the specification's minimum and the cheapest unit to retry or spread over hosts, make large
  shares impractical.

## Minimal reproduction

A single 43 GB file (43 000 000 000 bytes):

| Piece size | Pieces | Manifest |
|---|---:|---:|
| 16384 | 2 624 512 | about 84 MB in one invocation |
| 4194304 | 10 253 | about 328 KB |

With the illustrative offering of §10 (`maximumManifestBytes` 16777216), shares are bounded to about 8 GiB at 16 KiB
pieces and about 2 TiB at 4 MiB pieces. An 84 MB manifest has to be accepted, received and buffered as one value before
any byte of it can be trusted.

## Expected behavior

As in BitTorrent v2, total share size should not depend on piece size beyond the uint32 piece count (`2^32-1` pieces,
64 TiB per file at 16 KiB). The metadata a downloader must fetch before its first verified piece should be small and bounded
by the number and names of files, not by their sizes. Every piece should be verifiable as it arrives, from any host.

## Actual or ambiguous behavior

Share size is bounded by the manifest value, and the manifest is the only part of a share that can't be verified
incrementally, resumed, or fetched from several hosts.

## Impact

Implementations that bound values for memory safety, as every implementation must, can't share large files with small
pieces. Implementations have to choose between large pieces, which make retries and multi-host spreading coarse and still
leave the manifest growing linearly, and very large single values. Different choices fragment interoperability.

## Proposed protocol correction

Add a hash-tree manifest (manifest version 2, carried by File Sharing service version 2):

1. A version 2 file record replaces the list of piece hashes with one 32-byte **piece root**: the RFC 9162 Merkle Tree Hash
   over the file's piece hashes (leaf `SHA-256(0x00 || pieceHash)`, node `SHA-256(0x01 || left || right)`, split at the
   largest power of two below the count). An empty file uses a defined constant root. The header uses `u8(2)`. The share
   ID stays `SHA-256(manifest)`.
2. A version 2 `download` output adds `proof`: the hashes of the maximal subtrees that lie outside the requested consecutive
   range, ordered left to right. Its length is deterministic from (piece count, first piece, piece count requested) and
   at most about `2 * ceil(log2 pieceCount)` hashes. The downloader hashes the returned pieces, combines them with the proof,
   and compares the result with the piece root before storing any piece. Proof bytes aren't charged.
3. The rest of version 1 is unchanged: piece sizes, ranges, pricing, catalogs, `share_unavailable`. A version 1 offering
   keeps serving version 1 manifests. Discovery share records name a share ID; whether they need to state the manifest
   version is an open question.
4. Add vectors for the tree (0, 1, 2, 3 and 5 leaves), for range proofs at the start, middle and end of a file, and for a
   version 2 manifest with its share ID. Add acceptance cases for a forged proof, a proof of the wrong length, and a range
   fetched from two hosts.

The manifest then grows only with the number of files and the length of their paths. Very large file counts remain bounded
by `maximumFiles` and are out of scope here.

Alternatives considered: a ranged `manifest` operation over version 1 bytes can't be checked until the last byte arrives,
and it can't tell which host sent a bad range. Requiring large pieces keeps the linear growth and loses fine-grained resume.

## TalkSphere handling

The [large shares plan](../plans/19_Large_file_sharing/PLAN.md) waits for the settled format before implementing version 2.
Meanwhile it fixes the local limits that prevent large version 1 shares (operation retention, download values, piece
storage). No workaround changes wire behavior.

## Resolution

Fixed upstream in [42213c7](https://github.com/beothorn/CR2SE/commit/42213c7764ef7e29c8512741ad25269a9d754a03)
as [File Sharing version 2, section 23](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/file-sharing/README.md#23-version-2-service-hash-tree-manifests).
It follows the proposal, using service version 2 with the version 1 pricing model. Each offering hosts only its own manifest
version, and Discovery records are unchanged. Every vector was computed by two independent implementations, and the proof
length bound was checked exhaustively up to 299 leaves. TalkSphere implements it in steps 13 to 18 of the
[large shares plan](../plans/19_Large_file_sharing/PLAN.md).
