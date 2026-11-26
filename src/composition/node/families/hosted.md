# Hosted Publications in a node

Hosted Publications version 1 (`cr2se.hosted-publication`), accepted upstream in
[CR2SE 3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584).

`install(section, inputs, release_grant, registry, context)` installs:

- the **client** on every node, so it can publish at and read from any host;
- the **host**, only when `section` (the `hostedPublications` section of `node.json`)
  is present: the placement store and journal under `hostedPublications/` in the node
  root, release credits issued once per removal through the node Ledger
  (`release_grant`, a Coordinate grant) with amounts from peer policy, at most
  `perPublisher` active placements per publisher, and the participant recovered against
  Services decisions.

`Inputs` holds the directory, node identity, Ledger, peer policy, pinned catalogue, the
publisher's own placement record and the value budget. The client prices quotes from
content sizes it knows: the host's own placements from its store, placements stored
elsewhere from the publisher's record. `NoPlacements` knows nothing and refuses every
lookup, until the client catalog records placements.

`Installed` exposes the host adapter and store (both absent without a host).
`Installed::resume(coordinator, context)` resumes unfinished host operations after the
Services coordinator opens and before the Board publishes; it does nothing without a host.
Errors name the failing stage and stop startup; nothing is published.
