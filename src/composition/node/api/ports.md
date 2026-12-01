# Node API ports in a node

`NodePorts::new(owners, link, allow_private)` implements the Node API ports over a ready node:

- **Connections** go through the node loop, pinned to the expected identity when given. Unspecified and multicast
  destinations are always refused, private ones unless `allow_private`. Closing drains only a connection the API opened
  itself; ping waits for that connection's own pong.
- **Metadata** is read directly from the peer into a cache kept per connection, so an invocation selects exactly the
  Board and definition the client saw. A definition is available only for services this node understands.
- **Invocations** are one Peer Protocol exchange each, bounded by the client's maximum. The committed result is read
  and released. The offering must still be current and issued by the named issuer (`terms_changed` otherwise).
- **Ledger controls** map to the balance, transfer (a fee up to `maximum_fee` is accepted), transfer lookup and claim
  redemption exchanges.

Once an exchange is open, silence or cancellation is `outcome_unknown` for paid work. Limits, each refused or answered
explicitly:

- invocations paid with third-party credits are `unsupported`;
- `check` is `inconclusive` without buying evidence;
- `offer` fulfils only wanted Storage offerings whose largest store fits `maximum_resource_price`;
- cancellation abandons an open exchange instead of sending a Transport CANCEL.
