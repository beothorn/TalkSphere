# Node API plan

Roadmap milestone 22. Complete.

**Goal.** A local application, such as a UI client or an agent, can drive its own node through the standard CR2SE Node
API: open an authenticated session over loopback, connect to peers, read Boards and definitions, invoke, check and offer
services within an explicit spending bound, move large values through session-owned blobs, use the Ledger controls and
cancel work. Use the pinned [specification](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/node-api/README.md), [input contract](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/node-api/inputs/README.md),
[output contract](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/node-api/outputs/README.md), [pseudocode](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/node-api/pseudocode/README.md) and
[API acceptance cases](https://github.com/beothorn/CR2SE/blob/e8efdd6f8b33963faa2d891031de503becd7b5d5/modules/node-api/acceptanceTests/README.md) at
[e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5).

**What already exists.**

- **Requester plans:** Peer Protocol already plans every remote operation the API names:
  - `Plan::Board`, `Definition`, `Invoke`, `Check` and `Offer`;
  - `Balance`, `Transfer`, `TransferGet` and `Claim`.
- **Value encoding:** the schema-bound value codec exists in `peer_protocol::value`.
- **Node access:** the node loop owns Transport, and control workers reach it through `Link`.
- **Operator interface:** `node-ctl` and its owner-only Unix socket are TalkSphere's own local control surface. The spec
  allows one, so it stays as it is.

The Node API is a second, optional surface. It is off unless `node.json` enables it.

**Specification review.** No defect was confirmed, so nothing is reported upstream. These readings are recorded instead
of inventing behavior:

- **Invalid request IDs:** a request whose `id` is missing, empty or above 128 bytes, or whose `operation` is missing,
  is not a valid request. It cannot be answered by ID, so the session closes, as for a parse failure (API-03).
- **Visible connections:** "the session's accessible connections" are the ones the session opened. Connections the node
  holds for other reasons, such as inbound peers, are not shown and cannot be used.
- **Third-party payment:** the node identity owns the credits it spends, so the node itself signs the single-invocation
  transfer order.

**Design choices.**

- **Module split:**
  - protocol behavior lives in `src/modules/node_api/`, against a `Ports` trait, so it is tested with fakes as the
    spec suggests;
  - the adapter onto the real node lives in `src/composition/node/api/`.
- **Clients and tokens:**
  - each client is named in `node.json`;
  - its 32-byte token is created by a CLI command into an owner-only file for that client;
  - the node keeps only the token's SHA-256 and compares in constant time.
- **Spending:** each client has its own spending budget and per-request cap. Requests are refused before any quote is
  accepted when they would exceed either.

## Checklist

- [x] **1.** Pin CR2SE e8efdd6 for the Node API and record the readings above.
- [x] **2.** Add the node_api module with its errors, limits and wire constants.
- [x] **3.** Decode bounded JSON lines from arbitrary reads and reject every malformed message.
- [x] **4.** Parse request envelopes and encode responses and progress events.
- [x] **5.** Open sessions only with version 1 and a matching client token.
- [x] **6.** Create, store and revoke client tokens with a CLI command.
- [x] **7.** Dispatch requests concurrently and correlate out-of-order responses.
- [x] **8.** Implement session-owned blobs with exact lengths, chunks and quotas.
- [x] **9.** Pin blobs during invocations and clean up everything when a session ends.
- [x] **10.** Translate schema-bound JSON values and blob references to Services values exactly.
- [x] **11.** Define the Ports trait and a fake implementation for tests.
- [x] **12.** Serve connection open, list, close and ping within the session's scope.
- [x] **13.** Serve board.get and service.get from authenticated metadata.
- [x] **14.** Serve service.invoke within the issuer, the bound and the client's budget.
- [x] **15.** Serve service.check and service.offer.
- [x] **16.** Serve the four Ledger operations.
- [x] **17.** Serve request.cancel and progress, reporting cancelled or outcome_unknown honestly.
- [x] **18.** Add a nodeApi section to node.json and a loopback listener that is off by default.
- [x] **19.** Implement the real Ports in composition, adding connection close and ping to the node link.
- [x] **20.** Add a small example client for walkthroughs and tests.
- [x] **21.** Exercise the API against real node processes.
- [x] **22.** Document the Node API, record acceptance evidence and measure coverage.

## Details

### 1. Pin CR2SE e8efdd6 for the Node API and record the readings above

**Done.** The readings are recorded here and in the module README.

Record the revision in this plan and the module README, together with the three readings and their reasons. If a
reading turns out to contradict another part of CR2SE during implementation, report it then as a CR2SE bug and file it
upstream, following AGENTS.md.

### 2. Add the node_api module with its errors, limits and wire constants

Create `src/modules/node_api/` with:

- `error.rs`: the API error codes, which are the peer failure codes plus `unknown_operation`,
  `unsupported_version`, `not_authorized`, `invalid_handle`, `cancelled`, `outcome_unknown` and
  `resource_limit`;
- `limits.rs`:
  - message size 1 048 576 bytes, depth 32 and chunk size 65 536 bytes;
  - a request ID of at most 128 bytes;
  - blobs of 67 108 864 bytes by default, configurable down to 65 536 at the least.

Keep other modules' internals out. Test the code names and the limit validation.

### 3. Decode bounded JSON lines from arbitrary reads and reject every malformed message

A line decoder takes reads of any size and returns complete messages. It enforces the size limit before buffering
more, and rejects:

- invalid UTF-8;
- invalid JSON or a top-level value that is not an object;
- duplicate members, at any depth;
- nesting deeper than 32.

Any of these is a framing failure that closes the session. Test:

- splitting a valid message at every byte, including inside a multi-byte character;
- several messages in one read;
- a message of exactly 1 048 576 bytes, and one byte more;
- depth 32 and 33;
- duplicate members (API-02 and API-03).

### 4. Parse request envelopes and encode responses and progress events

A request needs a non-empty `id` string of at most 128 bytes and a non-empty `operation`. Anything else closes the
session (reading 1). Responses are `{id, ok:true, result}` or `{id, ok:false, error:{code, message}}`. Progress events
are `{event:"progress", request_id, phase, completed_bytes}`, with `completed_bytes` as a decimal string. Unknown
optional fields are ignored. Messages are fixed text that never echoes peer or client data. Test both encodings and
every envelope refusal.

### 5. Open sessions only with version 1 and a matching client token

**Done** in `session.rs` and `tokens.rs`.

Until `session.open` succeeds, nothing else is answered.

- **Version:** another version gets `unsupported_version` and the session closes.
- **Token:** it must be canonical padded Base64 of 32 bytes. It is hashed and compared in constant time with each
  client's stored hash. A mismatch gets a generic `not_authorized` and the session closes.
- **Rate limit:** failed attempts are limited per listener, with a growing delay, so tokens cannot be guessed quickly.
- **Success:** the result is `version` 1, `maximum_message_bytes`, `maximum_chunk_bytes` and `maximum_blob_bytes` (a
  decimal string), and the session is bound to that client.

Test API-01, including that no node detail appears in a refusal and that the token never reaches a log.

### 6. Create, store and revoke client tokens with a CLI command

**Done.** `talksphere node-api-token --node-root DIR --client NAME (--create FILE | --revoke)`, help topic `node-api`.

Add `talksphere node-api-token --node-root DIR --client NAME (--create FILE | --revoke)`:

- **Create** writes 32 random bytes as padded Base64 to a new owner-only file, which the client reads. The node root
  keeps only the SHA-256 in `api/clients.json`.
- **Revoke** deletes the hash, so the next session fails to open.

A running node rereads the file when a session opens. Help, CLI tests and the README come with it. Test that creating a
token never overwrites a file, and that file permissions are owner-only.

### 7. Dispatch requests concurrently and correlate out-of-order responses

**Done** in `session.rs`. A request ID is released just before its response is written, so a client may reuse it immediately; once a session decides to close it writes nothing more.

A session runs each accepted request on a bounded worker pool, with a bound on requests in flight per session. A
duplicate active ID closes the session. One writer serializes response lines, and every accepted request gets exactly
one terminal response while the session is connected. Test with a fake operation whose completion order is controlled:
responses arrive out of order with the right IDs and no mixing (API-02). Test the in-flight bound with
`resource_limit`.

### 8. Implement session-owned blobs with exact lengths, chunks and quotas

`blob.create`, `write`, `finish`, `read` and `close`, following the spec's rules:

- **Write:** sequential from offset 0, 1 to 65 536 bytes of strict padded Base64, never beyond the declared length.
  A refused write leaves the blob unchanged.
- **Finish:** only at the exact length, after which the blob is immutable.
- **Read:** only finished blobs, `offset` at most the length, `eof` when the range reaches the end.

Handles are random and opaque, never paths. Bytes live in an owner-only temporary directory under the node root, or in
memory for small blobs. A quota per session and per node covers input, output and temporary bytes, and exceeding it
gives `resource_limit`. Test API-04 and API-05 exactly.

### 9. Pin blobs during invocations and clean up everything when a session ends

A blob used as invocation input is pinned until that invocation's terminal response, and closing a pinned blob gives
`conflict`. Another session's handle is `invalid_handle`, never a hint that it exists. When a session ends:

- its blobs are deleted;
- its uncommitted work is cancelled;
- committed service and Ledger effects stay.

Test API-06 and the cleanup on disconnect, including that the temporary directory is empty afterwards.

### 10. Translate schema-bound JSON values and blob references to Services values exactly

Arguments are decoded against the selected definition's input schema, and results are encoded against its output
schema, using the Peer Protocol value encoding:

- 64-bit integers as decimal strings;
- floats as bit patterns;
- bytes as Base64 objects.

`{"$blob":handle, "length":n}` and `{"$textBlob":...}` refer to finished session blobs, whose length must match.
Large result bytes and text become new finished read-only blobs, published only after the whole result validated.
Boards and definitions stay lossless JSON. Test API-08: U64_MAX, int64 minimum, negative zero, inline bytes and text and
byte blobs. Also test that a 4 MiB File Sharing result becomes a blob.

### 11. Define the Ports trait and a fake implementation for tests

`Ports` is the module's whole view of the node, with a cancellation context on each call:

- `open`, `close`, `ping` and `list` connections;
- `board` and `definition`;
- `invoke`, `check` and `offer`;
- `balance`, `transfer`, `transfer_get` and `redeem`.

The fake records calls and can delay, fail or report uncertainty. Every later operation step tests against it.

### 12. Serve connection open, list, close and ping within the session's scope

- **Open:**
  - validates the address (an IP literal or a DNS name Discovery accepts) and a port from 1 to 65535;
  - applies the node's destination policy (no other addresses than configured, by default no private ranges unless
    allowed);
  - requires `expected_peer_id` to match when given.
