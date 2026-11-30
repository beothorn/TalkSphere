# Computation remote

`Remote::new(terms, selection, cache)` holds one provider's Computation offering, selected from its direct metadata.
`terms()` returns the terms it prices from.

`invoke(input, bound)` plans one invocation and returns the plan with its maximum price: the offering's price at the
requested time limit, reserved before the source is sent and never above the caller's `bound`. It fails before anything
is sent: `Unsupported` for a pair the offering does not advertise, `Invalid` for a limit outside the range, `Limit` for a
source above the offering's bound, and `Insufficient` when the maximum price exceeds `bound`. A lost reply is unknown and
is never retried: running the source again would be another computation with its own price.
