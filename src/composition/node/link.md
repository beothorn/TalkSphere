# Node command link

The node loop alone owns Transport and the Peer Protocol bridge. Control workers reach it only
through a `Link`: a command queue plus a wake signal.

- `Link::new(signal)` returns the worker handle and the receiver the loop drains.
- `connect(peer, address, timeout)` returns a live authenticated session to the pinned peer,
  asking the loop to connect when none exists. It fails promptly when the node is stopping or the
  peer does not authenticate within the timeout.
- `connect_to(address, expected, timeout)` connects for a local client: pinned to `expected` when given, otherwise
  accepting whichever identity authenticates, and returns that peer with its session.
- `close(connection)` asks the loop to drain a connection; `ping(connection, timeout)` sends a ping and reports
  whether that ping's own pong arrived. The loop calls `ping_sent` and `ping_finished` to match them.
- `open(connection, factory, timeout)` asks the loop to open one locally authorized exchange.
  Only the admitted stream (or a refusal) returns here; the exchange outcome arrives on the plan's own channel.
- `cancel(stream)` asks the loop to send Transport CANCEL (reason Cancelled) for a stream `open` returned. The
  exchange still reports its completion on its channel; work the peer already accepted is not undone.
- `retain_cache` keeps the direct Board and definition cache fetched for a peer's session;
  `forget` drops a session so the next request reconnects; `closed` (loop only) drops the sessions
  of a closed connection.

Every wait has a deadline, so a lost reply can never hang the node. A session is a connection this
node opened; incoming connections are served by the provider handler, not through the link.

`connect(peer, address, timeout)` returns the peer's existing session, else its newest live authenticated connection
(an outbound-only client is reached over the connection it opened), else connects to `address` when one is given; with
neither it fails immediately.
