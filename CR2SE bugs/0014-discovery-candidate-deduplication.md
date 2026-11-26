# 0014: Discovery candidate pseudocode drops equivocating address records

- Status: resolved
- Affected CR2SE module(s): Discovery
- Upstream revision: [3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584)
- Specification/contract/pseudocode/vector sections: [section 11](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/README.md#L581-L602), [section 5 equivocation](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/README.md#L304-L310), [pseudocode section 2](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/pseudocode/README.md#L68-L75), [DI-10](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/acceptanceTests/README.md)
- Upstream issue/fix: [#19](https://github.com/beothorn/CR2SE/issues/19); fixed in [a100bc5](https://github.com/beothorn/CR2SE/commit/a100bc5bb3720c0ba07fd27b585c6d7b82537eb1)

## Problem and evidence

Section 11 sorts candidate entries by XOR distance, "then by record ID when
equivocation produces more than one address record for one identity", and
forbids only duplicate `(identityId, recordId)` pairs. DI-10 asserts the same.
The pseudocode's `candidateIndexers` deduplicates by identity ID and sorts by
`(distance, identityId)`, so it keeps one address record per identity and never
uses record ID as a tie-breaker.

## Minimal reproduction

An indexer knows candidate `C` through two valid address records tied at the
highest `(sequence, issuedAt)`, with record IDs `r1 < r2`. Section 11 returns
`[(C, r1), (C, r2)]`. The pseudocode returns one entry, chosen arbitrarily.

## Expected behavior

Both tied entries are returned in record-ID order, so the requester sees the
candidate's equivocation, as section 5 requires for direct lookups.

## Actual or ambiguous behavior

Following the pseudocode silently selects one tied record as authoritative,
which section 5 forbids, and its output fails DI-10.

## Impact

Requesters cannot detect an equivocating candidate indexer, and two conforming
providers return different `indexers` arrays for the same state. It is also
unclear whether `indexerLimit` counts identities or entries.

## Proposed protocol correction

Replace the pseudocode with:

```text
function candidateIndexers(key, knownPeers, count):
    entries = one entry per (identityId, current tied latest address record)
    sort ascending by (xorDistance(identityId, key), recordId)
    return the first count entries, never splitting one identity's tied entries;
        reject before acceptance if the first identity's entries exceed count
```

and state in section 11 that `indexerLimit` counts entries and that an
identity's tied entries are returned together, as for `resolveIdentity`.

## TalkSphere handling

TalkSphere follows section 11. Until upstream decides how `indexerLimit`
interacts with tied entries, it returns complete identity groups that fit and
documents that choice as local.

## Resolution

Fixed upstream in [a100bc5](https://github.com/beothorn/CR2SE/commit/a100bc5bb3720c0ba07fd27b585c6d7b82537eb1): candidate groups keep tied address records together, `indexerLimit` counts entries, and a too-large closest group is a pre-acceptance result-limit rejection (DI-10). TalkSphere implements that rule; the interim local choice is no longer needed.
