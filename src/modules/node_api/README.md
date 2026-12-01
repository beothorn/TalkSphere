# Node API

Status: **complete** for this proof of concept (roadmap milestone 22, [plan](../../../plans/21_Node_API_module/PLAN.md)).

The standard local interface through which an application (a UI client or an agent) drives its own node, following
[CR2SE Node API](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/node-api/README.md) at [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5). The application opens a
session over loopback TCP with a client token, then exchanges JSON lines:

- it connects to peers and reads their Boards and definitions;
- it invokes, checks and offers services within an explicit spending bound;
- it moves large values through session-owned blobs;
- it uses the Ledger controls and cancels requests.

`node-ctl` remains TalkSphere's own operator interface; the Node API is the optional standard one for applications.

## How it works

- **Framing** (`framing.rs`, `envelope.rs`): one JSON object per LF-terminated line, at most 1 MiB and 32 levels.
  Duplicate members, invalid UTF-8 and invalid envelopes close the session.
- **Sessions** (`session.rs`, `tokens.rs`):
  - only `session.open` with version 1 and a configured client's token opens a session;
  - requests then run concurrently and each gets exactly one response, possibly out of order;
  - when a session ends, its running work is cancelled and its blobs deleted, and committed effects stay.
- **Blobs** (`blobs.rs`, `values.rs`): large inputs are uploaded in 64 KiB chunks and named in arguments as
  `{"$blob": h, "length": n}` or `{"$textBlob": ...}`. Large results come back the same way. Quotas cover all blob
  bytes, and a blob in use cannot be closed.
- **Spending** (`budgets.rs`): each client has a total budget and a per-request cap from `node.json`. A request's
  maximum is reserved before any quote can be accepted. Final prices, and whole maxima for unknown outcomes, are kept
  across restarts.
- **Operations** (`operations.rs`) call the node only through **ports** (`ports.rs`); the node's implementation is in
  `src/composition/node/api/`.

## Readings of the specification

The specification review found no defect, so nothing was reported upstream. Three readings were recorded instead:

1. A request whose `id` is missing, empty or longer than 128 bytes, or that has no `operation`, cannot be answered by
   ID, so the session closes, as for a parse failure (API-03 says only "rejected").
2. A session sees and uses only the connections it opened. Connections the node holds for other reasons are not
   "accessible" to it.
3. The node identity owns the credits it spends, so it would sign third-party transfer orders itself. This node does
   not support third-party payment through the API yet (see below).

Implementation found one gap between this API and TalkSphere's Peer Protocol requester. `ledger.claim.redeem` carries
only the encrypted envelope, while the local requester insisted on knowing the claim ID in advance. The requester now
accepts the issuer's ID when none is given. The API also accepts an optional `claim_id`; when present, the result must
match it.

## Security

- **Loopback only:** the listener binds only `127.0.0.1` or `::1`, and there is no listener without a `nodeApi`
  section. Loopback alone authorizes nothing.
- **Tokens:** a token is 32 random bytes written once to an owner-only file for its client. The node keeps only the
  SHA-256 and compares in constant time. Failed openings slow down (100 ms doubling to 5 s). Tokens never reach logs or
  error messages.
- **Blobs:** blob handles are random and never paths, and blob files live in owner-only directories under the node root.
- **Destinations:** clients cannot reach private network destinations unless the operator allows them.

## Limits of this node

Each limit is answered explicitly, never silently:

- **Third-party credits:** invocations paid with credits from a third-party issuer are `unsupported`.
- **Checks:** `service.check` answers `inconclusive` without buying evidence, because the node keeps no expectations
  for invocations made through the API. This is the specification's rule for missing evidence.
- **Offers:** `service.offer` fulfils only wanted Storage offerings whose largest possible store fits
  `maximum_resource_price`.
- **Definitions:** `service.get` returns definitions only for services this node understands.
- **Cancellation:** cancelling a request whose exchange is already open abandons it (`outcome_unknown` for paid work)
  instead of sending a Transport CANCEL.

## Responsibilities and boundaries

- **Callers:** `src/composition/node/api/` (configuration, listener, real ports) and the `node-api-token` command.
- **Dependencies:** Peer Protocol's value encoding and Base64, the Ledger's envelope size, Services values, and file
  helpers. The node itself is reached only through `Ports`.
- **Why the boundary:** the module holds no socket, key or database of another module, so every protocol rule (framing,
  correlation, blobs, budgets) is tested with fakes over real socket pairs. Composition decides how a connection,
  invocation or Ledger call is made.

## Build, run and test

```sh
cargo test --locked --lib node_api
cargo test --locked --test node_api_process
cargo build --locked --examples
docs/node-api/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere" "$PWD/target/debug/examples/node_api_client"
```

See `talksphere help node-api`, the [walkthrough](../../../docs/node-api/WALKTHROUGH.md) and the
[acceptance evidence](ACCEPTANCE.md).
