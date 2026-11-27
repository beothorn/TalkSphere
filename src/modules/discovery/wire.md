# Discovery remote

`Remote.new(terms, selection, cache)` holds one indexer's selected Discovery offering.

- `invoke(request)` returns an endpoint plan and its exact price, computed by the requester from the offering. The plan's
  spending ceiling and consent are both exactly that price, so a higher quote is refused before anything is reserved.
  Invalid for limits or a batch outside the offering.
- `check(indexId, recordId)` returns the plan of the included retention check, bounded at zero credits.

A lost reply is an unknown outcome; nothing is retried.
