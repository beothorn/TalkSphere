# Discovery requester client

- Prices every operation from the offering and the byte-free projection
  (`{operation: "index", recordCount, recordBytes}` for a batch, the request itself otherwise). There are no provider
  factors.
- Accepts a result only when it passes the local check against the original request at the requester's own clock, or,
  for an index batch, when it matches the submitted records exactly.
- The retention check is included: price zero, one complete evidence response per placement, scoped by the placement
  identifier. The input is `{operation: "index", indexId, recordId}`; lookup and listing checks are local only and never
  callable remotely.
- The requester's private expectation is `{record}`, the bytes it indexed. The outcome passes the exact bytes received in
  time, fails different bytes or a timely `discovery_record_unavailable`, and is otherwise inconclusive.
- A `Placements` port confirms that the requester holds an active placement: the provider answers from its store and a
  requester from its own catalog.
