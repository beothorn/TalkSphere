# Discovery requests

A request is one of the six operations with exactly its own fields; a known field of another operation is Invalid and
unknown extension fields are ignored.

| Operation | Fields |
|---|---|
| index | `records`: array of encoded records |
| resolveIdentity | `identityId`, `recordLimit`, `indexerLimit` |
| locateShare | `shareId`, `recordLimit`, `indexerLimit` |
| findTrust | `subjectId`, `recordLimit`, `indexerLimit` |
| listIdentities | `limit`, optional `afterIdentityId` |
| listTrust | `limit`, and all three of `afterEvaluatorId`, `afterSubjectId`, `afterRecordId` or none |

IDs are exactly 32 bytes and limits are uint32.

- `Request.parse(value)` decodes and `request.value()` encodes.
- `request.price(terms)` checks the limits against the offering and returns the exact price. Lookup limits must be in
  `1 .. maximumLookupResults` and pages in `1 .. maximumListResults`. An index batch must hold `1 .. maximumIndexRecords`
  records whose encoded lengths sum to at most `maximumIndexBytes`. It fails with Invalid, or Limit when the sum or
  price overflows.

Record validity is decided separately, before any effect.
