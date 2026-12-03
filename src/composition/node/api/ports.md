# Node API ports in a node

`NodePorts::new(owners, link, allow_private)` implements the Node API ports over a ready node:

- **Connections** go through the node loop, pinned to the expected identity when given. Unspecified and multicast
  destinations are always refused, private ones unless `allow_private`. Closing drains only a connection the API opened
  itself; ping waits for that connection's own pong.
- **Metadata** is read directly from the peer into a cache kept per connection, so an invocation selects exactly the
  Board and definition the client saw. A definition is available only for services this node understands.
- **Invocations** are one Peer Protocol exchange each, bounded by the client's maximum. The committed result is read
  and released. The offering must still be current and issued by the named issuer (`terms_changed` otherwise).
- **Third-party credits:** an invocation paid in another issuer's credits learns the issuer's fee from a declined
  quote, binds a fresh transfer to the invocation and pays the issuer afterwards over a live connection to it; the
  result carries the fee and whether the issuer confirmed payment.
- **Storage stores** are validated and cataloged like `node-ctl store` stores, and their bytes kept as check
  expectations (`with_expectations`). A Storage byte check of such a lease buys the evidence and concludes `pass` or
  `fail`; any other check is `inconclusive` and buys nothing.
- **Ledger controls** map to the balance, transfer (a fee up to `maximum_fee` is accepted), transfer lookup and claim
  redemption exchanges.

Once an exchange is open, silence or cancellation is `outcome_unknown` for paid work. Cancellation sends a Transport
CANCEL for the exchange's stream and waits up to two seconds for its closure; a provider failure that arrives first
is reported as itself, and unpaid work ends `cancelled`.

One limit is answered explicitly: `offer` fulfils only wanted Storage offerings whose largest store fits
`maximum_resource_price`.
