# Host engine

- `quote(request)`: before acceptance, checks limits, locates the share (ShareUnavailable otherwise), and returns the exact
  `manifestBytes` or `downloadBytes` factor and price, or the fixed catalog price; Limit when the manifest exceeds the
  requester's or offering's bound.
- `answer(request)`: the result from verified bytes. A catalog page holds the current positive record of each hosted share
  strictly after the cursor, up to `limit`, with `catalogAt` and `more`.
- `withdraw(share)` stops hosting and returns the newer negative record; `record(share)` returns the current positive one.
