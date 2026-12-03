# Node API check expectations

`Expectations::open(dir)` keeps, in an owner-only directory, the bytes of Storage objects stored through the Node API,
so a later paid byte check of them can conclude. `keep(provider, lease, bytes)` keeps one object, dropping the oldest
beyond `MAXIMUM_KEPT` (256); a failure only makes a later check inconclusive. `byte(provider, lease, offset)` is the kept
byte at `offset`, if any.
