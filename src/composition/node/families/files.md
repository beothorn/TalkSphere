# Public File Sharing in a node

`cr2se.public-file-sharing` version 1, against
[CR2SE cbe4e31](https://github.com/beothorn/CR2SE/tree/cbe4e31056b98311f0e2b05075057038373a9062).

`install(section, inputs, registry, context)` installs:

- the **client** on every node, pricing downloads from the verified manifests of its piece store (`client/files/`);
- the **host**, only when the `files` section is present: the share store, signed record catalog and journal under `files/`
  in the node root, bounded by the section's `shares` and `bytes` capacity, record lifetime one week within the offering's
  maximum, and the participant recovered deferring to Services.

`Installed::resume(coordinator, context)` resumes unfinished host operations after the Services coordinator opens and before
the Board publishes. Errors name the failing stage and stop startup; nothing is published.
