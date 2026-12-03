# Third-party payment

`Payments { owners }` pays and confirms work paid in a third-party issuer's credits. Every method takes an `Exchange`:
the caller's way to run one Peer Protocol exchange with a peer, returning its reply or a `PaymentError` (`Unavailable`,
`Refused`, `Unknown` when a sent request's answer was lost, `Local`).

- `issuer_fee(exchange, issuer, provider, amount)`: the issuer's exact fee, from a transfer quote that is declined.
- `binding(fee)`: a fresh transfer ID with that fee, the payment bound to one invocation.
- `pay(exchange, issuer, key, provider)`: after the invocation `key` committed, signs and submits the transfer of
  `finalPrice + fee` to the issuer, confirms it from the issuer's own result, and returns the settlement state.
- `resolve(exchange)`: as a provider, queries the issuer of every unresolved payment owed to this node and confirms it
  from the issuer's answer; returns how many were settled.
- `state(key)`: `settled`, `unsettled`, `unknown` or `pending`.

A refusal, a changed fee or a lost answer leaves the payment unsettled or unknown; the work is never repeated.
