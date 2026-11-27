# Discovery handoff to Public File Sharing

Milestone 19 (Public File Sharing) reuses these Discovery contracts without running an indexer:

- **Share records** (`codec::record`): `Record::sign(host, Claim { body: Body::Share { share_id, available } })` creates
  a host's availability claim; `Record::decode(bytes, maximum_endpoints)` verifies one from a catalog page. The share ID is
  SHA-256 of the canonical manifest, which File Sharing defines.
- **Currency and latest** (`currency`): `Window::is_current` and `latest` decide which catalog records are current and
  latest per `(host, share)`, keeping ties visible.
- **Locating hosts** (`request::Request::LocateShare`, `wire::Remote`, `lookup::run` with `Target::Share`): a paid
  `locateShare` at one indexer or a bounded iterative lookup returns host identities; resolve each host separately with
  `Target::Identity` before connecting, and confirm possession only through File Sharing's own manifest and pieces.
- **Indexing catalogs**: a crawler verifies each catalog record and pays an indexer with `Request::Index`; the
  `discovery-index` command already indexes any valid signed record.

Open points for milestone 19: File Sharing's `catalog` operation that returns a host's own positive share records in
pages, and a node command that publishes share records for hosted shares.
