# Node API client budgets

An `Allowance` is a client's total `spending` and its `per_request` cap. `Settled` is how a request ended: `Charged(price)`,
`Nothing` (refused or cancelled) or `Unknown` (the whole maximum counts).

- `Budgets::volatile(allowances)` keeps spent totals in memory; `Budgets::open(path, allowances)` keeps them in a file
  and fails `internal_error` for an unreadable one.
- `reserve(client, maximum)`: holds `maximum` for one request; `resource_limit` when it exceeds the cap or what is left.
  A client without an allowance may spend nothing; a zero maximum always passes.
- `settle(client, maximum, settled)`: releases the hold and adds what was spent.
- `spent(client)`: the client's spent total.
