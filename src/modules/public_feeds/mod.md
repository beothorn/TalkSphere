# Public Feeds module guide

| Contract | Responsibility |
| --- | --- |
| [Error](error.md) | Typed failures and their Services mapping |
| [Terms](terms.md) | The fixed read price and the six limits of an offering |
| [Message](message.md) | Attachments, message content and canonical bytes |
| [Signing](signing.md) | Signing a message and verifying provenance |
| [Store](store.md) | The publisher's durable, atomic feed |
| [Publisher](publisher.md) | Local publication, import and withdrawal |
| [Selector](selector.md) | Read selectors, exclusive cursors and limits |
| [Page](page.md) | Byte-bounded page selection from one snapshot |
| [Hosted](hosted.md) | Building and opening hosted feed posts (HP-09) |
| [Hosted reader](hosted_reader.md) | Reading hosted feeds from independent hosts under budgets |
| [Merge](merge.md) | Combining verified posts from subscribed publishers |
| [Service](service/mod.md) | The publisher-served `cr2se.open-social-messaging` service |

See the [module README](README.md) for purpose, status and relationships, [REQUIREMENTS.md](REQUIREMENTS.md) for the pinned contracts and [fixtures](fixtures/README.md) for the independent vectors.
