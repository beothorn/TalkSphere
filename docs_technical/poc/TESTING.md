# Testing the full-feature PoC

Process tests start real `serve --node-root` processes (`tests/support`). Two debug-only hooks control them; release
builds ignore both (see [`src/test_hooks.md`](../../src/test_hooks.md)):

- `TALKSPHERE_TEST_CLOCK_OFFSET_SECONDS=N` moves a node's clock `N` seconds forward, for expiry and renewal cases. Move
  every node that talks to it by the same amount: quotes, Boards and expiries are absolute times.
- `TALKSPHERE_TEST_CRASH_AT=POINT` aborts the node at `before_acceptance`, `during_input`, `before_commit`,
  `after_commit` or `during_result`, for crash cases. Set it on the provider or the requester process.

A node with either set logs "Test hooks are active". In tests, set them through `Node::env` before `start`;
`Node::wait_exit` waits for a node that aborted itself. `tests/test_hooks_process.rs` checks both hooks.

`tests/crash_process.rs` runs the crash matrix: each family (Storage, Messaging, Computation), each side, each of the five
service points. It prints one `crash matrix |` line per cell with `--nocapture`.

`tests/abuse_process.rs` runs the guide's abuse cases over real nodes. Its expiry case waits the real 60-second retention:
Storage measures retention in elapsed time, so the clock offset alone cannot expire a lease across a restart.

`TALKSPHERE_TEST_RECORD_TAP=FILE` appends every Peer Protocol record a node sends or receives to FILE as JSON lines
(`direction`, `stream`, `hex`). `UPDATE_POC_FIXTURES=1 cargo test --locked --test poc_fixtures --test poc_process
capture_ --test node_api_process capture_` rewrites the golden fixtures in `fixtures/poc/` (see its README); without it
the tests only check them.
