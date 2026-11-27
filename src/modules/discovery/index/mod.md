# Discovery indexer

The indexer serves one provider identity and offering.

- `planIndex(requester, records, now)`: validates a batch completely before any effect: limits and price, each record's
  encoding, signature and currency, unique record IDs and the store bounds. Invalid or Limit otherwise.
- `newIndexIds(count)`: random placement identifiers.
- `commitIndex(requester, ids, plan, acceptedAt)`: durably stores the batch at the coordinator's decision time and returns
  the index result; repeating it returns the same result. Invalid when a record is no longer current then.
- `answer(request, now)`: lookups and listings over the latest current records of placements and cache together. Records,
  host groups, evaluator groups and candidate groups are returned only whole; Limit when the first group exceeds its
  limit. Known identities include recent authenticated observations (one day).
- `entitlement(requester, indexId, recordId, now)`: NotAvailable unless the requester owns the placement, the record ID
  matches and `now < storedUntil`. The single allowance itself is counted by Services.
- `evidence(...)`: the exact retained bytes, or RecordUnavailable when they cannot be read.
- `remember`, `observe`, `noteIndexer`: feed the cache.
