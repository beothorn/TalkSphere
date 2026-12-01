# Node API in a node

`start(layout, started)` starts the Node API when `node.json` has a `nodeApi` section and returns the running
[listener](listener.md), or nothing without the section. It first deletes blobs a crash left behind, then opens the
client spending record and serves sessions over the node's real [ports](ports.md). It fails, stopping the node, when the
spending record is unreadable or the address cannot be bound.

`clients_path(root)` is the client list of a node root (`api/clients.json`), shared with `node-api-token`.
