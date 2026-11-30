# Journal

One durable entry per operation key: Prepared(result, token), Committed(result) or Aborted, replaced atomically; the oldest
finished entry is evicted when full, prepared entries never; damaged entries fail at opening.

- `put(key, entry)` stores an entry; `putFrom(key, entry, source)` also records `source`, the request its result can be
  produced from again. A prepared entry keeps its whole result as raw bytes. A committed entry with a source keeps only
  the source and the result's SHA-256.
- `openWith(dir, limit, regenerate)` produces such results again after a restart and keeps them only when they have the
  recorded hash; otherwise the entry keeps only its committed outcome, with no result. `open(dir, limit)` regenerates
  nothing.
