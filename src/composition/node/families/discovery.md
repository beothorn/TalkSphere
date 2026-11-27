# Discovery in a node

Discovery version 1 (`cr2se.discovery`), against
[CR2SE 554246b](https://github.com/beothorn/CR2SE/tree/554246ba529f6f25e5a7d18350715f1d4d1ae69b).

`install(section, inputs, registry, context)` installs:

- the **client** on every node, so it can index at and look up from any indexer;
- the **indexer**, only when `section` (the `discovery` section of `node.json`) is present: the placement store and
  journal under `discovery/` in the node root, bounded by the section's `placements`, `bytes`, `perRequester`,
  `perSigner`, `perKey` and `records` capacity, and the participant recovered deferring to Services. The indexer
  believes itself to offer Discovery, so its own published address record is returned as a candidate.

`Inputs` holds the directory, node identity, pinned catalogue, the client Discovery catalog and the value budget. A
retention check names a placement that must be held: this node's own placements are judged by its store, placements
indexed elsewhere by the [client catalog](../client/discovery.md). `Installed::resume(coordinator, context)` resumes
unfinished indexer operations after the Services coordinator opens and before the Board publishes. Errors name the
failing stage and stop startup; nothing is published.

An indexer also records every authenticated connection as an observation for `listIdentities`, and believes a peer
offers Discovery once it validated that peer's Discovery offering (through `fetch` or a Discovery command).
