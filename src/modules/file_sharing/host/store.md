# Host share store (Linux)

`Store.open(directory, limits{shares, bytes, manifest})` loads every share, discarding unfinished imports; a malformed,
misnamed, incomplete or over-limit share fails with Storage. Each share is stored as its manifest plus files named by index.

- `import(manifest, source)` copies files from `source(index)`, verifying every piece and file hash and length, and
  advertises the share only when all match; Invalid for a mismatch, Limit above the bounds, Storage on failure. A held
  share is unchanged.
- `importInPlace(manifest, sources)` hosts a share where its files are. `sources` gives, in manifest order, each file's
  absolute path and the `Stamp` it had while the manifest was built. Nothing is copied. Each file is reopened without
  following any link and must still have that stamp and the manifest's size; otherwise the import is `Invalid`. In-place
  shares count toward the share limit, not the byte limit. `inPlace(id)` tells the mode.
- A file hosted in place that changed, moved or disappeared makes `read` fail with `Storage` and withdraws its share.
  A change while the node was stopped withdraws the share at the next `open`.
- `withdraw(id)` removes a share for later requests (false if unknown). An already opened read keeps its bytes.
- `manifest(id)`, `shares()` (ascending) and `bytes()` inspect the store.
- `read(id, range, length)` returns the verified bytes of a range; ShareUnavailable when not hosted, Storage when stored
  bytes are damaged.
