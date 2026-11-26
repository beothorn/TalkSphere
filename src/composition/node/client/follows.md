# Client subscriptions and merged feed view

Followed publishers in `client/feeds/follows.json` (at most 64) and each publisher's
verified posts in `client/feeds/posts/<publisher hex>.json` (at most 256, newest kept).

- `Follow`: the `publisher`, its `direct` feed contact when it serves one, the `hosts`
  holding its posts (at most 8) and one `Cursor` per source read: the source identity and
  the exclusive position after the last post read (`(sequence, publicationId)` at a
  host, `(publishedAt, messageId)` for the direct feed).
- `Seen`: the exact canonical message bytes of a verified post and when this node first
  saw them.
- `Follows::open(dir, owner)`, `list()`, `get(publisher)`.
- `follow(publisher, direct, hosts)`: adds a subscription or sources to one, keeping
  cursors; fails `Full` beyond the bounds.
- `unfollow(publisher)`: forgets the subscription and its posts.
- `record(publisher, seen, cursor)`: stores new verified bytes once and moves that
  source's cursor, durably; refuses an unfollowed publisher (`Corrupt`).
- `view()`: the merged view of every followed publisher under the Public Feeds merge
  rules, newest first, with conflicting byte strings for one message reported apart and
  omitted. Post text and attachments are untrusted and shown inert.
