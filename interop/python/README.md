# Independent Python codec

`cr2se.py` re-implements the CR2SE wire formats from the specification text alone, using only the Python standard
library and the `cryptography` package; `test_vectors.py` checks it against:

- the Transport vectors (identities, HELLO, AUTH, HKDF material, the first protected frames, diagnostic reasons);
- the Cryptography fixed identity-encryption vector, including decryption and tamper refusal;
- the Peer Protocol control and body record vectors;
- the Discovery address-record vector, the Public Feeds canonical message vector and the Public File Sharing smallest
  manifest vector;
- every golden fixture in `fixtures/poc/` (typed values and detached-body framing byte for byte at every cut point; the
  captured exchanges parsed, re-framed and checked against their balance changes; the Node API blob exchange).

Specification: <https://github.com/beothorn/CR2SE>. It was written without reading TalkSphere's Rust source. Run it with

```sh
cd interop/python && python3 -m unittest -v test_vectors
```

or `cargo test --locked --test interop_python` from the repository root, which skips with a visible `SKIPPED` line (not a
pass) when `python3` or `cryptography` is missing, and fails instead when `REQUIRE_PYTHON_INTEROP=1` is set.

`node_api_client.py` is a Node API client written from the Node API specification with the same command language as
`examples/node_api_client.rs`; `cargo test --locked --test interop_python_api` runs both against one node and compares
their output line by line.

Verified with Python 3.14.4 and `cryptography` 46.0.5: 11 tests pass. `XChaCha20-Poly1305` is built from the library's
`ChaCha20Poly1305` and a pure-Python HChaCha20, since `cryptography` has no XChaCha20.
