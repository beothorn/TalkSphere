# Computation input

`Input` holds the runtime `pair`, the UTF-8 `source` and the requested `limit_ms`. Its wire value has the fields
`language`, `languageVersion`, `source` and `maxExecutionMilliseconds`; unknown extension fields are ignored.

`parse(value)` fails `Invalid` for a missing or mistyped field, a malformed language identifier or an empty version.

`check(terms, installed, local_source_bytes)` returns the maximum price, or fails before anything runs:
`Unsupported` when the pair is not advertised or not installed, `Limit` when the source exceeds the offering's or the
local bound, and `Invalid` when the limit is outside the offering's range.