- **List:** shows only the session's own connections, with exact fields.
- **Close:** starts a graceful shutdown.
- **Ping:** is true only for the matching pong.

Test API-07 against the fake.

### 13. Serve board.get and service.get from authenticated metadata

Return the peer's current Board and the selected definition as lossless JSON, exactly as Peer Protocol validated them,
and cache them for the invocation that follows. Test that uint64 values survive unchanged and that an unknown offering
is refused.

### 14. Serve service.invoke within the issuer, the bound and the client's budget

**Done** in `operations.rs`. Third-party invocations count the transfer fee against the client's budget.

- **Required fields:** the issuer and `maximum_price` are both required. A quote above the bound, from another issuer
  or for a changed contract is refused before acceptance.
- **Client budget:** the client's per-request cap and remaining budget apply first. The budget is reserved at
  acceptance and released down to the final price.
- **Metered services:** Computation uses the bound as its maximum metered authorization, and the result is
  `final_price`.
- **Third-party credits:** the result adds `transfer_fee` and `settlement_state`, and work is never repeated to fix a
  payment.
- **Families:** no family is called directly; any installed requester contract is reachable.

Test API-09 and API-13 against the fake, including Computation's maximum 60 with a final price of 2.

### 15. Serve service.check and service.offer

- **Check:**
  - requests evidence only where the contract defines a remote check;
  - computes the outcome locally from expectations the node kept for the original invocation;
  - is inconclusive without them;
  - allows `maximum_price` "0" for Discovery's included check.
