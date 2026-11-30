# Piece trees and range proofs

Version 2 of File Sharing commits to a file's pieces through one hash, the piece root (CR2SE section 23).

- `leaf(pieceHash)` is `SHA-256(0x00 || pieceHash)`; `node(left, right)` is `SHA-256(0x01 || left || right)`. The root
  of a range splits it at the largest power of two below its length (RFC 9162). `emptyRoot()` is SHA-256 of nothing.
- `Tree.build(pieceHashes)` keeps every level of aligned, perfectly balanced subtrees, about two hashes per piece.
  - `root()` gives the piece root.
  - `proof(first, count)` gives the range proof of those pieces: the hashes of the largest subtrees holding none of
    them, left to right. It has at most 64 hashes, and is `Invalid` for an empty range or one past the last piece.
  - `leafAt(index)` gives one leaf hash.
  - `encode()` and `decode(bytes, pieces)` are the durable form, every level concatenated; a wrong length is `Invalid`.
- `Root` computes a piece root from piece hashes given one at a time, keeping one pending hash per level.
- `verify(root, pieces, first, pieceHashes, proof)` is true only when the returned pieces' hashes and the proof rebuild
  `root` and every proof hash is used.
