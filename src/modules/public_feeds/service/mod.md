# Publisher-served feed service

`cr2se.open-social-messaging` version 1: the publisher's own identity serves one bounded page per paid `read` at a fixed price, and the check is local and included.

| Contract | Responsibility |
| --- | --- |
| [Codec](codec.md) | Typed `read` request and output values |
| [Check](check.md) | The reader's local verification (PF-11) |
| [Standard](standard.md) | Pinned definition and Services recognition |
| [Provider](provider.md) | Stage, prepare and commit through Services |
| [Client](client.md) | Requester contract, pricing, result validation and local check |
| [Recovery](recovery.md) | Resuming unfinished reads after a restart |
| [Wire](wire.md) | Peer Protocol requester intent with the exact fixed ceiling |

Startup for a publisher: open the durable feed (`FeedStore::open`), build the `Client` and the `FeedProvider`, register both with the Services registry, open the coordinator and recover it, and only then publish the Board
offering. The reader registers the `Client` alone.
