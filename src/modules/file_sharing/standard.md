# File Sharing standard catalogue

`Catalogue.new(limits)` loads the pinned CR2SE section 16 definition of `cr2se.public-file-sharing` version 1 under local
document limits, installing nothing. `definition(offering)` returns it with the offering's own `id` and `description`.
`validate(definition)` accepts a peer definition only when input, output and check schemas mean the same as the pinned
ones, recursively including array items; prose and added optional fields are compatible.
