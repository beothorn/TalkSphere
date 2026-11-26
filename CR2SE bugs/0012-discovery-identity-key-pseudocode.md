# 0012: Discovery pseudocode hashes the identity discovery key

- Status: resolved
- Affected CR2SE module(s): Discovery
- Upstream revision: [3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584)
- Specification/contract/pseudocode/vector sections: [specification section 10](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/README.md#L549-L577), [pseudocode section 2](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/pseudocode/README.md#L60-L66), [DI-10](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/discovery/acceptanceTests/README.md)
- Upstream issue/fix: [#17](https://github.com/beothorn/CR2SE/issues/17); fixed in [a100bc5](https://github.com/beothorn/CR2SE/commit/a100bc5bb3720c0ba07fd27b585c6d7b82537eb1)

## Problem and evidence

Specification section 10 defines `identityKey(identityId) = identityId`, with no
hash and no domain prefix; DI-10 asserts `identityKey(A.id) = A.id`. The
pseudocode's `discoveryKey` instead returns
`SHA256(normative address-key prefix || identityId)` for address records, and no
such address-key prefix exists in the specification.

## Minimal reproduction

Take the identity `c15712089820d9be130963d9c25b411f8801a3d62ab7d5f547437e21e6fbbedb`
from the address-record vector. Under section 10 its key is those same 32 bytes.
Under the pseudocode it is a SHA-256 output with an undefined prefix, so two
indexers `X` and `Y` can be ranked `X < Y` by one reading and `Y < X` by the other.

## Expected behavior

`resolveIdentity` ranks candidate indexers by XOR distance from the raw identity
ID, so independently written peers return candidates in the same order.

## Actual or ambiguous behavior

An implementation that follows the pseudocode cannot be built (the prefix is
undefined), and one that guesses a prefix orders candidates differently from
section 10 and fails DI-10.

## Impact

The candidate order in `resolveIdentity` is normative output, so the local
check of an honest provider following the other reading reports `fail`.

## Proposed protocol correction

Make the pseudocode match section 10:

```text
ADDRESS: return identityId
SHARE:   return SHA256(ASCII("CR2SE-DISCOVERY-SHARE-KEY-V1") || shareId)
TRUST:   return SHA256(ASCII("CR2SE-DISCOVERY-TRUST-KEY-V1") || subjectId)
```

No wire value or vector changes.

## TalkSphere handling

TalkSphere follows section 10 and DI-10. A unit test pins the identity key to
the raw identity ID.

## Resolution

Fixed upstream in [a100bc5](https://github.com/beothorn/CR2SE/commit/a100bc5bb3720c0ba07fd27b585c6d7b82537eb1): the pseudocode now returns the raw identity ID as the identity key. TalkSphere pins the identity key to the raw ID in its Discovery key tests.
