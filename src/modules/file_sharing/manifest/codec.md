# Manifest codec

Canonical bytes: `"CR2SEPFS" || u8(version) || u32be(pieceSize) || u32be(fileCount)`, then for each file
`u32be(componentCount) || (u32be(length) || component)... || u64be(size) || u32be(pieceCount)`, followed by:

- version 1: every piece hash, then the file hash;
- version 2: the file's piece root (see [tree.md](tree.md)), then the file hash.

A file record holds its path, size, piece hashes (version 1 only), piece root (version 2 only) and file hash.
`pieceCount(pieceSize)` gives its number of pieces.

- `Manifest.new(pieceSize, files)` builds version 1 and `Manifest.newV2(pieceSize, files)` version 2. Both validate
  canonical order, at least one file and piece counts matching sizes. Version 2 also requires a root and no listed
  hashes, and an empty file's root must be the empty root.
- `Manifest.decode(bytes, limits{bytes, files})` accepts either version. It returns `Limit` above the limits and
  `Invalid` for any other violation, including an unknown version, truncation and trailing bytes; it never reorders.
- A manifest exposes its version, piece size, files (a file's position is its index), exact bytes and share ID
  `SHA-256(bytes)`. The smallest version 1 manifest is 70 bytes; the smallest version 2 manifest is 102.
