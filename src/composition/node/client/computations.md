# Kept computations

The computations this node bought, kept so the requester can check them later (CR2SE Computation section 11: the
requester, not the provider, retains the input and the record).

- `Kept`: the `operation` identifier (32 lowercase hex characters), the `provider`, the exact `input`, the validated
  `record` and `result_bytes`, the provider's result bound that a local check applies too.
- `Computations::open(dir, owner)`: opens `computations.json` in `dir` for `owner`; fails like any durable client
  catalog for a file of another owner or a malformed one.
- `keep(kept)`: keeps a computation, replacing one with the same operation and evicting the oldest when
  `MAXIMUM_KEPT` (32) are kept.
- `get(operation)`: the kept computation, if any.
- `work_dir()`: the owner-only directory local check workers run in (`dir/work`).
- `valid_operation(text)`: whether `text` is a well-formed operation identifier.

Sources, results and diagnostics are stored and printed as text and never interpreted.
