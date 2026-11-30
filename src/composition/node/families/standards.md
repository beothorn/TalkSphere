# Family standards

- `Recognized(catalogues)`: a Services standards catalogue that accepts a definition
  when any member accepts it, and otherwise fails with the last member's refusal
  (`Unsupported` when it has no members). Each family's pinned catalogue refuses every
  other family's definition, so at most one member accepts.
- `Catalogues::new()`: loads the pinned Storage, Messaging, Hosted Publications, Page,
  Public Feeds, Discovery, Public File Sharing and Computation catalogues; fails only on a build defect, naming the catalogue.
- `Catalogues::recognized()`: the composite of all eight, which a node's Services
  registry validates definitions with.
- `Catalogues::definition(section, issuer)`: the standard definition of a configured
  family's offering issued by `issuer`; fails naming the family when the Board or the
  family's catalogue refuses the offering.
