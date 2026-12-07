# Public File Sharing acceptance evidence

Upstream: CR2SE [42213c7](https://github.com/beothorn/CR2SE/tree/42213c7764ef7e29c8512741ad25269a9d754a03), File Sharing
[acceptance cases](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/file-sharing/acceptanceTests/README.md)
FS-01 to FS-18 (FS-15 to FS-18 cover version 2).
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
| FS-15 version 2 roots and manifests | Pinned roots of 0, 1, 2, 3 and 5 leaves, both pinned 102-byte manifests and share IDs reproduced and decoded; listed pieces, missing or wrong roots, wrong counts, trailing, truncated and unknown versions refused; version 2 builds. `manifest::tree::tests::roots_match_the_pinned_vectors`, `manifest::codec::tests::version_2_*`, `manifest::build::tests::version_2_builds_record_roots` | `cargo test --locked --lib file_sharing::manifest` |
| FS-16 range proofs | The five pinned proofs reproduced and verified; every range of trees of 1 to 17 leaves verifies within 2·ceil(log2 n) hashes; flipped, short, long, swapped, misaligned and misplaced proofs refused; a downloader stores nothing from a bad proof. `manifest::tree::tests::*`, `download::pieces::tests::version_2_ranges_need_their_proofs` | same, and `file_sharing::download` |
| FS-17 version 2 download and hosts | Hosts keep piece trees (copied or in place), serve proofs equal to the in-memory tree, refuse reads from damaged trees; a version 2 download checks against the manifest; ranges from separate runs assemble the exact file; a share downloaded from two hosts, crashed and resumed from one host, extracts byte for byte. `host::store::tests::version_2_shares_keep_trees_and_serve_proofs`, `host::engine::tests::versions_are_served_apart`; process: `tests/files_process.rs`, `tests/files_large.rs` | `cargo test --locked --lib file_sharing::host` |
| FS-18 version separation | A share of one version is share_unavailable, uncharged, through the other version's offering; catalogs list their own version; a requester asks version 2 first and continues with version 1. `host::engine::tests::versions_are_served_apart`; process: the version 1 share of `damaged_and_unknown_shares_cost_nothing_and_hosting_survives_restart` | `cargo test --locked --test files_process` |

Process evidence over real `serve --node-root` processes (`tests/files_process.rs`): two hosts share one tree, publish at a
Discovery indexer, a client configured with the indexer alone locates both and downloads in two bounded steps from both,
extracts the exact tree and is refused an existing output; a damaged host copy and an unknown share cost nothing beyond the
manifest already bought; hosting survives restarts; trace logs hold no file content or key bytes. The two-host share is a
version 2 share hosted in place, and the version 1 share is found through the version 2 offering's share_unavailable.

Large shares (`tests/files_large.rs`, ignored by default): two hosts serve one sparse file in place as a version 2 share;
the downloader fetches from both, is killed after a quarter of the pieces, restarts, fetches only the missing pieces from
the second host and extracts a file equal to the source byte for byte. Throughput (`tests/files_bench.rs`, ignored by
default) on an Intel i5-5257U with the nodes in tmpfs, for a 32 MiB share: 0.06 MiB/s before milestone 20 (one 16 KiB
piece and about twenty durable image rewrites per request), 3.8 MiB/s after it.

Recorded large run (Intel i5-5257U, nodes on an SSD-backed ext4 file system, release build): a 4 GiB share (262144 pieces)
was hashed and hosted in place on both hosts in 95 s; the downloader stored 16384 pieces (256 MiB) from both hosts in 150 s
(1.70 MiB/s) and was killed; after restarting it fetched the remaining 245760 pieces (3.75 GiB) from the second host alone in
2501 s (1.54 MiB/s) and extracted a file equal to the source byte for byte. Two defects found on the way were fixed: a single
unknown outcome dropped a host for the rest of a long run, and a host's offering cached for longer than the 300-second Board
cache lifetime made every later request fail locally.

Abuse bounds: `service::tests::downloads_in_progress_are_bounded_per_requester` (a second download in progress is refused
before acceptance and uncharged; manifests stay allowed), and the trust-based bound wired by node composition.

## Coverage

Measured after milestone 20 with the [production coverage procedure](../../../docs_technical/coverage.md) (`cargo llvm-cov`, every
suite instrumented, all 1590 instrumented tests passing): 93.39% of production lines in the repository (52577/56297) and
94.07% of File Sharing with the new Services and Ledger compaction and chunked storage (3903/4149 lines in files under a
`file_sharing` path, named `files.rs`, or the compaction and chunking files).

## Known limits

- Throughput between two local nodes is about 1.5 to 1.7 MiB/s on disk (3.8 MiB/s in tmpfs) on a 2015 laptop CPU: each
  4 MiB request is copied, hashed and durably written several times through Services, Peer Protocol and both journals,
  and one download asks one host at a time. A 43 GB share takes about eight hours. A run over 40 GB was not recorded:
  the downloader keeps a real copy, and the test machine had 16 GB free; the largest recorded run is 4 GiB.
- A version 2 manifest grows with the number and names of files (bounded by `maximumFiles`, 16384 here), not their size.
- Version 1 shares are bounded by the 4 MiB manifest (about 512 GiB with 4 MiB pieces, 2 GiB with 16 KiB pieces).
- Sharing a file reads it once to hash it, keeping its piece hashes in memory (32 bytes per piece; about 84 MB for 43 GB at
  16 KiB pieces) to build its tree.
- An identity a host does not trust gets one download at a time from that host; a downloader fetches ranges one after
  another per host anyway, so this only limits parallel downloads of several shares.
- Exercised only between TalkSphere nodes; no independent implementation was available.
- `files-share` reads a local path on the node's machine; there is no remote upload, as the specification requires.
- Catalog record renewal happens when a page or publication needs it; republishing to indexers is an explicit command and
  nothing spends automatically.
- Extraction targets Linux filesystems: names that other platforms reinterpret are refused rather than mapped, and an
  alias on a case-folding destination is a conflict.
- A copied share changed on disk is found when a read verifies it; the read then fails uncharged. A share hosted in place
  is withdrawn as soon as its file's identity (inode, size or times) changes.
