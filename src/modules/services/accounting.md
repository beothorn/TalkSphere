# Accounting participant adapter

Accounting is the narrow Services port for original-key reserve, exact-effect
prepare, recorded commit/abort, durable status and authoritative recovery. Calls
preserve deadline/cancellation and return typed failures including Unknown.
Handlers never receive this port. Composition owns its authority.

Ledger.new retains the real Ledger participant, a separately issued Ledger
Coordinate grant and explicit requester/third-party acceptance policy. It never
creates an administrative grant or accesses Ledger private state. Operation keys
preserve requester/connection/stream bytes across independent contracts.

Opaque Ledger preparation tokens are recovered via exact idempotent reserve and
prepare calls using the retained key, terms, price and effect. No private token
fields are forged or serialized. Commit/abort require the coordinator's original
durable decision; callers must not infer abort from timeout. Structured Ledger
errors map one-for-one, preserving insufficient funds and commitment uncertainty.

The payment ports independently observe Ledger payment state, describe a bounded
original transfer/query action, apply receiver-bound original-issuer Receipt and
record issuer refusal/uncertainty. Missing capabilities fail Unsupported. The real
adapter delegates every check to Ledger, preserving exact gross/net/fee and issuer,
owner, recipient and transfer bindings. No port opens sockets, signs transfers,
refunds service work or changes trust.

`forget(context, key)` drops the settled Ledger binding of a released operation and retires its key, so it cannot be
reserved again. An absent binding, or a third-party payment the Ledger keeps as its replay guard, is not an error; a
binding that still holds capacity is `Conflict`.
