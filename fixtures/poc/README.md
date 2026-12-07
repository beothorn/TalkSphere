# PoC golden fixtures

Exact bytes TalkSphere produced, each with its logical meaning, so another codec can reproduce more than formatting.
Records are Peer Protocol application records as framed inside Transport DATA: kind byte (1 control, 2 body), a four-byte
big-endian length, then the body. Upstream revision for behavior: see `docs_technical/poc/MATRIX.md`.

| File | Source | Reproducible byte for byte? |
|---|---|---|
| `values.json` | `tests/poc_fixtures.rs`, from the library encoders | Yes: typed values (uint64 maximum, int64 minimum, uint32 maximum, `abc`, empty bytes, multi-byte UTF-8, negative-zero float, double one), the specification's two framing vectors, and a 5000-byte detached bytes value with the cut points a decoder must be insensitive to |
| `exchange_third_party_store.json` | two real nodes plus an issuer (`poc_process::capture_the_third_party_store_exchange`) | No: it carries this run's quotes, signatures and times. Parse and re-frame it, and compare each record's `decoded` JSON and the balance changes |
| `exchange_refused.json` | `poc_process::capture_a_refused_exchange` | No (same reason); shows a `failure` record with code `not_authorized` and no charge |
| `node_api_blobs.json` | `node_api_process::capture_a_blob_exchange` | Yes apart from node-chosen handles and request IDs, written `$BLOB` and `$ID` |

Not captured: claim redemption controls, which need an issued claim certificate; they are covered by library tests only.

Rewrite with `UPDATE_POC_FIXTURES=1` (see `docs_technical/poc/TESTING.md`); without it the tests only check these files. They contain
no keys or tokens: public identities, signed orders and quotes only.
