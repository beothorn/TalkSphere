# Provider adapter

Serves only its own provided offering to the authenticated requester. Assessment judges the request completely, refusing an
unhosted share before acceptance, and states the exact factor. Execution reads the verified result once, refuses a price
above the accepted one and journals it; completion, preparation and commitment answer only from the journal, so recovery
repeats exactly the charged reply even after the share was withdrawn. Remote evidence is unsupported.

- `withTerms(terms)` serves the offering of those terms (for example version 2 beside version 1, sharing one engine and
  participant); a share of the other version is `share_unavailable`.
- `withDownloadLimit(limit)` bounds the downloads one requester may have in progress, from execution to commit or abort.
  A download beyond it is refused before acceptance with `resource_limit` and costs nothing. Manifests and catalogs are
  not limited. Node composition allows one download at a time to an identity it does not trust and the policy's
  `pending` quota to a trusted one: credits pay for the bytes, but do not entitle a peer to every 4 MiB slot of a host.
- The settlement effect of a result is its SHA-256; a download is journaled by its request, see
  [journal.md](journal.md). `regenerate(engine, budget, maximum, source)` produces a journaled download again.
