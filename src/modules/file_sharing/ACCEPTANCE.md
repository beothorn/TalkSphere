# Public File Sharing acceptance evidence

Upstream: CR2SE [cbe4e31](https://github.com/beothorn/CR2SE/tree/cbe4e31056b98311f0e2b05075057038373a9062), File Sharing
[acceptance cases](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/acceptanceTests/README.md).
Run everything with `cargo test --locked`; focused commands are below.

| Case | Evidence | Command |
|---|---|---|
| FS-01 canonical minimum manifest | The 70 bytes and share ID reproduced exactly and decoded. `manifest::codec::tests::the_pinned_vector_is_exact` | `cargo test --locked --lib file_sharing::manifest` |
| FS-02 construction | Fixture pieces 16384 and 1, empty file, independent hashes, sorted paths, piece sizes. `manifest::build::tests::the_fixture_tree_builds_canonically`, `piece::tests::*` | same |
| FS-03 rejection | Empty, duplicate and prefix paths, unsorted records, every component rule, counts, truncation at every length, trailing bytes, limits, links never followed. `path::tests::*`, `codec::tests::mutated_manifests_are_refused`, `build::tests::links_are_never_followed`, `unusable_trees_are_refused` | same |
| FS-04 import and availability | Advertised only after complete verification; missing, short, longer and wrong content refused; unhosted share refused before acceptance with `share_unavailable` and no charge. `host::store::tests::*`, `host::engine::tests::downloads_return_exact_pieces`, `service::tests::refusals_before_acceptance_are_uncharged`, `endpoint::tests::files::an_unhosted_share_is_refused_without_charge` | `cargo test --locked --lib file_sharing::host` |
| FS-05 manifest quote | Exact length and price, 69 and over-limit refused, 101 bytes cost 2, hash before parsing. `engine::tests::manifests_are_quoted_exactly`, `terms::tests::prices_are_exact_ceilings`, `check::tests::violated_retrievals_fail` | `cargo test --locked --lib file_sharing::terms file_sharing::check` |
| FS-06 download | 16385 bytes for 2 credits, last piece 1 byte, exact metadata. `engine::tests::downloads_return_exact_pieces`, `request::tests::ranges_are_exact_and_checked`, `service::tests::operations_run_through_services_with_exact_charges` | `cargo test --locked --lib file_sharing::request` |
| FS-07 ranges | Every listed rejection without wrap. `request::tests::ranges_are_exact_and_checked` | same |
| FS-08 integrity | Per-piece verification, corruption and swaps fail, whole-file hash required. `check::tests::*`, `download::pieces::tests::*` | `cargo test --locked --lib file_sharing::download` |
| FS-09 resumption and hosts | Only verified pieces kept, new range at another host with its own charge, uncertain requests not retried. `download::fetch::tests::*`; process `a_share_is_located_downloaded_from_two_hosts_and_extracted` | `cargo test --locked --test files_process` |
| FS-10 catalog cursor | Pages ordered by share ID with exclusive cursor and exact `more`, empty page charged. `engine::tests::catalogs_page_signed_records` | `cargo test --locked --lib file_sharing::host` |
| FS-11 catalog validation | Foreign, negative, expired, invalid, duplicate, unordered, cursor and limit violations fail; withdrawal removes the entry and signs a negative record. `check::tests::violated_catalogs_fail`, `catalog::tests::withdrawal_supersedes_the_claim` | same |
| FS-12 local checks and offerings | Pass, fail and inconclusive per operation; invalid and overflowing offerings refused before work. `check::tests::*`, `terms::tests::invalid_offerings_are_refused` | `cargo test --locked --lib file_sharing::check` |
| FS-13 extraction safety | Links never followed, existing names never overwritten (so case or normalization aliases conflict), hazardous names refused, no temporary leftovers, nothing executable. `download::extract::tests::*`; process extraction | `cargo test --locked --lib file_sharing::download` |
| FS-14 snapshots and independence | A staged result survives withdrawal and restart (SV-09 at every boundary); files work without a Storage, indexer, feed or page runtime. `service::tests::a_staged_result_survives_withdrawal`, `a_download_reopens_at_every_boundary`; nodes with only `files` publish nothing else (`composition::node::offering::tests::*`) | `cargo test --locked --lib file_sharing::service` |

Process evidence over real `serve --node-root` processes (`tests/files_process.rs`): two hosts share one tree, publish at a
Discovery indexer, a client configured with the indexer alone locates both and downloads in two bounded steps from both,
extracts the exact tree and is refused an existing output; a damaged host copy and an unknown share cost nothing beyond the
manifest already bought; hosting survives restarts; trace logs hold no file content or key bytes.

## Coverage

Measured with the [production coverage procedure](../../../docs/coverage.md) (`cargo llvm-cov`, every suite
instrumented, all tests passing): 93.35% of production lines in the repository (50818/54437) and 93.53% of the File
Sharing module, its node composition and commands (2546/2722 lines in files under a `file_sharing` path or named
`files.rs`).

## Known limits

- Shares with pieces larger than 16384 bytes cannot be downloaded (a piece cannot be split); one piece per download and
  manifests of at most 32768 bytes bound a share to about 16 MiB (see the [profile](profile.md)).
- Exercised only between TalkSphere nodes; no independent implementation was available.
- `files-share` reads a local path on the node's machine; there is no remote upload, as the specification requires.
- Catalog record renewal happens when a page or publication needs it; republishing to indexers is an explicit command and
  nothing spends automatically.
- Extraction targets Linux filesystems: names that other platforms reinterpret are refused rather than mapped, and an
  alias on a case-folding destination is a conflict.
- A host cannot learn that its own advertised share changed on disk until a read verifies it; the read then fails
  uncharged.
