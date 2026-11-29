# Public File Sharing

CR2SE [Public File Sharing](https://github.com/beothorn/CR2SE/blob/cbe4e31056b98311f0e2b05075057038373a9062/modules/file-sharing/README.md)
(`cr2se.public-file-sharing` version 1). Planned in [milestone 19](../../../plans/18_Public_file_sharing/PLAN.md).

**Status:** in progress; see the plan for the completed steps.

**Why.** A share is an immutable file or directory tree identified by the SHA-256 of its canonical manifest, so any host that
has the bytes can serve it and any downloader can verify each piece on its own. Retrieval is paid; the share is public.

## Profile limits (plan step 2)

Values of a node are bounded at 65536 bytes by the Services budget, and every completed operation keeps its result in the
coordinator's journal. Peer Protocol moves large values as detached bodies up to its own state budget (1 MiB per endpoint),
so the Services budget is the binding bound. A download value of 32768 bytes would also fit it, but the profile keeps the
specification's minimum, in line with the Storage and Hosted Publications bounds: one 16384-byte piece per download and
manifests of at most 32768 bytes (about 1000 pieces, 16 MiB per share). Widening them means widening a budget shared by every
family and was not attempted.

**Known limit.** A piece cannot be split, so a share built elsewhere with pieces larger than 16384 bytes cannot be downloaded
by this node. The request is refused as a whole; no partial piece is returned or reported as downloaded.