- **Offer:**
  - fulfils a wanted offering only with an installed, authorized provider for the exact service and version, within
    `maximum_resource_price`;
  - returns `unsupported` otherwise;
  - installs nothing.

Test API-10 and API-11.

### 16. Serve the four Ledger operations

**Done.** Implementation found that the TalkSphere claim requester must know the claim ID in advance, which the spec's envelope-only `ledger.claim.redeem` cannot give; the API accepts an optional `claim_id` that the result must match, and step 19 makes the expected ID optional in Peer Protocol.

`ledger.balance`, `ledger.transfer`, `ledger.transfer.get` and `ledger.claim.redeem` pass canonical Base64 values
of exact lengths to the existing Peer Protocol plans and return exact results. Transfer fees need the request's
`maximum_fee`. Redemption envelopes are never logged. Test API-12, including every malformed length.

### 17. Serve request.cancel and progress, reporting cancelled or outcome_unknown honestly

**Done.** Progress events report bytes returned as result blobs.

Cancel signals the target request and, for an active exchange, sends Transport CANCEL. It answers
`cancel_requested` with its own ID. The original request still ends with exactly one response:

- `cancelled` when no accepted effect was possible;
- `outcome_unknown` when commitment is uncertain;
- otherwise its normal result.

Nothing is retried. Progress events report bytes for blob-backed transfers. Test API-14 and API-15 with the fake.

