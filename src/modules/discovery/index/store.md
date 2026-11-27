# Discovery placement store

Durable storage of accepted index placements.

- A **batch** is what one `index` invocation created: the requester, the acceptance time, the offering, the credit issuer,
  the price and its entries in submitted order. An **entry** is a placement identifier (32 random bytes), the exact
  record and its storage end time `min(record.expiresAt, acceptedAt + maximumIndexRetentionSeconds)`.
- `Store.open(dir, limits)` loads every batch file and verifies every record again; a damaged file fails with Storage and
  is never repaired. `Store.volatile(limits)` keeps batches in memory for tests.
- `store.admit(requester, records)` reports Limit when the records would exceed the total count or bytes, or the bounds
  per requester, per signer or per supersession key.
- `store.insert(batch)` writes the whole batch atomically as one file, or nothing. Inserting the same batch again changes
  nothing; reusing an identifier for different placements is a Conflict.
- `store.placement(id)` and `store.active(now)` read placements; `store.retainedBytes(id)` re-reads the exact bytes from
  durable storage and fails with RecordUnavailable when they are missing or damaged, NotAvailable for an unknown id.
- `store.reclaim(now)` removes batches whose placements have all ended.

Defaults: 4096 placements, 4 MiB, 256 per requester, 64 per signer, 16 per key.
