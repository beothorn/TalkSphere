# Discovery

CR2SE [Discovery](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/discovery/README.md)
(`cr2se.discovery` version 1, pricing model `cr2se.discovery.v1`): signed, expiring address, share and trust records,
paid index placements, exact lookups, listings, the included retention check and bounded iterative lookup. Planned in
[milestone 18](../../../plans/17_Discovery_module/PLAN.md) against upstream
[554246b](https://github.com/beothorn/CR2SE/tree/554246ba529f6f25e5a7d18350715f1d4d1ae69b), which fixes the four defects
found while planning ([CR2SE bugs 0012-0015](../../../CR2SE%20bugs/README.md)).

**Status:** implemented and installed by node roots whose `node.json` has a `discovery` section; every node can request
it through `node-ctl`. Acceptance evidence is in [ACCEPTANCE.md](ACCEPTANCE.md).

**Why.** A client configured with one server must be able to find others without a central directory. Discovery lets
identities publish signed claims (where they listen, which share they host, how much they trust someone) and pay
indexers to keep them. Answers are clues to verify, never proof: a signature shows who made a claim, an endpoint is only
tried after the identity authenticates, and every query is paid so large crawls stay expensive.

**Responsibilities and boundaries.**

- `codec/`: canonical endpoints and the three record kinds. They need no indexer, so Public File Sharing can reuse the
  share record (DI-16).
- `terms`, `standard`, `request`, `response`: the offering, the pinned service definition and the operation codecs.
- `currency`, `keys`: when a record is current, which records of a key are latest (ties kept as equivocation), and XOR
  distance from the identity, share and trust keys.
- `index/`: the indexer engine: durable atomic placements (`store`), a bounded cache of learned records, authenticated
  observations and candidate beliefs (`cache`), and the answers (`answer`).
- `check`: the requester's local checks and the retention-check outcome.
- `service/`: the Services provider adapter, requester client and included check rules, the participant and its
  journal, and startup recovery.
- `wire`, `lookup`: Peer Protocol requester plans and the bounded iterative lookup over an injected hop.

**Relationships.** Callers: node composition ([families/discovery](../../composition/node/families/discovery.md)),
`node-ctl` Discovery commands and, later, Public File Sharing. Dependencies: Services (coordination, included check
allowances), Identity and Cryptography (ID derivation, Ed25519, SHA-256), the Messaging ports for clock, randomness and
signing, and Peer Protocol for remote calls. It does not use Messaging, Storage or Hosted Publications state. The
`discovery_record_unavailable` failure code lives in Peer Protocol, and Services counts a reported loss as consuming the
one included allowance.

**Build, run and test** from the repository root:

```sh
cargo build --locked
cargo test --locked --lib modules::discovery
cargo test --locked --lib endpoint::tests::discovery
cargo test --locked --test discovery_process
cargo run --locked -- help discovery
```

See [the walkthrough](../../../docs_technical/discovery/WALKTHROUGH.md) for an operator exercise with three servers and a client.
