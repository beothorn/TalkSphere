# Public File Sharing

CR2SE [Public File Sharing](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md)
(`cr2se.public-file-sharing` version 1, pricing model `cr2se.public-file-sharing.v1`). Planned in
[milestone 19](../../../plans/18_Public_file_sharing/PLAN.md) against upstream
[cbe4e31](https://github.com/beothorn/CR2SE/tree/cbe4e31056b98311f0e2b05075057038373a9062), which fixes the three defects
found while planning ([CR2SE bugs 0016-0018](../../../CR2SE%20bugs/README.md)).

**Status:** implemented and installed by node roots whose `node.json` has a `files` section; every node can download.
Evidence is in [ACCEPTANCE.md](ACCEPTANCE.md).

**Why.** A share is an immutable file or directory tree identified by the SHA-256 of its canonical manifest, so any host
that has the bytes can serve it and any downloader can verify each piece on its own and resume or mix hosts. Retrieval is
paid; the share is public: a hash proves correspondence with named bytes, never safety, authorship or permanence.

## Profile limits

Values of a node are bounded at 65536 bytes by the Services budget, and every completed operation keeps its result in the
coordinator's journal. Peer Protocol moves large values as detached bodies up to its own state budget (1 MiB per endpoint),
so the Services budget is the binding bound. A download value of 32768 bytes would also fit it, but the profile keeps the
specification's minimum, in line with the Storage and Hosted Publications bounds: one 16384-byte piece per download and
manifests of at most 32768 bytes (about 1000 pieces, 16 MiB per share). Widening them means widening a budget shared by every
family and was not attempted. See [profile.md](profile.md); the [large shares plan](../../../plans/19_Large_file_sharing/PLAN.md) removes this limit.

**Known limit.** A piece cannot be split, so a share built elsewhere with pieces larger than 16384 bytes cannot be downloaded
by this node. The request is refused as a whole; no partial piece is returned or reported as downloaded.

## Responsibilities and boundaries

- `manifest/`: canonical paths, piece layout, the manifest codec and its share ID, and link-safe building from files.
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
```

See [the walkthrough](../../../docs/files/WALKTHROUGH.md) for an operator exercise.
