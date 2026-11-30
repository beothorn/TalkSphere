# Computation journal

One entry per accepted operation key:

- `Started`: the worker was about to start and no record exists yet;
- `Prepared(record, token)`: the encoded completion record is staged and only `token` commits it;
- `Committed(record)`: the operation was charged for this record;
- `Aborted`: the attempt ended without a charge.

`Journal::volatile(limit)` keeps entries in memory; `Journal::open(dir, limit)` keeps one file per entry in `dir` and
fails `Storage` for an unreadable entry. Both hold at most `limit` entries.

- `get(key)` returns an entry.
- `put(key, entry)` durably replaces an entry. When full, the oldest committed or aborted entry is evicted; with none it
  fails `Limit`. A failed write fails `Storage` and changes nothing.
- `replace(key, expected, entry)` does the same only while the entry is still `expected`, and says whether it did.
- `started()` lists the operations that started without a record.
- `fail_writes(fail)` makes the writes of a volatile journal fail, for tests.
