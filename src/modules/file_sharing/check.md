# File Sharing checks

All checks are local; no remote check or check price exists.

- `manifest(request, response, terms, files)`: Pass when the price is exact, the ID echoed, the length within the
  requester's and offering's bounds, SHA-256 equals the share ID and the bytes are a canonical manifest of at most `files`
  files. Fail when a property is false; Inconclusive for an unusable request or a share above the local file limit.
- `download(request, response, manifest, terms)`: Pass when the echoed range, exact length, price and every piece hash
  match; Inconclusive without the validated manifest of the requested share.
- `piecesMatch(manifest, range, data)`: whether data is exactly those pieces.
- `catalog(request, response, terms, provider)`: Pass when the price is exact and every record is a canonical positive
  share record of the provider, current and within lifetime and skew at `catalogAt`, in strictly ascending share order
  after the cursor, at most `limit` records, with `more` only on a full page.
