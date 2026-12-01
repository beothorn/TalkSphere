# Node API ports

`Ports` is everything the API asks of its node. Each call gets a `Call` with a cancellation flag (`is_cancelled()`) and a
deadline. Connections are named by the port's own `key`.

- `open(endpoint, expected, call)` connects to an `Endpoint` (address and port), requiring the `expected` identity when
  given, and returns `Opened` (key and authenticated peer); `close(key)`, `connected(key)` and `ping(key, call)`.
- `board(key, call)` and `definition(key, offering, call)`: lossless JSON.
- `invoke(key, selection, input, maximum, call)`: runs a `Selection` (offering, service, version, issuer) with a Services
  value input, spending at most `maximum`, and returns `Invoked`: the output, the final price and, for third-party
  credits, a `ThirdParty` fee and settlement flag.
- `check(key, selection, arguments, maximum, call)` returns `Checked`: the locally computed result and the price.
- `offer(key, offer, call)` fulfils a wanted offering with an installed provider, within `maximum_resource_price`.
- `balance`, `transfer` (a signed `Transfer`), `transfer_get` (owner and 16-byte ID) and `redeem` (an envelope and an
  optional expected claim ID, returning `Redeemed`).

Ports return `outcome_unknown` when an effect may have committed and never repeat work.
