# Client placement catalog

The client's own record of its placements at other nodes, kept in
`client/placements.json` (at most 4096).

- `Placement`: `family` (`Messaging` or `Hosted`), `role` (`Sender`, `Recipient` for a
  discovered message, `Publisher`), `provider` and the `contact` that reached it, the
  provider's `placement` ID, the `item` (message or publication ID, shared by its
  replicas), `peer` (recipient of a sent message, sender of a received one), `size`,
  `acceptedAt`, `expiresAt`, `lastChecked` and `ended`.
- A placement is a redundancy `Agreement`: its holder is the provider; an ended
  placement counts as expired.
- `Catalog::open(path, owner)`, `list()`, `get(family, provider, placement)`,
  `of_item(family, item)` (an item's replicas), `put(placement)` (replaces the same
  placement at the same provider) and `change(family, provider, placement, f)` (fails
  `Corrupt` for an unrecorded placement).
- `Sizes(catalog)`: the Messaging and Hosted Publications requester size port. It
  answers only sizes this node recorded and refuses (`Denied`) anything else, so a quote
  is never priced from a provider's claim.

Commands record a placement from a validated committed result before replying.
