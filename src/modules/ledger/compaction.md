# Compaction

Removal of settled operation bindings, so a ledger that has served many operations keeps admitting new ones.

- `forget(context, key)`: with Coordinate authority, removes the binding that `reserve` made for `key` once it is settled
  (aborted, or committed with its payment confirmed), and retires the key. The result says what happened:
  - `Removed`: the binding is gone and the key is retired;
  - `Absent`: there was no binding (never reserved, or already removed), and nothing changed;
  - `Kept`: the binding is a third-party payment, kept as the guard against paying the same transfer twice, and nothing
    changed.
  A binding that still holds capacity (reserved, prepared, or committed with its payment unconfirmed) is `Conflict`.
  Authority, `Storage` and `Unknown` behave as for every Ledger commit.
- A retired key is refused by `reserve` with `Conflict`, also after reopening, and `status` reports it as absent.
- Retired keys are kept oldest first, bounded by the operations limit; the oldest is dropped when the list is full. Keys
  name unique connection instances, so a dropped key cannot come back.
- Balances, trust, transfer replay records, consumed claims and early-release records are never compacted.
- Retired keys appear in the persisted state only when present, so images written before compaction existed stay valid.
