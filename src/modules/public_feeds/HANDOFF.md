# Public Feeds handoff to node composition and the client journey

Upstream behavior: [CR2SE 24c1cf1](https://github.com/beothorn/CR2SE/tree/24c1cf1a427ff655f17bdb27d7f3e38d9885264a) Public Feeds (`cr2se.open-social-messaging` version 1) and Hosted Publications version 1
([accepted in CR2SE 3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584); [beothorn/CR2SE#14](https://github.com/beothorn/CR2SE/issues/14) closed) for hosted feed posts. The module is complete at the engine, Services and Peer Protocol levels (see [ACCEPTANCE.md](ACCEPTANCE.md));
the pieces below are what a node must fill in and what is still missing.

## What a direct publisher node composes

Order: open the durable feed (`FeedStore::open(dir, identity, limits, maximum_messages)`), the Ledger and the Services journal, open the provider journal (`hosted_publications::journal::Journal::open`), build `FeedProvider` and `Client`,
register both with the Services registry, open the coordinator, call [`service::recovery::resume`](service/recovery.md), and only then publish the Board offering. `examples/feeds/owners.rs` is a working composition over native stores
(`Role::Direct`); a node that serves only the feed registers only the feed catalogue.

| Port | Fill it from | Notes |
| --- | --- | --- |
| `Signer` | the node's protected Identity (`composition::messaging::NodeIdentity`) | Signs messages and publications; the same identity opens restricted posts through `PersistentAgreement`. |
| `Clock`, `Entropy` | `SystemClock`, `SystemRandom` | Message IDs come from secure randomness; times are Unix seconds. |
| `FeedStore` limits | the offering's `info` limits | Messages are checked when added; files are judged against the profile so tightening an offering never makes older messages unreadable (reads skip what the offering no longer permits). |
| `Standards` | one pinned catalogue per installed family | The example's `Recognized` combines the hosted and feed catalogues for a reader; a composition crate should offer the same helper. |

## Client side (reader application, client journey)

- A reader builds `wire::Remote` from the selected Board offering and plans each page with an exact ceiling (the fixed read price). It then calls `check::evaluate` (through `client::evidence_of`) or relies on `Client::validate_result`,
  which refuses a result that does not pass.
- A hosted reader implements `hosted_reader::Host` over `hosted_publications::wire::Remote` (see `examples/feeds/exercise.rs`), reads with a `Budget`, and passes posts to `merge::merge` together with the verified direct pages.
  `merge::Observation::{direct, hosted}` give both delivery modes one identity: the canonical message bytes.
- The reader's own durable view (what was seen first, local conflicts, followed publishers, hosts and their placements) is the client journey's to keep; the exercise keeps everything in memory.
- Applications must decode attachments in a restricted environment and show file names only through `Attachment::display_name`.

## Peer policy integration

- **Direct feeds** create no placements and no release credits; reads are ordinary fixed-price services, so peer policy applies only through Ledger trust and admission.
- **Hosted posts** are Hosted Publications placements (see its [handoff](../hosted_publications/HANDOFF.md)): a publisher decides how many hosts hold each post, renews placements before they expire and removes old ones; replica counting
  and check outcomes follow that module.

## Still missing

- **Node composition and the client journey:** done in [plan 14](../../../plans/14_Client_journey/PLAN.md): a `feeds` section installs the direct feed, every node installs the reader, the client
  placement catalog records hosts and placements, and `feed-follow`, `feed-read` and `feed-show` keep durable subscriptions, cursors and the merged view
  ([follows](../../composition/node/client/follows.md)).
- **Upstream:** nothing; Hosted Publications is accepted and this module found no new protocol defect.
- **Not implemented by design:** replies, reactions, edits, reshares, deletion tombstones and free broadcast: version 1 defines none.
