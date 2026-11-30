# File Sharing terms

`Terms.parse(offering, publisher)` validates a provided `cr2se.public-file-sharing` offering of version 1 or 2 (CR2SE
section 23) with pricing model `cr2se.public-file-sharing.v1`. The terms record their `version`; `minimumManifestBytes()`
is 70 in version 1 and 102 in version 2.

- requires the `cr2se.identity` precondition, no fixed `price` and the publisher as credit issuer;
- `minimumPrice` and `catalogPrice` at least one; `manifestByteFactor` and `downloadByteFactor` with a nonzero denominator;
- `maximumManifestBytes` at least the version's smallest manifest, `maximumDownloadBytes` at least 16384, `maximumFiles` and `maximumCatalogResults` in
  `1 .. 2^32-1`, `maximumCatalogRecordLifetimeSeconds` positive and `maximumCatalogClockSkewSeconds` zero or more;
- Unsupported for another service, version or model; Invalid for any other rule; Limit when a price at the maxima
  exceeds uint64.

`manifestPrice(N)` and `downloadPrice(D)` are `max(minimumPrice, ceil(bytes × numerator / denominator))`; the catalog price is
fixed.
