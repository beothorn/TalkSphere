# File Sharing requests

| Operation | Fields |
|---|---|
| manifest | `shareId`, `maximumManifestBytes` |
| download | `shareId`, `fileIndex`, `firstPiece`, `pieceCount` |
| catalog | `limit`, optional `afterShareId` |

IDs are 32 bytes. A known field of another operation is Invalid; unknown fields are ignored.
`checkLimits(terms)` requires the version's smallest manifest (70 or 102 bytes) `<= maximumManifestBytes <= offering limit`, a positive piece count and
`1 <= limit <= maximumCatalogResults`. `range.bytes(manifest, terms)` returns the exact bytes of a range: the file and first
piece must exist, `pieceCount >= 1`, `pieceCount <= filePieceCount - firstPiece` and the bytes at most
`maximumDownloadBytes`; otherwise Invalid. Empty files have no ranges.