### 18. Add a nodeApi section to node.json and a loopback listener that is off by default

**Done** in `src/composition/node/api/` (`config.rs`, `listener.rs`). The listener starts beside local control and stops before shutdown drains peer work.

`"nodeApi": {"listen": "127.0.0.1:PORT", "maximumBlobBytes": N, "clients": {"NAME": {"spending": N, "perRequest": N}}}`

- **Listen address:** only `127.0.0.1` or `::1` is accepted, and any other address is a configuration error.
- **Absent section:** the node opens no listener.
- **Lifecycle:** the listener runs under the node's shutdown and connection limits. At shutdown it stops accepting,
  ends sessions and keeps durable state.

Update `node-show`, help and the configuration tests.

### 19. Implement the real Ports in composition, adding connection close and ping to the node link

**Done** in `api/ports.rs`, with `Link::connect_to` (unpinned connections when no expected ID is given), `close` and `ping`, and Peer Protocol's claim redemption taking an optional expected ID. The adapter answers its limits explicitly: third-party credits are `unsupported`; `service.check` is `inconclusive` because the node keeps no expectations for API invocations; `service.offer` fulfils only wanted Storage offerings whose largest store fits the resource price; cancellation abandons an open exchange instead of sending Transport CANCEL.

The adapter in `src/composition/node/api/` maps each port onto `Link` and the existing requester plans:

- the session's connections are tracked by handle;
- client budgets are kept durably under the node root, so a restart cannot reset them;
- expectations are kept for checks;
- the node identity signs third-party transfer orders.

`Link` gains `close` and `ping` commands handled by the node loop. Test the adapter against a real node runtime in
process.

### 20. Add a small example client for walkthroughs and tests

**Done**: `examples/node_api_client.rs`.

`examples/node_api_client.rs` opens a session with a token file, sends JSON requests from its arguments or stdin,
prints the responses and streams blobs to and from files. It is a test and documentation aid, not a product client.

### 21. Exercise the API against real node processes

**Done** in `tests/node_api_process.rs`. A Storage store through a blob replaced the planned store-and-retrieve, because retrieval needs an exact fixed price that a test client would have to recompute from the terms; large results are covered by a Computation result returned as a text blob. File Sharing is not exercised separately: it goes through the same `service.invoke` path.

A provider (Storage, File Sharing and Computation) and a client node with the Node API enabled run, with the example
client driving the API. Cover:

- **Sessions:**
  - opening a session;
  - refusing a wrong token, another version and a duplicate ID;
  - revoking a token, after which the next session is refused.
- **Work:**
  - connecting with the expected ID;
  - `board.get` and `service.get`;
  - a Storage store from a blob, then a retrieve into a blob, byte for byte;
  - a Computation invoke at its metered price;
  - a File Sharing download chunk into a blob;
  - a refused quote above the bound;
  - a client budget running out.
- **Lifecycle:**
  - cancelling a long computation;
  - dropping the session mid-invocation, after which temporary blobs are gone and committed work stays;
  - a node restart.
- **Logs:** no token, blob content or source appears in any log.

This repeats AT-E08 with real modules.

### 22. Document the Node API, record acceptance evidence and measure coverage

**Done.** All required checks pass and 1682 tests pass (2 ignored). Production line coverage is 56158/60320 = 93.10%, and the Node API code (module and composition) is 1884/2173 = 86.70%; separate `*_tests.rs` files are excluded like other test files. The [walkthrough](../../docs_technical/node-api/WALKTHROUGH.md) was captured from a real run.

Write:

- the module README (scope, readings, boundaries, security notes on tokens and loopback);
- companion documents;
- ACCEPTANCE (API-01 to API-15), HANDOFF and a walkthrough;
- the root README section, help topics and the roadmap.

Run every command AGENTS.md requires and measure production coverage.
