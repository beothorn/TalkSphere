# Local publisher

`Publisher` is the administrative publication path; it is not a peer operation and costs nothing. `publish(draft)` draws a random 32-byte message ID, uses the draft's time or the clock, builds and signs the message with the
node's identity key and adds it durably before returning it. `import(message)` adds an already signed message after reader-equivalent verification, and `withdraw(id)` stops serving one. Errors: `Invalid` or `Limit` for a rule
or limit, `Unavailable` for missing randomness, time or signing key, `Storage` for a failed write; no error exposes a partial message.
