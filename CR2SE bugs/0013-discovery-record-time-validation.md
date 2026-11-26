# 0013: Discovery record validation pseudocode accepts issuedAt equal to expiresAt

- Status: resolved
- Affected CR2SE module(s): Discovery
- Upstream revision: [3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584)
- Specification/contract/pseudocode/vector sections: [address validation step 4](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/README.md#L289-L297), [share validation](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/README.md#L404-L408), [pseudocode section 1](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/pseudocode/README.md#L27-L52), [DI-03](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/acceptanceTests/README.md)
- Upstream issue/fix: [#18](https://github.com/beothorn/CR2SE/issues/18); fixed in [a100bc5](https://github.com/beothorn/CR2SE/commit/a100bc5bb3720c0ba07fd27b585c6d7b82537eb1)

## Problem and evidence

Sections 5, 6 and 7 require `issuedAt < expiresAt`, and DI-03 rejects
`issuedAt>=expiresAt`. The pseudocode's `validateCommonRecord` requires only
`record.issuedAt <= record.expiresAt`. The same paragraph also says share
records validate "any canonical endpoints", although a share record has no
endpoint field.

## Minimal reproduction

Sign a trust record with `issuedAt = expiresAt = 1100` and validate it at time
`1000` with skew `200` and lifetime `200`. Section 7 rejects it; the pseudocode's
time checks all pass (`1100 <= 1200`, `0 <= 200`). Its `expiresAt > now` check
only appears in the separate prose about currency, so an indexer following the
function accepts the record for indexing.

## Expected behavior

Reject every record whose `issuedAt` is not strictly less than `expiresAt`,
before any placement or charge.

## Actual or ambiguous behavior

The pseudocode admits a zero-lifetime record that the specification and DI-03
forbid; the share-record sentence describes a field that does not exist.

## Impact

Two conforming providers disagree on whether one `index` batch is valid, and
therefore on whether it is charged, which breaks atomic batch behavior.

## Proposed protocol correction

Change the pseudocode to `require record.issuedAt < record.expiresAt`, add
`require record.expiresAt > now`, and replace "and any canonical endpoints" with
"and the single availability byte `0x00` or `0x01`". No wire value or vector
changes.

## TalkSphere handling

TalkSphere follows sections 5 to 8 and DI-03, with a test for the equal-time
record.

## Resolution

Fixed upstream in [a100bc5](https://github.com/beothorn/CR2SE/commit/a100bc5bb3720c0ba07fd27b585c6d7b82537eb1): the pseudocode requires `issuedAt < expiresAt` and `expiresAt > now`, and share records name their availability byte. TalkSphere rejects the equal-time record in its record tests.
