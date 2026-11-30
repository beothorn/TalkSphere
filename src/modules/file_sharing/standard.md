# File Sharing standard catalogue

`Catalogue.new(limits)` loads the pinned definitions of `cr2se.public-file-sharing` version 1 (CR2SE section 16) and
version 2 (section 23.6, which adds the optional `proof` field to download outputs and checks) under local document
limits, installing nothing. `definition(offering)` returns the definition of the offering's version with the offering's
own `id` and `description`; another version is Unsupported. `validate(definition)` accepts a peer definition only when
its input, output and check schemas mean the same as the pinned ones of its version, recursively including array items;
prose and added optional fields are compatible.
