# Computation worker

The worker is the hidden `talksphere compute-worker` command: one process per evaluation.

A `Request` carries the `source`, `result_bytes`, `memory_bytes` (address-space limit) and `cpu_seconds` (CPU-time
limit). `Request::new(source, result_bytes, memory_bytes, limit_ms)` sets the CPU limit one second above the wall-clock
limit. `encode` and `decode` use one JSON line.

`serve(input, output, maximum)` reads at most `maximum` request bytes, lowers its own CPU, address-space, open-file and
core-dump limits, marks itself non-dumpable, asks to be killed when its parent dies, evaluates and writes one reply line: `{"result": text}`, `{"error": diagnostic or null}` or
`{"tooLarge": true}`. It fails with a message for an oversized or malformed request or limits it cannot set.
`encode_reply` and `decode_reply(line, result_bytes)` convert replies; anything but exactly one well-formed member is
refused. `request_bound(source_bytes)` is the request size a worker accepts for a source bound.
