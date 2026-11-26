# Messaging in a node

`install(section, inputs, release_grant, registry, context)` installs Messaging:

- the **requester client** on every node, so it can buy from any Messaging provider;
- the **provider**, only when `section` (the `messaging` section of `node.json`) is
  present: the placement store and journal under `messaging/` in the node root, the
  participant recovered against Services decisions, release credits issued once per
  removal through the node Ledger (`release_grant`, a Coordinate grant), release amounts
  from peer policy, per-sender and per-recipient pending limits from the section's
  capacity, and receipts signed by the node authority.

`Inputs` holds the directory, node authority, Ledger, peer policy, pinned catalogue, the
requester's own placement record and the value budget.

The client prices quotes from placement sizes it knows: this node's own placements come
from its store, placements bought elsewhere from the requester's record. `NoPlacements`
is a record that knows nothing and refuses every lookup, used until the client catalog
records placements.

`Installed` exposes the provider adapter and placement store (both absent without a
provider). `Installed::resume(coordinator, context)` resumes unfinished provider operations
after the Services coordinator opens and before the Board publishes; it does nothing
without a provider.

Errors name the failing stage (terms, definition, store, journal, recovery, registration)
and stop startup; nothing is published.
