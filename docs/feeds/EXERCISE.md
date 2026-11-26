# Native public feeds exercise

From the repository root on Linux with loopback networking:

```sh
cargo build --locked
cargo run --locked -- help feeds
cargo run --locked --example feeds -- --help
cargo run --locked --example feeds -- help run
cargo run --locked --example feeds -- run
cargo test --locked --example feeds
cargo test --locked --lib modules::public_feeds
```

Run creates five nodes in one operating-system process (a deliberate choice: separate reactors, identity files, stores and listeners, with every byte crossing an authenticated loopback socket, but no separate process
lifetimes, so it cannot show a node process crashing or restarting; see the limits below), each with its own protected identity file, its own listener and its own native Board, Services and Ledger journals. Two **hosts**
also own native hosted placements and a participant journal. The **direct publisher** owns a durable feed and registers *only* the feed family, so its Board offers nothing else (PF-13). The **hosted publisher** stands for a
phone behind NAT: it only dials out, and nothing ever connects to it. The **reader** requests both families. The same protected identity authenticates each connection, signs messages and publications and (for the reader)
opens restricted posts; private keys never leave Identity.

What the exercise checks, in order:

1. The hosted publisher and the reader connect to the hosts, and the reader to the direct publisher, and each fetches the provider's Board and definition directly from it.
2. **Direct feed.** The direct publisher publishes three messages locally (one with a small attachment). The reader reads `latest` with limit 2, then the page after the exclusive cursor, then a `since` page that matches
   nothing. Each read is quoted and charged the fixed read price (3), the reader's balance and the publisher's ledger agree after three reads, the empty page is a charged success, and the reader's own local check
   passes every result (signatures, hashes, selector echo, ordering, bounds and price).
3. **Hosted feed.** The hosted publisher signs six posts: public posts, one restricted to the reader, and one restricted to someone else. It stores overlapping parts of them at the two hosts at the exact quoted prices (its
   balance falls by exactly those prices).
4. The reader lists each host's `feed-post` stream two entries at a time with the exclusive `(sequence, publicationId)` cursor, fetches each post bounded by the size its entry stated, authenticates the publication
   signature, opens restricted posts locally and checks the three HP-09 bindings. It sees each post once even where both hosts hold it, never sees the post restricted to someone else (the host conceals it), and its
   balance at each host fell by exactly the list and get prices it was quoted.
5. Without its key the same reader still reads every public post and reports the restricted ones as unreadable.
6. The reader merges the direct and hosted posts into one newest-first view. A repeated sighting is one post, nothing conflicts, and provenance (the publisher) is kept for every post.

**Local authorization and spending.** Publication is a local administrative action (`Publisher`): nothing a peer, a message, an attachment or a host returns can publish, sign or spend. Every read has an explicit spending
ceiling equal to the price the reader calculated itself from the offering, so a quote above it is refused before anything is reserved; each further page is a separate, separately authorized read, and a retry after an
interrupted delivery is a new invocation at a new price (the interrupted one is never charged). Hosted reads are bounded by pages, entries and fetched bytes.

**Safe content handling.** Message text, media types, file names and attachment bytes are untrusted data. The module never executes, renders, fetches or follows them; a file name is shown only through the sanitizing
`displayName` accessor and must never be joined to a path; attachments should be decoded in a restricted environment by the application. A valid signature proves who signed the exact bytes, not that they are true or safe.

**Supported deployment profile.** A finite native Linux loopback profile. Offerings may advertise at most 64 results per page, 16384-byte messages and 32768-byte responses so a complete page fits one Services value, and a
hosted post (at most 16384 content bytes, less the envelope when restricted) is one publication. Default `serve` and `node-init` do not install or publish either family; the client journey plan adds that. Hosted Publications is
accepted upstream ([CR2SE 3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584)). Offering bounds are widened or narrowed in this example relative to the acceptance fixture only where the exercise needs it.

**Limits.** One placement is one copy at one host: redundancy is the publisher's choice and a host can withhold or omit content but cannot forge it. A pass of the local check does not prove completeness or that `more` is true.
Host and provider crash behavior is covered by the module tests (`public_feeds::service::crash_tests`), not by this loopback profile.

Help exits 0 without opening stores or sockets. Invalid syntax exits 2 and a runtime failure exits 1. Use `RUST_LOG=talksphere::modules::public_feeds=trace` for traces on stderr. The completion line goes to stdout.
