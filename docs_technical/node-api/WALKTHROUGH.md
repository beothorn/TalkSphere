# Node API walkthrough

A provider with a `computation` section and a client node whose Node API listens on `127.0.0.1:7372`, driven by the
small example client (`examples/node_api_client.rs`). The application has one client name, `ui`, allowed to spend 10
credits in total and at most 5 per request.

Run it from the repository root after `cargo build --locked --examples`:

```sh
docs_technical/node-api/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere" "$PWD/target/debug/examples/node_api_client"
```

Handles, IDs and times differ on every run; the provider's ID is shown as `PROVIDER`. The output below is from a real
run. What to notice:

- `node-api-token` writes the token to a new owner-only file and prints nothing secret; the node keeps only its hash.
- The example client opens the session first (`c1`), with version 1 and the token, and gets the limits.
- `@save C result.connection_id` keeps the connection handle so later requests in the same session can use it: handles
  belong to one session.
- The definition comes back as the provider published it (shortened here).
- A computation reserved 2 credits and was charged 1 (12 ms, rounded up to a whole credit).
- A 5000-byte result does not travel inline: a progress event announces it, the response names a text blob, and `@get`
  reads it into `result.txt` in chunks.
- A request whose maximum (6) is above the client's per-request cap (5) is refused before anything is sent.
- The balance at the provider is 98: two computations at 1 credit each.
- A wrong token gets a generic `not_authorized`, and the session closes.

```text
$ talksphere node-api-token --node-root k --client ui --create ui.token
created client ui; its token is in ui.token

$ cat requests.txt
{"id":"open","operation":"connection.open","address":"127.0.0.1","port":7371,"expected_peer_id":"PROVIDER"}
@save C result.connection_id
{"id":"def","operation":"service.get","connection_id":"{{C}}","offering_id":"computation-standard"}
{"id":"run","operation":"service.invoke","connection_id":"{{C}}","offering_id":"computation-standard","service":"cr2se.computation","service_version":1,"credit_issuer":"PROVIDER","maximum_price":"2","arguments":{"language":"javascript","languageVersion":"ECMAScript 2024","source":"[3, 1, 2].sort().join(' < ')","maxExecutionMilliseconds":"2000"}}
{"id":"big","operation":"service.invoke","connection_id":"{{C}}","offering_id":"computation-standard","service":"cr2se.computation","service_version":1,"credit_issuer":"PROVIDER","maximum_price":"1","arguments":{"language":"javascript","languageVersion":"ECMAScript 2024","source":"'0123456789'.repeat(500)","maxExecutionMilliseconds":"1000"}}
@save B result.service_result.result.$textBlob
@get {{B}} result.txt
{"id":"cap","operation":"service.invoke","connection_id":"{{C}}","offering_id":"computation-standard","service":"cr2se.computation","service_version":1,"credit_issuer":"PROVIDER","maximum_price":"6","arguments":{"language":"javascript","languageVersion":"ECMAScript 2024","source":"1","maxExecutionMilliseconds":"1000"}}
{"id":"balance","operation":"ledger.balance","connection_id":"{{C}}"}

$ node_api_client 127.0.0.1:7372 ui.token < requests.txt
{"id": "c1", "ok": true, "result": {"maximum_blob_bytes": "67108864", "maximum_chunk_bytes": 65536, "maximum_message_bytes": 1048576, "version": 1}}
{"id": "open", "ok": true, "result": {"connection_id": "6739b3825c26455a9d6d3a69e04d838d", "peer_id": "PROVIDER"}}
{"id": "def", "ok": true, "result": {"service_definition": {"id": "computation-standard", "service": "cr2se.computation", "serviceVersion": 1, "...": "input, output and check schemas"}}}
{"id": "run", "ok": true, "result": {"final_price": "1", "service_result": {"billedMilliseconds": "12", "outcome": "result", "price": "1", "result": "1 < 2 < 3"}}}
{"completed_bytes": "5000", "event": "progress", "phase": "result", "request_id": "big"}
{"id": "big", "ok": true, "result": {"final_price": "1", "service_result": {"billedMilliseconds": "12", "outcome": "result", "price": "1", "result": {"$textBlob": "49d8d879373d10b207a3a9ba25b75f92", "length": "5000"}}}}
{"blob_id": "49d8d879373d10b207a3a9ba25b75f92", "length": "5000"}
{"error": {"code": "resource_limit", "message": "the client's spending budget does not allow this request"}, "id": "cap", "ok": false}
{"id": "balance", "ok": true, "result": {"balance": "98"}}

$ wc -c result.txt
5000 result.txt

$ node_api_client 127.0.0.1:7372 wrong.token < /dev/null
{"error":{"code":"not_authorized","message":"not authorized"},"id":"c1","ok":false}
error: the session was not opened
```
