# PoC runbook: build, run, back up, restore, test

A reproducible path from a fresh clone to the full-feature PoC story and the whole test suite. It targets Linux (owner-only
files, Unix sockets and process signals are used throughout). Everything runs on `127.0.0.1`.

## 1. Toolchain

| Need | Version used for the report | Notes |
|---|---|---|
| Rust (rustc, cargo, rustfmt, clippy) | 1.98.0 stable, edition 2024 | `rustup toolchain install stable` |
| A C linker | the distribution's default | needed by Cargo |
| `python3` and `cryptography` | 3.14.4 and 46.0.5 | optional; only the interoperability tests use them. Without them they print `SKIPPED`, which is not a pass |
| `cargo-llvm-cov`, `llvm-tools-preview` | see [coverage](../coverage.md) | optional; production line coverage |

Cargo.lock is committed, so use `--locked` everywhere. No network is needed after the dependencies are fetched.

## 2. Build

```sh
git clone https://github.com/beothorn/TalkSphere.git && cd TalkSphere
cargo build --locked
cargo run --locked -- --help
```

The story below uses the debug binary `target/debug/talksphere`: the test hooks (clock offset, crash points, record tap)
exist only in debug builds. `cargo build --locked --release` builds the same node with every hook switched off.

## 3. Run the story

[`story.sh`](story.sh) runs the guide's cast as real processes. It prints every command and its reply.

```sh
docs_technical/poc/story.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
```

- **Cast.** Alice and Carol listen on `127.0.0.1:7461` and `:7462`; Bob only connects outward; Dave, started late on
  `:7463`, is a spare provider.
- **AT-E02.** Alice queues a wanted object. Bob, who owns none of her credits, keeps it and earns exactly the price. Alice
  trusts Bob, who then spends the credits.
- **Encrypted replicas.** Bob stores an object sealed to his own key (`--encrypt`, 148 bytes of envelope) at Alice and at
  Carol, buys a one-byte check and renews a lease.
- **AT-E03.** Bob backs up his identity and catalog, deletes his root, and Alice goes offline.
- **Restore.** A fresh Bob restores from the backup, retrieves the object from Carol alone, verifies its hash, decrypts it,
  and stores a new replica at Dave. No log contains the plaintext.

To run the steps by hand, read the script: each command is one `talksphere node-ctl --node-root DIR ACTION ...` line.
`talksphere help node-ctl`, `help backup` and `help serve` document every option.

## 4. Back up, destroy and restore

```sh
talksphere node-backup  --node-root bob --output bob-backup       # stop the node first
talksphere node-restore --backup bob-backup --node-root bob-new   # a fresh root; prints Bob's ID
```

The backup directory is owner-only and holds the node's private keys: keep it as secret as the node itself. It contains the
protected identity (through the Identity module's backup capability), the replica key, the lease catalog, the owned
credit balances at every issuer it knows and its trust settings. It never contains stored objects: recovery fetches them from providers.

## 5. Run every test

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
cargo run --locked -- --help
```

`cargo test --locked` runs the library tests and every process suite; the suites that start nodes take a few minutes. The
PoC suites are:

| Command | Covers |
|---|---|
| `cargo test --locked --test poc_process` | AT-E02, AT-E03, AT-E06, AT-E07 and the golden captures |
| `cargo test --locked --test crash_process` | the crash matrix: 3 families x 5 points x provider and requester |
| `cargo test --locked --test abuse_process` | the guide's abuse cases (the expiry case waits 60 real seconds) |
| `cargo test --locked --test node_api_process` | the Node API, AT-E08 and cancellation |
| `cargo test --locked --test poc_fixtures --test interop_python --test interop_python_api` | golden fixtures and the independent Python codec and client |

Set `REQUIRE_PYTHON_INTEROP=1` to make a missing Python prerequisite a failure instead of a skip. Rewrite the golden
fixtures only on purpose with `UPDATE_POC_FIXTURES=1` (see [TESTING.md](TESTING.md)).

Production line coverage: follow [docs_technical/coverage.md](../coverage.md).

## 6. Cleaning up

Nodes started by `story.sh` are stopped when it exits. Test suites remove their temporary directories. Nothing is written
outside the work directory, the repository's `target/` and the system temporary directory.

## 7. Checked on a fresh clone

This runbook was followed from a new clone into a new directory: the build, `story.sh` and the PoC suites above. The
transcripts and what the check found are in [transcripts/](transcripts/README.md).
