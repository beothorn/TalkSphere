# Discovery participant

- `recover()` admits new work and leaves every prepared operation for the Services coordinator to decide.
- `prepare(key, effect)` journals the effect and returns its token; repeating it with the same effect returns the same
  token. Unavailable before recovery; Conflict for a different effect or a finished key; Limit when a batch no longer fits.
- `commitAt(key, token, at)` applies the effect once at decision time `at`: a batch is stored through the indexer (a
  batch already written is recognized), a query changes nothing. Committing again returns the same result, rebuilt from the
  journal rather than from live state. NotAvailable for an unknown key or wrong token; Conflict after an abort.
- `abort(key, token)` releases a prepared effect; Conflict after a commit.
- `status(key)` is Absent, Prepared(token), Committed or Aborted.
