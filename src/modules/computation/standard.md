# Computation standard catalogue

`Catalogue::new(limits)` loads the pinned `cr2se.computation` version 1 definition (CR2SE Computation section 12) under
the given Board document limits. It installs and publishes nothing.

`definition(offering)` returns the pinned definition bound to the offering's own `id` and `description`. It fails
`Unsupported` for another service or version and `Limit` when the id, description or document exceeds the limits.

As a Services standards catalogue, `validate(definition)` accepts a definition only when its input, output and check
schemas mean the same as the pinned ones: the same field types and optionality, with added optional fields allowed. A
definition carrying economics (`price`, `pricing`, `checkPrice`, `info` or `creditIssuer`) is refused.
