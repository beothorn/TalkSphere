# Client Discovery catalogs

Three owner-only files under `client/discovery/`:

- `placements.json`: each placement this node paid an indexer to retain: the indexer, placement identifier, record ID,
  the exact indexed bytes (the retention check's expectation), the storage end time and the check outcome once run.
  At most 1024.
- `indexers.json`: remembered indexers with one signed address record each, the bootstrap of later lookups. At most
  64; an identity's newer record replaces its older one and the oldest is dropped beyond the bound.
- `published.json`: the greatest `(sequence, issuedAt)` of this node's own address record.

`nextVersion(now)` records the next own version before it is returned: the sequence grows by one and the issue time
never goes back, so a restart can never repeat or lower a signed version. `held(...)` lets a retention check name only an
active placement recorded here at that indexer. Every change is written atomically before memory changes.
