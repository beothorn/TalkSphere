# Protected hosted placements

A server keeps the content it hosts for others (pending Messaging placements and
pending hosted publications) as sealed replica items at contributing clients, so the
content survives the loss of the server's own copy.

- `Source`: `Messaging` or `Hosted`, named `messaging` and `hostedPublications`.
- `Entry`: one protected placement: its source and placement ID, the ordered replica
  item IDs of its backup's parts, the backup's size and SHA-256, and the placement's
  expiry when it was protected.
- `Index::open(dir)`: the owner-only `protected.json` in the replicas directory, empty
  when absent; a malformed file fails as `Corrupt` and is never silently emptied. At most
  `MAXIMUM_ENTRIES` (512) placements, each in at most `MAXIMUM_PARTS` (16) parts.
  `entries()`, `get(source, placement)`, `put(entry)` (fails `Full` or `Write`) and
  `remove(source, placement)` are atomic file replacements; memory changes only after
  the file did.
- `active(messaging, hosted, now)`: the placements to protect: pending and unexpired.
- `sync(index, book, sealer, stores, maximum_object_bytes, now)` brings protection up to
  date and reports how many placements were protected, released or deferred:
  - an active placement without an entry, or whose expiry changed (a renewal), is
    encoded with its store's backup encoding, split into parts whose sealed size fits
    both the wanted object bound and the 16384-byte profile (41 bytes of each are sealing
    overhead), and protected: the entry is recorded **before** any part is added, so a
    crash can only leave parts missing, which the next pass adds again;
  - a renewed placement's old parts are removed only after the new entry is recorded;
  - an entry whose placement is no longer active is forgotten and its parts removed;
    copies already at clients lapse at their own expiry;
  - a placement that cannot be protected (too many parts, book or index full, a write
    failure) is deferred, logged once per pass, and retried next pass.

The maintenance loop runs `sync` before each replica pass on a node with wanted Storage
terms and a Messaging or hosted store. `node-ctl replicas` lists the protected
placements after the hosted items.

## Restore after local loss

A placement whose store has **no record at all** while its entry is unexpired was lost
(for example the family directory was deleted), not ended, so `sync` keeps its entry.

`restore(index, book, sealer, stores, fetch, now)` rebuilds each lost placement and
reports how many were restored and how many are still unavailable:

- each part comes from its local sealed bytes when they open with the node data key and
  match the part's size and SHA-256; otherwise from `fetch(item)`, which the node fills
  with a paid retrieval from each unexpired holder in turn, bounded by the redundancy
  spending ceiling;
- the reassembled backup must match the entry's size and SHA-256 and decode under the
  family store's rules, and the placement must be unexpired and still absent from its
  store, so newer local state is never replaced and nothing expired comes back;
- the restore charges and releases nothing itself (only the retrievals are paid).

The maintenance pass runs `restore` before `sync`.

**What must survive.** Recovery needs the replicas directory (the book, `protected.json`)
and the data key `replica.key`. A server that loses its whole node root cannot rebuild
hosted content from clients alone; back these up with the node identity. A placement
removed after the last pass but before a loss can come back once, because its removal
record was lost with the store; it still expires on schedule.
