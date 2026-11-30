# Piece store (Linux)

`Pieces.open(directory, limits)` keeps, per share, the verified manifest and, per file, two sparse files: the file's bytes
at their own offsets and the 32-byte hash of every verified piece at `index × 32`. It serves the requester contract's
manifests.

- `begin(manifest)` keeps a manifest within the limits; keeping it again changes nothing.
- `record(share, range, data)` stores every piece of the range whose hash matches the manifest and returns how many were
  newly stored. It reports `Invalid` when any piece or the total length is wrong; the matching pieces stay. A range's
  bytes are written and synced before its hashes, so after a crash a piece is either stored and verifiable or missing.
- `has(share, file, piece)` says whether a piece is recorded. `piece` returns its bytes after checking them again against
  the recorded hash and the manifest's hash, and reports `Storage` when they no longer match.
- `missing_count(share)` counts missing pieces. `gaps(share, limit)` lists runs of consecutive missing pieces (file,
  first, count) in order, at most `limit` of them. `missing(share)` lists every missing `(file, piece)` pair.
- `assemble(share, file, write)` passes a complete file in order and succeeds only when its whole-file hash matches. A
  piece found damaged is marked missing again, and the call reports `NotAvailable`. After a successful `assemble`,
  `part_path(share, file)` is exactly that file.
- `remove(share)` deletes a share and its pieces.
- Pieces are never shared between shares. A store written by an earlier version with one file per piece is migrated on
  open: verified pieces move into the sparse layout and the old files are deleted.
