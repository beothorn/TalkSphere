# 0015: Discovery retention check has no distinct report for an absent placement

- Status: resolved
- Affected CR2SE module(s): Discovery, Peer Protocol
- Upstream revision: [3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584)
- Specification/contract/pseudocode/vector sections: [section 23](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/README.md#L1146-L1167), [pseudocode section 8](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/pseudocode/README.md#L206-L230), [Peer Protocol failure codes](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/peer-protocol/README.md#L266-L280), [DI-13](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/acceptanceTests/README.md)
- Upstream issue/fix: [#20](https://github.com/beothorn/CR2SE/issues/20); fixed in [554246b](https://github.com/beothorn/CR2SE/commit/554246ba529f6f25e5a7d18350715f1d4d1ae69b)

## Problem and evidence

Section 23 says a retention check fails when the provider "validly reports that
the accepted placement is absent before storedUntil". Pseudocode
`verifyPlacementCheck` returns `FAIL` for such a report. But no wire value
expresses it. The only candidate failure code, `not_available`, also means
"concealed authorization failure", and DI-13 requires the provider to refuse an
already consumed allowance, an unauthorized owner, a wrong record ID and an
expired placement without evidence. Storage had the same gap, closed by the
dedicated `storage_byte_unavailable` code ([#12](https://github.com/beothorn/CR2SE/issues/12)).

## Minimal reproduction

1. A indexes record `R` at P and receives `indexId I`, `storedUntil 1040`.
2. At time 1010 A checks `(I, R)`; P sends complete evidence and marks the
   allowance consumed, but the response is lost, so A records `inconclusive`.
3. A asks again; P refuses with `not_available` because the allowance is consumed.

A cannot tell this refusal from a P that lost `R`. Treating `not_available` as
"absent" turns step 3 into a false `fail`; treating it as inconclusive means a
P that really lost `R` can never be shown to fail.

## Expected behavior

A placement P has lost before `storedUntil` produces a distinct report that the
requester maps to `fail`; consumed, unauthorized, wrong-ID and expired checks
stay indistinguishable `not_available` refusals mapped to `inconclusive`.

## Actual or ambiguous behavior

The `fail` branch for an absent placement is unreachable, or reachable only by
misreading `not_available`, depending on the implementation.

## Impact

Requesters either blame honest indexers after a lost response, or cannot detect
lost index placements at all. Either way, independent implementations disagree.

## Proposed protocol correction

Add a Peer Protocol failure code such as `discovery_placement_unavailable`,
used only after P has validated the requester's ownership, the record ID, an
unconsumed allowance and `now < storedUntil`, and found the bytes missing. It
consumes the allowance and the requester computes `fail`. Every other refusal
remains `not_available` and `inconclusive`. Add both cases to DI-13.

## TalkSphere handling

Until upstream decides, TalkSphere maps every refusal to `inconclusive` and
never reports an absent placement, so it sends no undefined code. That limits
detection; it does not change wire behavior.

## Resolution

Fixed upstream in [554246b](https://github.com/beothorn/CR2SE/commit/554246ba529f6f25e5a7d18350715f1d4d1ae69b): the dedicated `discovery_record_unavailable` failure consumes the allowance and makes the requester's outcome `fail`; every other refusal stays `not_available` and `inconclusive` (DI-13). TalkSphere implements the code; the interim workaround is no longer needed.
