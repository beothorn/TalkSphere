# Public File Sharing

CR2SE [Public File Sharing](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/file-sharing/README.md)
(`cr2se.public-file-sharing` versions 1 and 2, pricing model `cr2se.public-file-sharing.v1`). Planned in
[milestone 19](../../../plans/18_Public_file_sharing/PLAN.md) and extended to shares of any practical size in
[milestone 20](../../../plans/19_Large_file_sharing/PLAN.md), against upstream
[42213c7](https://github.com/beothorn/CR2SE/tree/42213c7764ef7e29c8512741ad25269a9d754a03), which adds version 2
([section 23](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/file-sharing/README.md#23-version-2-service-hash-tree-manifests),
[CR2SE bug 0019](../../../CR2SE%20bugs/0019-file-sharing-manifest-bounds-share-size.md)).

**Status:** implemented and installed by node roots whose `node.json` has a `files` section, which publishes a version 1
offering (`public-files`) and a version 2 offering (`public-files-v2`); every node can download either. Evidence is in
[ACCEPTANCE.md](ACCEPTANCE.md).

**Why.** A share is an immutable file or directory tree identified by the SHA-256 of its canonical manifest, so any host
that has the bytes can serve it and any downloader can verify each piece on its own and resume or mix hosts. Retrieval is
paid; the share is public: a hash proves correspondence with named bytes, never safety, authorship or permanence.

## Large shares

Like a torrent, a share has no practical size limit:

- **Small manifests.** A version 2 manifest records one piece root per file, so it stays a few hundred bytes however
  large the files are. With 16 KiB pieces one file may hold up to 2^32-1 pieces, about 64 TiB. Every downloaded range
  comes with a range proof and is verified as it arrives, from any host.
- **Large requests.** One download returns up to 4 MiB: 256 pieces of 16 KiB, or one piece of any valid size, so shares
  built elsewhere with larger pieces download too. Manifests may also be up to 4 MiB, enough for version 1 shares of
  about 512 GiB with 4 MiB pieces. File Sharing values have their own budget; see [profile.md](profile.md).
- **No extra copies.** Hosts serve files where they are and withdraw a share whose file changed (`--copy` keeps a copy
  instead). Downloads keep one sparse file per shared file. Extraction moves the verified file into place on the same
  file system. A download that would not fit the free disk space is refused when it begins.
- **Interruptions.** An interrupted download resumes with only the missing pieces, from the same or other hosts.
  `node-ctl files` shows its progress, and each paid request has its own deadline, so a long download is not cut off.
- **Long-running nodes.** Finished Services and Ledger records are released, so a node keeps admitting work after
  millions of requests.
- **Trust.** Credits pay for bytes, but a host lets an identity it does not trust run only one download at a time; a
  trusted one gets the policy's `pending` quota. A request beyond the bound is refused before acceptance and costs
  nothing.

Measured throughput between two local processes on an Intel i5-5257U (2015) is about 1.5 to 1.7 MiB/s on disk and
3.8 MiB/s in tmpfs: each 4 MiB request is copied, hashed and durably written several times through Services, Peer
Protocol and both journals, and one download asks one host at a time. A 4 GiB share downloaded across a crash and a
change of host extracted byte for byte; see [ACCEPTANCE.md](ACCEPTANCE.md).

## Responsibilities and boundaries

- `manifest/`: canonical paths, piece layout, version 2 piece trees and range proofs, the manifest codec and its share
  ID, and link-safe building from files.
- `terms`, `standard`, `request`, `response`: the offering, pinned definition and operation codecs.
- `host/`: the verified share store, the signed catalog and the retrieval engine.
- `check`: the requester's local checks.
- `service/`: the Services provider adapter and requester, the participant and journal, and recovery.
- `wire`: Peer Protocol requester plans.
- `download/`: the verified piece store, multi-host download and safe extraction.

**Relationships.** Callers: node composition ([families/files](../../composition/node/families/files.md)) and the
`node-ctl` file commands. Dependencies: Services, Identity and Cryptography (signing, SHA-256), the Messaging ports for
clock, randomness and file writes, the Discovery share-record codec (no indexer needed, FS-14) and Peer Protocol for remote
calls. It uses neither paid Storage nor feeds or pages. The `share_unavailable` code lives in Peer Protocol.

**Build, run and test** from the repository root:

```sh
cargo build --locked
cargo test --locked --lib modules::file_sharing
cargo test --locked --lib endpoint::tests::files
cargo test --locked --test files_process
cargo run --locked -- help files
# Throughput and a multi-gigabyte crash-and-resume run (ignored by default; put TMPDIR on a disk for large sizes):
cargo test --locked --release --test files_bench -- --ignored --nocapture
TMPDIR=/path/on/disk TALKSPHERE_FILES_LARGE_BYTES=8589934592 cargo test --locked --release --test files_large -- --ignored --nocapture
```

See [the walkthrough](../../../docs_technical/files/WALKTHROUGH.md) for an operator exercise.
