# Compaction

Releasing finished operation records, so a coordinator that has served many invocations keeps admitting new ones.

- `release(context, key)`: with Coordinate authority, removes the finished record of `key` once its result has been
  consumed, together with its Ledger binding, and retires the key. The result is `true` when the record was removed and
  `false` when nothing was removed: the key is unknown or already released, or the record is one the coordinator keeps.
  An unfinished record (anything before committed or aborted) is `Conflict`. Authority, accounting, storage and
  uncertain-journal failures leave the record in place.
- Records that are kept:
  - check records, because their history counts included-check allowances;
  - Messaging and Hosted Publications records that the family replays by their original key (recovery and removal);
  - everything that is not yet committed or aborted.
- Callers: the requester releases a record right after reading its committed result. The provider releases it once the
  result has been copied into the sender, because generic invocations have no cross-connection replay.
- When admission finds the record set full, it first removes every aborted record that is not kept, then admits the new
  work. An aborted record holds nothing and has no result to read.
- A released key is refused at admission with `Conflict`. Released keys are kept oldest first and bounded by the
  operations limit.
- The durable image is version 2 while no key is retired and version 3 (records plus retired keys) afterwards, so existing
  journals stay valid.
