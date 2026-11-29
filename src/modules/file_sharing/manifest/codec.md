# Manifest codec

Canonical bytes: `"CR2SEPFS" || u8(1) || u32be(pieceSize) || u32be(fileCount)`, then for each file
`u32be(componentCount) || (u32be(length) || component)... || u64be(size) || u32be(pieceCount) || pieceHash... || fileHash`.

- `Manifest.new(pieceSize, files)` validates canonical order, at least one file and piece counts matching sizes, and encodes.
- `Manifest.decode(bytes, limits{bytes, files})` returns Limit above the limits and Invalid for any other violation,
  including truncation and trailing bytes; it never reorders.
- A manifest exposes its piece size, files (a file's position is its index), exact bytes and share ID
  `SHA-256(bytes)`.
