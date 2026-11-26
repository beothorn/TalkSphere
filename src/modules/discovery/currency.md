# Discovery currency and latest records

A `Window` holds a maximum clock skew and a maximum record lifetime, in seconds: an offering's, or a requester's own
stricter ones.

`window.isCurrent(record, now)` is true exactly when `issuedAt <= now + skew`, `expiresAt > now` and
`expiresAt - issuedAt <= lifetime`. An overflowing `now + skew` makes the record not current.

`latest(records, window, now)` returns, for every supersession key, the current records at the greatest
`(sequence, issuedAt)`. Records tied at that version with different IDs are all returned, ordered by record ID,
because the tie is an equivocation the reader must see. Records that are not current are ignored, and the same record ID
counts once.
