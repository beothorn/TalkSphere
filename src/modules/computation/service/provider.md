# Computation provider

`Admission` is the provider's policy:

- `trusted(identity)`: whether that requester may run code here at all;
- `per_identity` and `node_wide`: how many computations may run at once for one requester and on the node;
- `source_bytes`: the largest source this node accepts, whatever the offering says;
- `memory_bytes`: the address-space limit of each worker.

`ComputationProvider::new(identity, executor, journal, entropy, admission, budget, maximum_bytes)` binds the provider
identity, the worker executor, the journal and the policy to the Services value bounds. It fails `Invalid` for any zero
bound or capacity.

As a Services provider:

- **Assessment** refuses before acceptance, without a charge: a wanted or foreign offering (`Denied`), an input the
  offering or this node cannot run (`Unsupported`, `Invalid` or `Limit`), an untrusted requester or full capacity
  (`Limit`).
- **Execution** checks trust and capacity again, journals `Started`, runs the worker exactly once and stages the
  completion record. A worker failure is an uncharged failure (`Unavailable`). An attempt already started is never
  started again (`Unknown`).
- **Prepare, commit, abort and status** follow the journal. A lost reply is answered with the committed record.
- **Evidence** is `Unsupported`: there is no remote check.

`recover()` runs once at startup: every attempt that started without a record is marked aborted and never run again. It
returns how many there were.
