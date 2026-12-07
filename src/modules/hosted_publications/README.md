# Hosted Publications

Provider-hosted, publisher-signed pages and feed posts: CR2SE
[Hosted Publications](https://github.com/beothorn/CR2SE/blob/3219a71753bd54a780e7b047e564bd7867ff3584/modules/hosted-publications/README.md)
([accepted in CR2SE 3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584); [beothorn/CR2SE#14](https://github.com/beothorn/CR2SE/issues/14) closed), service `cr2se.hosted-publication`
version 1, pricing model `cr2se.hosted-publication.v1`. Optional in CR2SE's minimum profile; planned in
[milestone 15](../../../plans/15_Static_pages/PLAN.md).

**Status:** complete for the planned scope; HP-09 is completed by the Public Feeds module (plan steps 1-24 of [milestone 15](../../../plans/15_Static_pages/PLAN.md)). Implemented and tested: signing with the V1-V3 vectors, verification, the restricted envelope, terms and exact prices, the durable store and lifecycle, every operation (store, list, get, renew, remove with once-only release credits, paid byte checks), the Services codec, pinned definition, provider adapter and requester client, crash recovery across Services, Ledger and hosted files, the best-known version and equivocation rules, the Peer Protocol requester intents over real endpoints and an authenticated [exercise](../../../docs_technical/pages/EXERCISE.md). See [ACCEPTANCE.md](ACCEPTANCE.md), [HANDOFF.md](HANDOFF.md) and [REQUIREMENTS.md](REQUIREMENTS.md). Nothing is advertised on a Board by default.

A publisher that cannot accept connections (a phone) signs a publication and stores it, for a paid retention period, at any number of
hosts. Readers list and fetch it from any host and verify the publisher's signature themselves, so a host can withhold or serve an
older version but cannot forge content. Restricted content is encrypted for a chosen audience.

**Relationships.** Callers: node composition, the Services coordinator and the pages and feeds modules. Dependencies: Services,
Identity and Cryptography (identity IDs, signatures, X25519 and AEAD), Ledger (balances and release credits), Board (the
`identityEncryption` credential and the offering) and Messaging only through its public pricing helpers, ports and identifier types,
because placement, retention, renewal and removal rules are shared by reference. The module owns its placements and replay results;
its persistence is local and independent of every other paid service.

**Build and test** from the repository root: `cargo build --locked`, `cargo test --locked --lib modules::hosted_publications`. The authenticated exercise is `cargo run --locked --example pages -- run` (`cargo test --locked --example pages`; see `cargo run --locked -- help pages`).
