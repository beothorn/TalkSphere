# 0018: File Sharing catalog pseudocode omits expiry, availability and more

- Status: resolved
- Affected CR2SE module(s): Public File Sharing
- Upstream revision: [554246b](https://github.com/beothorn/CR2SE/tree/554246ba529f6f25e5a7d18350715f1d4d1ae69b)
- Specification/contract/pseudocode/vector sections: [section 14](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/README.md#L779-L802), [pseudocode section 5](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/pseudocode/README.md#L128-L152), [FS-10, FS-11](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/file-sharing/acceptanceTests/README.md)
- Upstream issue/fix: [#23](https://github.com/beothorn/CR2SE/issues/23); fixed in [d2b54e3](https://github.com/beothorn/CR2SE/commit/d2b54e3f6ae1299cb5b474cbfa82cd3c7a96cd0b)

## Problem and evidence

Section 14 requires every catalog record to have `available = true` and
`expiresAt > catalogAt`, and the output to carry `more`. The pseudocode's
`catalogOperation` checks the signer, skew and lifetime, but not `expiresAt > now`
or `available`, and returns no `more` field. It also refers to
`record.providerId`, a field the Discovery share record calls `hostId`.

## Minimal reproduction

A host keeps a positive record for share S that expired at time 900 and builds a
catalog page at time 1000 with skew 300 and lifetime 200. The pseudocode returns
it; section 14 and FS-11 ("expired record ... ASSERT fail") forbid it. Its output
also lacks `more`, which the output schema and FS-10 (`more=true`) require.

## Expected behavior

Only current positive records signed by the provider are returned, and the page
carries `more`.

## Actual or ambiguous behavior

A host following the pseudocode returns pages that an honest requester's check
must fail.

## Impact

Independent hosts and requesters disagree on valid catalog pages.

## Proposed protocol correction

Add `require record.available`, `require record.expiresAt > now` and
`require record.hostId == localIdentityId` (renamed from `providerId`), and return
`more` with the immediate-successor meaning of section 14. No wire value changes.

## TalkSphere handling

TalkSphere follows section 14.

## Resolution

Fixed upstream in [d2b54e3](https://github.com/beothorn/CR2SE/commit/d2b54e3f6ae1299cb5b474cbfa82cd3c7a96cd0b): the catalog pseudocode requires available, current, host-signed records and returns `more`.
