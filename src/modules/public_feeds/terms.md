# Terms

`Terms.parse(offering)` validates a provided `cr2se.open-social-messaging` version 1 offering: `pricing.model` `cr2se.open-social-messaging.v1`, a positive `pricing.readPrice`, no fixed `price`, no `checkPrice`, the
`cr2se.identity` precondition and six `info` limits (`maximumResults` and the four byte limits at least 1, `maximumAttachmentsPerMessage` at least 0). `maximumMessageBytes` must not exceed `maximumResponseBytes`.
This profile also refuses `maximumResults` above 64, `maximumMessageBytes` above 16384 and `maximumResponseBytes` above 32768 (`Limit`). The credit issuer may be any identity. `Limits.profile()` gives the local safe
limits used for content whose offering is unknown.
