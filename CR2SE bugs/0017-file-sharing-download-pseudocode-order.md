# 0017: File Sharing pseudocode checks share availability after reserving payment

- Status: resolved
- Affected CR2SE module(s): Public File Sharing
- Upstream revision: [554246b](https://github.com/beothorn/CR2SE/tree/554246ba529f6f25e5a7d18350715f1d4d1ae69b)
- Specification/contract/pseudocode/vector sections: [section 8](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/README.md#L449-L452), [section 12](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/README.md#L641-L657), [pseudocode sections 3 and 4](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/pseudocode/README.md#L70-L126)
- Upstream issue/fix: [#22](https://github.com/beothorn/CR2SE/issues/22); fixed in [d2b54e3](https://github.com/beothorn/CR2SE/commit/d2b54e3f6ae1299cb5b474cbfa82cd3c7a96cd0b)

## Problem and evidence

Section 8 says that "before accepting either retrieval operation, the provider
looks up the exact 32-byte share ID" and rejects `shareUnavailable` before
acceptance. The pseudocode `downloadOperation` calls `agreeAndReserve` first and
only then `shareStore.open(input.shareId) or fail shareUnavailable`. It also takes a
`verifiedManifest` parameter whose source is not stated, although the provider can
only know the manifest after locating the share. Separately, `manifestOperation`
checks `maximumManifestBytes <= offering limit` but not the lower bound of 70 that
section 12 requires.

## Minimal reproduction

A requester asks a provider that does not host S for `download(S, 0, 0, 1)`. The
pseudocode reserves the quoted price, then fails with `shareUnavailable`, after
acceptance. A manifest request with `maximumManifestBytes = 1` is not rejected by
the pseudocode's input checks.

## Expected behavior

Locate the hosted share and its manifest first, derive the range and price from
that manifest, reject `shareUnavailable` or an out-of-range request before any
reservation, and reject `maximumManifestBytes < 70`.

## Actual or ambiguous behavior

Following the pseudocode turns a free pre-acceptance rejection into a post-
acceptance failure and accepts an invalid manifest bound.

## Impact

Accounting differs between implementations (a reservation exists, then must be
released), and FS-04's "pre-acceptance unavailable failure with no charge" and
FS-05's `maximumManifestBytes69` rejection are contradicted.

## Proposed protocol correction

Reorder `downloadOperation`: open the snapshot (fail `shareUnavailable`), take its
manifest as the validated one, check the range and length, compute the price, then
`agreeAndReserve`. Add `require 70 <= input.maximumManifestBytes` to
`manifestOperation`. No wire value changes.

## TalkSphere handling

TalkSphere follows sections 8 and 12.

## Resolution

Fixed upstream in [d2b54e3](https://github.com/beothorn/CR2SE/commit/d2b54e3f6ae1299cb5b474cbfa82cd3c7a96cd0b): the download pseudocode locates the share and its stored manifest before reserving, and the manifest pseudocode requires the 70-byte bound.
