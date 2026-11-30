# File Sharing checks

All checks are local; no remote check or check price exists.

- `manifest(request, response, terms, files)`: Pass when the price is exact, the ID echoed, the length within the
  requester's and offering's bounds, SHA-256 equals the share ID and the bytes are a canonical manifest of at most `files`
  files. Fail when a property is false; Inconclusive for an unusable request or a share above the local file limit.
- `download(request, response, manifest, terms)`: Pass when the echoed range, exact length and price match and the pieces
  are proven: in version 1 every piece hash matches the manifest and the response carries no proof; in version 2 the
  response's range proof verifies the pieces against the file's piece root. Inconclusive without the validated manifest
  of the requested share.
- `piecesMatch(manifest, range, data)`: whether data is exactly those pieces of a version 1 manifest.
- `piecesProven(manifest, range, data, proof)`: whether data is exactly those pieces of a version 2 manifest and the proof
  proves them. `pieceHashes(manifest, range, data)` gives each piece's SHA-256 with the file's root and piece count.
- `catalog(request, response, terms, provider)`: Pass when the price is exact and every record is a canonical positive
  share record of the provider, current and within lifetime and skew at `catalogAt`, in strictly ascending share order
  after the cursor, at most `limit` records, with `more` only on a full page.
