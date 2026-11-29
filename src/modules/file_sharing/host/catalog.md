# Host catalog

`Catalog.open(directory, lifetimeSeconds, terms)` requires `1 <= lifetime <= maximumCatalogRecordLifetimeSeconds`.
`current(signer, share, now)` returns the stored positive record while more than half its lifetime remains, otherwise signs a
greater `(sequence, issuedAt)` and writes it before returning. `withdraw(signer, share, now)` signs a newer negative record,
or nothing when the share was never claimed. Damaged record files fail with Storage.
