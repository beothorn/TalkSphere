# Node backup and restore

`backup(root, output)` copies a stopped node into the new owner-only directory `output` and returns its identity:

- `identity/`: the identity keys, through Identity's protected backup;
- `replica.key`: the hosted-replica data key, when present;
- `catalog.json`: the lease catalog;
- `balances.json`: the credits owned from every issuer the node knows (the Ledger's known peers plus each cataloged
  provider) and its exact trust in each peer; a backup written before trust was kept still restores, with no trust;
- `node.json`: the configuration.

The backup holds private keys and is not encrypted. No stored object and no Storage, Services or Ledger state is
included. It fails when `output` exists, the node is running (its identity is locked) or a part cannot be written; a
partial backup is removed.

`restore(backup, root, config)` creates the new node root `root` with the same identity, a fresh Ledger holding the
owned balances, the catalog (with encryption formats) and the backed-up `node.json` or `config`. It fails for a
non-empty root, a missing or damaged part, or a catalog or balances of another identity; a failed restore leaves no
`public-id`, so the root cannot be started.
