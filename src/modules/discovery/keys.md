# Discovery keys and distance

- `identityKey(identityId)` is the identity ID itself.
- `shareKey(shareId)` is `SHA-256("CR2SE-DISCOVERY-SHARE-KEY-V1" || shareId)`.
- `trustKey(subjectId)` is `SHA-256("CR2SE-DISCOVERY-TRUST-KEY-V1" || subjectId)`.
- `distance(node, key)` is the bytewise XOR of the two 32-byte values; comparing those bytes in order compares the
  distance as an unsigned 256-bit big-endian integer. A smaller value is closer.

Distance orders candidates so independent peers rank them identically. It is not evidence of honesty.
