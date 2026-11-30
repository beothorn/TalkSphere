# Public File Sharing in a node

`cr2se.public-file-sharing` versions 1 and 2, against
[CR2SE 42213c7](https://github.com/beothorn/CR2SE/tree/42213c7764ef7e29c8512741ad25269a9d754a03).

`install(section, inputs, registry, context)` installs:

- a **client** per version on every node, pricing downloads from the verified manifests of its piece store
  (`client/files/`);
- the **host**, only when the `files` section is present: the share store, signed record catalog and journal under `files/`
  in the node root, bounded by the section's `shares` and `bytes` capacity, record lifetime one week within the offering's
  maximum, and the participant recovered deferring to Services. One engine and participant serve a provider per version
  (`public-files` and `public-files-v2`). Each provider bounds the downloads one requester may have in progress by
  `inputs.downloadLimit`; node composition allows one to an identity this node does not trust and the policy's `pending`
  quota to a trusted one. Committed downloads are journaled by request and regenerated from the share after a restart.

`Installed::resume(coordinator, context)` resumes unfinished host operations after the Services coordinator opens and before
the Board publishes. Errors name the failing stage and stop startup; nothing is published.
