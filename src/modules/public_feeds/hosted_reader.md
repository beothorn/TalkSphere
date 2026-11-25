# Hosted feed reader

A `Host` lists a publisher's `feed-post` stream and returns publications; the reader trusts neither. `read_host(host, publisher, opening, budget)` pages the listing with the exclusive `(sequence, publicationId)` cursor of the last entry, fetches
each entry bounded by the size it states and accepts a post only through `open_post`. It counts omitted entries (`missing`), failed checks (`rejected`), restricted posts the reader cannot open (`unreadable`) and entries skipped for the byte
budget (`skipped`); `complete` says the whole listing was examined. A listing for another publisher, with an entry of another kind, out of order, repeating an entry, ignoring the cursor or claiming more with nothing listed is `Invalid`.
`Budget` bounds list pages, examined entries and fetched bytes. `read_hosts(hosts, ...)` reads every host independently (a failing host does not affect the others), deduplicates by publication ID, orders newest first by
`(sequence, publicationId)` and lists sequences used by two different posts as `sequenceConflicts`; both posts remain, because each is a distinct signed message.
