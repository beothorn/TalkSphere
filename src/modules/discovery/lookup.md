# Discovery iterative lookup

`run(target, bootstrap, limits, window, now, hop)` performs a requester-controlled lookup for an identity, a share or a
trust subject.

- The frontier starts from the bootstrap candidates and is ordered by XOR distance from the target's discovery key; the
  closest unqueried candidate is always queried next, and every identity is queried at most once.
- Each query is one paid invocation made by the `hop` with a spending bound equal to the credits left in the budget. The
  hop connects, authenticates the identity, reads its Board and invokes under its offering; any failure skips the
  candidate.
- An answer is used only when it passes the local check. Its verified records are collected (once each) and its candidate
  indexers join the frontier, at most `perSource` from one answer and `frontier` in total.
- It stops with Enough (at least `enough` records), Exhausted (no candidate left), Queries or Credits (budget spent).
- The outcome lists the verified records, every visit (answered, rejected after payment, or failed) and the credits spent.

Defaults: 8 queries, 64 credits, a frontier of 32, 8 referrals per source, stop at the first record, 16 records and 16
candidates per query. An empty outcome only describes the indexers that were asked.
