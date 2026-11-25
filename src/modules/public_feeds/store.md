# Feed store

`Feed.snapshot()` returns one consistent copy of every available message. `FeedStore` is the publisher's durable feed for one owner identity, with the offering `limits` and a message-count bound.
`insert(message)` verifies the message exactly as a reader does, is a no-op for identical bytes, a `Conflict` for different bytes under an available ID, `Limit` when the feed is full and `Storage` when the durable write
fails; a failed insert leaves nothing visible. `withdraw(id)` stops serving a message by local policy (no tombstone, no retention promise; a missing ID is a no-op). Native stores write one owner-only file per message
(a temporary file, flushed, renamed, directory flushed) and verify every file when opened; a bad file is an error and interrupted temporaries are removed. Files are judged against the profile limits so tightening an offering
never makes an older message unreadable (reads skip messages the offering no longer permits).
