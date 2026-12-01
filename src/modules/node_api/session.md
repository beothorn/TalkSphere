# Node API sessions

`Server::new(ports, limits, clients, budgets, blob_root, request_timeout)` holds what every session of one listener
shares. `serve(reader, writer)` runs one session over a connection's two halves until the client leaves or the session
must close:

- the first request must be `session.open` with version 1 and a token of a client in `clients`; otherwise the client gets
  `unsupported_version` or `not_authorized` and the session closes, and failed openings slow down;
- afterwards each request runs concurrently, at most `in_flight` at once (`resource_limit` beyond), and gets exactly one
  terminal response, possibly out of order;
- a framing failure, an invalid envelope or a duplicate active ID closes the session, after which nothing more is
  written;
- at the end every running request is cancelled and awaited, the session's connections are closed and its blobs deleted.

`Session` is one open session: its `client`, `blobs` and `connections` (each a `Connection` with key, peer, address and
port). `send(line)` writes one line; `cancel(id)` asks an active request to cancel. `lock(mutex)` locks even after a panic.
