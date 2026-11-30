# Host engine

One engine serves the offerings of both service versions; each request is judged under the terms of the offering it came
through.

- `quote(request)` and `quoteFor(terms, request)`: before acceptance, check limits, locate the share
  (`ShareUnavailable` when it is not hosted or its manifest has another version than `terms`), and return the exact
  `manifestBytes` or `downloadBytes` factor and price, or the fixed catalog price; `Limit` when the manifest exceeds the
  requester's or offering's bound.
- `answer(request)` and `answerFor(terms, request)`: the result from verified bytes. A version 2 download also carries the
  range proof of its pieces. A catalog page holds the current positive record of each hosted share of that version
  strictly after the cursor, up to `limit`, with `catalogAt` and `more`.
- `withdraw(share)` stops hosting and returns the newer negative record; `record(share)` returns the current positive one.
