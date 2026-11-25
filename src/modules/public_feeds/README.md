# Public Feeds

CR2SE [Public Feeds](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/README.md) (`cr2se.open-social-messaging` version 1, publisher-served) and the feed posts of the
[Hosted Publications](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/hosted-publications/README.md) proposal ([beothorn/CR2SE#14](https://github.com/beothorn/CR2SE/issues/14)).
Planned in [milestone 16](../../../plans/16_Public_feeds/PLAN.md). Pinned contracts and decisions are in [REQUIREMENTS.md](REQUIREMENTS.md).

**Status:** in progress: canonical messages, signing, the durable feed, local publication, selectors, page selection and the publisher-served service with its local check are done (plan steps 1-9), the Peer Protocol exchange, SV-09 recovery, hosted posts and their multi-host reader, merging, an authenticated exercise (`cargo run --locked --example feeds -- run`, see the [exercise guide](../../../docs/feeds/EXERCISE.md)) and the `talksphere help feeds` topic (steps 10-16). Acceptance evidence and the client journey handoff follow.

**Why.** An ad-free social network needs a public substrate that costs something to read and cannot be forged: a publisher signs every message, a reader pays a small fixed price per page and verifies everything locally. A publisher that
cannot accept connections (a phone) has its posts hosted by other nodes; a reader merges both delivery modes into one view without trusting any host.

**Relationships.** Callers: node composition and the reader application. Dependencies: Services, Identity and Cryptography (through ports) and Hosted Publications for hosted posts. Messages are plain public data, so nothing here
depends on Messaging, Discovery, File Sharing or paid Storage.

**Build and test** from the repository root: `cargo build --locked`, `cargo test --locked --lib modules::public_feeds`.
