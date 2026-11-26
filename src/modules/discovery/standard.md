# Discovery standard catalogue

`Catalogue.new(limits)` loads the pinned CR2SE section 24 service definition of `cr2se.discovery` version 1 under local
document limits. It installs no provider or requester.

`catalogue.definition(offering)` returns that definition with the offering's own `id` and `description`. It is
Unsupported for another service or version and Limit when those strings exceed the document limits.

`catalogue.validate(definition)` accepts a peer's definition only when its input, output and check schemas mean the
same as the pinned ones: identical field types and optionality, recursively, including array items. Prose may differ
and optional extension fields may be added; a new required field, a changed type or economic members in the
definition are rejected.
