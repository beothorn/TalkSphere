# Discovery responses

Every result carries `operation` and the exact `price`.

| Operation | Fields |
|---|---|
| index | `acceptedAt`, `placements`: `{indexId, recordId, storedUntil}` in submitted order |
| resolveIdentity | `identityId`, `addressRecords`, `indexers` |
| locateShare | `shareId`, `shareRecords`, `indexers` |
| findTrust | `subjectId`, `trustRecords`, `indexers` |
| listIdentities | `identities`, `more` |
| listTrust | `trustRecords`, `more` |

A candidate indexer is `{identityId, addressRecord}`. `Response.parse(value)` and `response.value()` convert; parsing checks
types and fixed lengths only, and the local check judges the records.
