# Discovery errors

Every Discovery operation fails with one category and never with identifiers, record bytes or peer text.

| Category | Meaning |
|---|---|
| Invalid | Malformed field, record, endpoint, cursor or signature, or a field of another operation. |
| Unsupported | Another service version, pricing model or record kind. |
| NotAvailable | The placement is unknown or the caller may not use it; the two cases look the same on purpose. |
| Limit | A finite limit was reached, including the result-limit rejection that keeps tied records together. |
| Conflict | A conflicting replay identifier or stale expectation. |
| Insufficient | The authorized credits cannot pay. |
| Storage | A durable read or write failed before commitment. |
| RecordUnavailable | An authorized retention check could not read the retained bytes; travels as `discovery_record_unavailable`. |
| Unknown | The effect may have been committed; recover through status and never retry blindly. |
| Unavailable | A local dependency (clock, randomness, signer) is missing. |

Mapping to Services: NotAvailable becomes `Denied` (wire `not_available`), RecordUnavailable becomes
`EvidenceUnavailable`, Cancelled maps back to Limit, and every other category keeps its name.
