# Host share store (Linux)

`Store.open(directory, limits{shares, bytes, manifest})` loads every share, discarding unfinished imports; a malformed,
misnamed, incomplete or over-limit share fails with Storage. Each share is stored as its manifest plus files named by index.

- `import(manifest, source)` copies files from `source(index)`, verifying every piece and file hash and length, and
  advertises the share only when all match; Invalid for a mismatch, Limit above the bounds, Storage on failure. A held
  share is unchanged.
- `withdraw(id)` removes a share for later requests (false if unknown). An already opened read keeps its bytes.
- `manifest(id)`, `shares()` (ascending) and `bytes()` inspect the store.
- `read(id, range, length)` returns the verified bytes of a range; ShareUnavailable when not hosted, Storage when stored
  bytes are damaged.
