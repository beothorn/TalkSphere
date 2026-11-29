# Journal

One durable entry per operation key: Prepared(result, token), Committed(result) or Aborted, replaced atomically; the oldest
finished entry is evicted when full, prepared entries never; damaged entries fail at opening.
