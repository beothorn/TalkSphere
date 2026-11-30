# File Sharing responses

Every result has `operation` and `price`: manifest (`shareId`, `manifest`), download (`shareId`, `fileIndex`,
`firstPiece`, `pieceCount`, `data`, and in version 2 `proof`, the concatenated range-proof hashes) and catalog
(`catalogAt`, `shareRecords`, `more`). Parsing checks types and ID lengths only; the local checks judge contents.
