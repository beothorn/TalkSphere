# Computation input

`Input` holds the runtime `pair`, the UTF-8 `source` and the requested `limit_ms`. Its wire value has the fields
`language`, `languageVersion`, `source` and `maxExecutionMilliseconds`; unknown extension fields are ignored.

`parse(value)` fails `Invalid` for a missing or mistyped field, a malformed language identifier or an empty version.

`check(terms, installed, local_source_bytes)` returns the maximum price, or fails before anything runs:
`Unsupported` when the pair is not advertised or not installed, `Limit` when the source exceeds the offering's or the
local bound, and `Invalid` when the limit is outside the offering's range.

`fits(terms)` is the requester's half of that check: the pair must be advertised, the source within the offering's bound
and the limit within its range; it returns the maximum price.
