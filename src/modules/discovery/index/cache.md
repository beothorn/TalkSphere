# Discovery cache

Bounded knowledge that carries no retention obligation and may be evicted at any time.

- `remember(record)` keeps a verified record; when the signer reaches its bound its oldest record is dropped, otherwise the
  oldest record overall when the cache is full.
- `observe(identity, now)` records an authenticated connection; the oldest observation is dropped when full. An
  observation is local metadata, never proof.
- `noteIndexer(identity, offers)` records whether the identity is believed to offer Discovery; only believed indexers are
  returned as candidates.

Defaults: 4096 records (16 per signer), 4096 observations, 1024 indexer beliefs.
