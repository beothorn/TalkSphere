# Node offerings

`prepare(local, terms, wanted, catalogues, families, encryption)` builds every offering the
node publishes, all issued by the local identity, and publishes `encryption` (the node's
`identityEncryption` credential) beside them when given:

- the provided Storage offering (`storage-standard`, `cr2se.storage` version 1) from the
  configured pricing, check price and maxima, when `terms` is present;
- the wanted Storage offering (`storage-wanted`) when peer policy asks for contributions;
- one offering per configured optional family (`messaging-standard`,
  `hosted-publication-standard`, `page`, `open-social-feed`), in that order, from its
  [family section](families/config.md).

The Board parser, the Storage terms parser and each family's pinned catalogue validate
them, so unrepresentable prices, zero denominators or inconsistent maxima are refused
before anything is published; error messages name the failing stage or family, not the
values. The result holds the Board document, the Storage definition and its bytes, the
wanted definition bytes when published, and `family_definitions`: the offering
identifier and definition bytes of each configured family.

With no Storage terms (a requester-only node) the Storage offering is not advertised, but
the default Storage definition is still produced because the requester client needs it to
validate quotes and results.
