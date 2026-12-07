# TalkSphere technical reference

Internal status, module exercises, build and test commands and advanced usage. For everyday use start with the
[user documentation](../docs_user/README.md). Commands here run from the repository root.

TalkSphere is a Rust server implementation and proof of concept for
[CR2SE](https://github.com/beothorn/CR2SE), developed module by module. The intended
model is ad-free social features supported by shared resources and paid services.
The server will also have client capabilities for testing and advanced users;
separate UI clients remain future work.

**Current status:** Transport, Cryptography, Identity and the authenticated server
integration milestone are implemented. On Linux, `serve` loads protected existing
keys, listens, authenticates configured peers and handles controlled shutdown.
Frame integrity protects against modification and connection-local replay;
**frame payloads remain visible**. Application encryption is a separate capability.

The default `serve` command registers no application protocol yet, so unsupported OPENs are refused.
The [Board module](../src/modules/board/README.md) now implements direct-call
publication, protected persistence, attributed caches, selection and document tools.
The Ledger direct-call module now supports durable finite accounting, settlement,
transfers and encrypted claims with protected Linux persistence and local inspection.
The [Services library](../src/modules/services/README.md) now supports typed handler
registration, exact quotes and durable local coordination, with
[acceptance evidence](../src/modules/services/ACCEPTANCE.md) over real Board/Ledger
contracts. The [Peer Protocol module](../src/modules/peer_protocol/README.md) now binds
complete provided/wanted work, checks, detached values and Ledger controls to real
authenticated Transport, with explicit consent and bounded dependency workers.
Its [acceptance matrix](../src/modules/peer_protocol/ACCEPTANCE.md) includes independent
wire vectors, real-node/process exchanges, third-party settlement and protected
issuer restart, with clear standard-family and timeout limits. A runnable custom
two-node example uses real module owners with explicitly volatile service resources.
Paid Storage is complete, and the minimum useful node composes it with every required module: `node-init`, `serve --node-root` and `node-ctl` run a paid Storage node on Linux. Node roots also provide Messaging, Hosted Publications, pages, feeds, a Discovery indexer, public file sharing and computation when `node.json` names them, and `node-ctl` drives the client journey (messages, pages, feeds) from clients that only connect outward. The optional standard [Node API](../src/modules/node_api/README.md) lets local applications drive a node over loopback. Plain `serve --identity-store` still installs no application protocol.
The [Public Feeds module](../src/modules/public_feeds/README.md) adds signed public messages with attachments, fixed-price paid pages, hosted feed posts and local merging; it is exercised by `cargo run --locked --example feeds -- run` and not yet installed by `serve`.
The full-feature PoC is complete at CR2SE [e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5): three identities with encrypted replicas, backup and restore, third-party settlement, crash injection at five points across processes, an independent Python codec and Node API client, and golden fixtures. Start with the [PoC report](poc/REPORT.md), the [runbook](poc/RUNBOOK.md) (`docs_technical/poc/story.sh` runs the story) and the [matrix](poc/MATRIX.md). See the
[roadmap](../plans/PLAN.md), [Peer Protocol plan](../plans/8_Peer_Protocol_module/PLAN.md) and [module guide](../src/modules/peer_protocol/README.md), [Services plan](../plans/7_Services_module/PLAN.md),
[Ledger plan](../plans/6_Ledger_module/PLAN.md),
[Board plan](../plans/5_Board_module/PLAN.md),
[integration plan](../plans/4_Transport_integration/PLAN.md)
and [executed acceptance evidence](transport-integration/ACCEPTANCE.md).

## Build and test

Production coverage is described in [coverage.md](coverage.md).

Use stable Rust with Cargo, rustfmt and Clippy; the project uses edition 2024.
From the repository root:

```sh
cargo build --locked
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo doc --locked --no-deps
```

Cargo.lock is tracked. For an optimized executable, run `cargo build --locked --release`.
See [production coverage](coverage.md) for the measured-code exclusions and
coverage command. Follow [AGENTS.md](../AGENTS.md) when contributing.

Exercise two authenticated nodes with an explicitly installed volatile custom service:

```sh
cargo run --locked -- help peer-protocol
cargo run --locked --example peer -- --help
cargo run --locked --example peer -- help run
cargo run --locked --example peer -- run
```

See [Peer Protocol runtime configuration](peer-protocol/RUNTIME.md) for finite
budgets, protected initialization, supported capabilities and recovery limits, and
[real-node evidence](peer-protocol/NODES.md) for process/restart exercises.
The example uses independent real owners; it does not enable a paid standard family
or change the default Transport-only `serve` profile.

A [Docker Compose demo](../demo/README.md) runs four providers, eight clients that keep using every feature and a Node API
application on a private network, with a live dashboard (`cd demo && docker compose up --build`, then
http://localhost:8080).

PoC checks (see [docs_technical/poc/RUNBOOK.md](poc/RUNBOOK.md)); the interoperability tests need `python3` with the
`cryptography` package and print `SKIPPED` without it (set `REQUIRE_PYTHON_INTEROP=1` to fail instead):

```sh
cargo test --locked --test poc_process --test crash_process --test abuse_process
cargo test --locked --test poc_fixtures --test interop_python --test interop_python_api
docs_technical/poc/story.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
```

Focused checks:

```sh
cargo test --locked composition::server
cargo test --locked --test server_peers
cargo test --locked --test server_streams
cargo test --locked --test server_runtime
cargo test --locked --test server_trace
```

The [Transport](../src/modules/transport/README.md),
[Cryptography](../src/modules/cryptography/README.md) and
[Identity](../src/modules/identity/README.md) guides document module contracts,
fixture revisions and additional tests. Real socket/process tests use isolated
stores and assigned ports; controlled tests cover fragmentation and extreme counters.

## Initialize and inspect keys

```sh
./target/debug/talksphere identity-init --identity-store ./node-a
./target/debug/talksphere identity-init --identity-store ./node-b
./target/debug/talksphere identity-show --identity-store ./node-b
```

Initialization is explicit and refuses existing credentials. Inspection never
replaces missing/corrupt keys. Both commands print only the public canonical ID.
Run inspection before starting the server: the protected store has one exclusive
writer lock, retained throughout runtime. Linux directories/files are owner-only
0700/0600; records and backups are **not encrypted at rest**. Secure their location
and copies. Key backup/import library operations require separate privileged grants;
they are not exposed as CLI commands. Application recovery catalogs remain separate.

## Connect two nodes

In terminal B, start the already initialized node:

```sh
./target/debug/talksphere serve --identity-store ./node-b --listen 127.0.0.1:7002
```

Wait for `ready <B_PUBLIC_ID> 127.0.0.1:7002`. In terminal A, replace
`B_PUBLIC_ID` below with that complete `cr2se:...` ID:

```sh
./target/debug/talksphere serve --identity-store ./node-a --listen 127.0.0.1:7001 \
  --contact 'B_PUBLIC_ID?address=127.0.0.1&port=7002'
```

Both terminals report `authenticated <PUBLIC_ID> <Initiator|Acceptor>` only after
proof verification and session derivation. Reverse the roles to connect B to A.
Each startup contact is attempted once; failed admission/connection does not create
an implicit reconnect loop or stop the listener. ID-only contacts cannot be resolved
without Discovery. Explicit contacts and `--stored-contacts yes` cannot be combined;
a selected stored snapshot must already exist and contain usable IP/port endpoints.

SIGINT/SIGTERM stop admission and drain accepted work to a finite deadline.
`stopped` means owned resources have been released. Repeated termination requests
force remaining connections closed. Runtime failure or forced timeout exits 1;
invalid syntax exits 2; normal shutdown and help exit 0. No arguments show help.
Transient work is not replayed or resumed after restart.

## Help, logging and policy

```sh
./target/debug/talksphere --help
./target/debug/talksphere help serve
./target/debug/talksphere help --identity-store
./target/debug/talksphere help --listen
./target/debug/talksphere help --version
./target/debug/talksphere help logging
```

Every option spelling has detailed help through `help <topic>`. `serve --help`
also works. The default listener is loopback port zero; readiness reports its
actual assigned port. All other addresses require explicit configuration.

| Option | Default and units |
| --- | --- |
| `--identity-store` | Required existing protected directory for serve |
| `--listen` | `127.0.0.1:0` |
| `--contact` | None; repeat up to 64 endpoint-bearing contacts |
| `--stored-contacts` | `no`; `yes` selects the protected snapshot |
| `--max-connections` | 64 simultaneous connections |
| `--max-streams` | 128 per connection |
| `--outbound-bytes` | 4196096 serialized bytes per Transport instance |
| `--buffered-bytes` | 65536 verified payload bytes per stream |
| `--handshake-ms` | 10000 milliseconds |
| `--shutdown-ms` | 5000 milliseconds |

Policy must support full protocol frames and positive representable deadlines.
Operational logs use stderr, with `RUST_LOG=info` by default. For diagnosis use
`RUST_LOG=talksphere=trace`, target filters, or `RUST_LOG=off`. Intentional public
CLI results/status use stdout; neither stream contains private keys or payloads.
Help/version do not require a valid logging filter. The application version is
not a CR2SE conformance claim.

## Organization and handoff

Protocol domains live under `src/modules/<module>/`; the thin main delegates to
`src/cli/`. Real adapters and runtime policy/lifecycle live under `src/composition/`.
See the [server guide](../src/composition/server/README.md) for contract links.
Individual protocol findings and confirmed upstream issue URLs are retained in
[CR2SE bugs](../CR2SE%20bugs/README.md). References always identify GitHub sources.

The reviewed behavior baseline is CR2SE d40b6278; older fixtures retain their
original provenance. Real process tests use TalkSphere at both ends and do not
establish interoperability with an independent implementation. Paid Storage is complete under its
[38-step plan](../plans/9_Storage_module/PLAN.md); the [Storage guide](../src/modules/storage/README.md)
and [handoff](../src/modules/storage/HANDOFF.md) record scope and the next milestone. See the
[Peer Protocol handoff](../src/modules/peer_protocol/HANDOFF.md) for integration boundaries.
The minimum useful node and [peer policy](../plans/12_Peer_policy/PLAN.md) are complete (see below); the [Messaging module](../plans/11_Messaging_module/PLAN.md) (complete: engine, Services adapter, Peer Protocol requester, crash recovery, Identity-backed decryption and an authenticated four-node [exercise](messaging/EXERCISE.md); see its [handoff](../src/modules/messaging/HANDOFF.md)), the [hosted pages and feeds specification](../plans/13_Hosted_publications/PLAN.md) is accepted upstream ([beothorn/CR2SE#14](https://github.com/beothorn/CR2SE/issues/14), closed); the [Static Pages and Hosted Publications milestone](../plans/15_Static_pages/PLAN.md) is complete (hosted placements, pages, the publisher-served `cr2se.page` and an authenticated [exercise](pages/EXERCISE.md); see its [handoff](../src/modules/hosted_publications/HANDOFF.md)); [Public Feeds](../plans/16_Public_feeds/PLAN.md) is complete (see its [handoff](../src/modules/public_feeds/HANDOFF.md)); the [full client journey](../plans/14_Client_journey/PLAN.md) is complete (see its [acceptance evidence](client-journey/ACCEPTANCE.md) and [walkthrough](client-journey/WALKTHROUGH.md)), and the other optional standard families remain later work.

## Board document tools

Validate a public document with `cargo run --locked -- board-validate --board-file
board.json`. This checks the Board format and exact prices; it does not establish
handler availability or validate separately supplied definitions. Inspect an existing
protected Linux snapshot with `cargo run --locked -- board-show --board-store
board-state --publisher CR2SE_ID`. The publisher must match the stored identity.
Use `talksphere help --board-file` or `talksphere help --board-store` for limits,
output and failure rules. These commands do not publish or open peer connections.

## Ledger inspection

Inspect an existing protected Linux Ledger through
`cargo run --locked -- ledger-show --ledger-store DIRECTORY --local-identity CR2SE_ID --account CR2SE_ID`.
All options are required in this order. Output keeps owned/issued currencies
separate and shows exact available amounts and participant/payment status counts.
Inspection acquires the exclusive writer lock and never initializes or repairs
accounting. Use `cargo run --locked -- help ledger-show` or help with any option
spelling for defaults and errors. Ledger mutations currently use its authorized
library contracts. Authenticated balance/transfer/claim controls are implemented
by the opt-in Peer Protocol endpoint; default serve exposes no administrative
Ledger operation or application protocol.

Run `cargo run --locked --example ledger` for the bounded volatile accounting
walkthrough, and see the [Ledger evidence](../src/modules/ledger/ACCEPTANCE.md) for
all local payment modes, failure/replay tests and later composition obligations.

## Minimum useful node

Create two nodes, serve them, fund one side and buy Storage across real authenticated connections
(full operator steps in the [node guide](minimum-node/RUNBOOK.md)):

```sh
cargo build --locked
cargo run --locked -- node-init --node-root /tmp/ts-a       # prints the public ID
cargo run --locked -- node-init --node-root /tmp/ts-b
cargo run --locked -- serve --node-root /tmp/ts-b --listen 127.0.0.1:7001
cargo run --locked -- serve --node-root /tmp/ts-a           # in another terminal
cargo run --locked -- node-ctl --node-root /tmp/ts-b grant --peer <A-ID> --amount 100000
cargo run --locked -- node-ctl --node-root /tmp/ts-a store --contact '<B-ID>?address=127.0.0.1&port=7001' --file ./object --retention-seconds 60 --max-spend 100
cargo run --locked -- help node-ctl
cargo test --locked --test node_process --test node_cli
```

`node-ctl` talks to the owner-only `control.sock` of a running node; it is not the CR2SE Node API. The
node supports provider-issued credits, objects up to 16384 bytes and Storage only. See the
[acceptance evidence](minimum-node/ACCEPTANCE.md), the
[handoff](../src/composition/node/HANDOFF.md) and the [plan](../plans/10_Minimum_node/PLAN.md).

## Peer policy and hosted replicas

CR2SE leaves trust, credit bootstrap, quotas, redundancy and connection upkeep to each identity. An optional `policy.json` in a
node root sets them (every parameter, default and range is in the [parameter reference](policy/PARAMETERS.md); a
[phone-fleet starting profile](policy/phone-fleet.policy.json) is recommended by the
[simulations](policy/SIMULATIONS.md)). A server with `credit.wanted` pays clients in its own credits for holding sealed copies
of the items it hosts, checks and renews them over the clients' own connections, and reports the CR2SE redundancy state:

```sh
cargo run --locked -- node-init --node-root /tmp/ts-server
cp docs_technical/policy/phone-fleet.policy.json /tmp/ts-server/policy.json          # optional; node-show reports its state
cargo run --locked -- serve --node-root /tmp/ts-server --listen 127.0.0.1:7001
cargo run --locked -- node-ctl --node-root /tmp/ts-server replica-add --file ./item   # seal and host an item
cargo run --locked -- node-ctl --node-root /tmp/ts-client trust --peer <SERVER-ID> --millionths 1
cargo run --locked -- node-ctl --node-root /tmp/ts-client fulfil --contact '<SERVER-ID>?address=127.0.0.1&port=7001'
cargo run --locked -- node-ctl --node-root /tmp/ts-server replicas                    # state, target, confirmed copies
cargo run --locked -- node-ctl --node-root /tmp/ts-server policy-explain --peer <CLIENT-ID>
cargo run --locked -- serve --node-root /tmp/ts-client --contact '<SERVER-ID>?address=127.0.0.1&port=7001'   # keeps the connection
cargo run --locked --release --example policy_sim -- sweep      # compare parameters in simulation
cargo run --locked -- help policy
cargo test --locked --test policy_process
```

Client nodes started with `--contact` stay connected (pings and bounded reconnects), unconfigured peers are admitted under
per-identity quotas, and a server can buy from a client that only connects outward. The simulation runs the real policy code against
a modelled fleet; figures are under stated assumptions, not predictions. See the [policy module guide](../src/composition/policy/mod.md),
the [replica guide](../src/composition/node/replicas/mod.md) and the [plan](../plans/12_Peer_policy/PLAN.md).

## Client journey: messages, pages and feeds over node roots

Servers provide the optional families named in `node.json`; clients connect outward only and drive everything through
`node-ctl`. `{}` selects each family's profile defaults (see `talksphere help journey` and
[family configuration](../src/composition/node/families/config.md)):

```sh
echo '{"version":1,"messaging":{},"hostedPublications":{}}' > server.json
cargo run --locked -- node-init --node-root /tmp/ts-s1 --config server.json
cargo run --locked -- node-init --node-root /tmp/ts-alice
cargo run --locked -- node-init --node-root /tmp/ts-bob
cargo run --locked -- serve --node-root /tmp/ts-s1 --listen 127.0.0.1:7101 &
cargo run --locked -- serve --node-root /tmp/ts-alice --contact '<S1-ID>?address=127.0.0.1&port=7101' &
cargo run --locked -- serve --node-root /tmp/ts-bob --contact '<S1-ID>?address=127.0.0.1&port=7101' &
cargo run --locked -- node-ctl --node-root /tmp/ts-bob credential > bob.credential
cargo run --locked -- node-ctl --node-root /tmp/ts-alice message-send --to <BOB-ID> --credential bob.credential --file ./note --via <S1-ID> --retention-seconds 3600 --max-spend 100
cargo run --locked -- node-ctl --node-root /tmp/ts-bob message-inbox --via <S1-ID> --max-spend 10
cargo run --locked -- node-ctl --node-root /tmp/ts-bob message-read --message <MESSAGE-ID> --output ./note.read --max-spend 10
cargo run --locked -- node-ctl --node-root /tmp/ts-alice page-publish --dir ./site --via <S1-ID> --retention-seconds 3600 --max-spend 500
cargo run --locked -- node-ctl --node-root /tmp/ts-bob page-get --publisher <ALICE-ID> --via <S1-ID> --output ./alice-page --max-spend 500
cargo run --locked -- node-ctl --node-root /tmp/ts-alice feed-post --body 'hello' --via <S1-ID> --retention-seconds 3600 --max-spend 100
cargo run --locked -- node-ctl --node-root /tmp/ts-bob feed-follow --publisher <ALICE-ID> --hosts <S1-ID>
cargo run --locked -- node-ctl --node-root /tmp/ts-bob feed-read --max-spend 100
cargo test --locked --test journey_process
```

Credits come from the server (`grant`, or earned with `fulfil` when its `policy.json` has `credit.wanted`). Every paid
command needs `--max-spend`. The full walkthrough and the acceptance evidence are in
[docs_technical/client-journey](client-journey/ACCEPTANCE.md).

## Discovery: finding servers by signed records

A node root whose `node.json` has `"discovery":{}` is an indexer. Servers sign their address records and index them at
each other; a client configured with one server finds and reaches the others (see `talksphere help discovery`):

```sh
echo '{"version":1,"discovery":{}}' > indexer.json
cargo run --locked -- node-init --node-root /tmp/ts-a --config indexer.json
cargo run --locked -- node-init --node-root /tmp/ts-b --config indexer.json
cargo run --locked -- serve --node-root /tmp/ts-a --listen 127.0.0.1:7201 &
cargo run --locked -- serve --node-root /tmp/ts-b --listen 127.0.0.1:7202 --contact '<A-ID>?address=127.0.0.1&port=7201' &
cargo run --locked -- node-ctl --node-root /tmp/ts-b discovery-publish --via <A-ID> --max-spend 10
cargo run --locked -- node-ctl --node-root /tmp/ts-a fetch --contact <B-ID>
cargo run --locked -- node-ctl --node-root /tmp/ts-client discovery-resolve --identity <B-ID> --via <A-ID> --max-spend 5
cargo run --locked -- node-ctl --node-root /tmp/ts-client discovery-lookup --identity <C-ID> --via <A-ID> --max-spend 10
cargo test --locked --test discovery_process
```

The indexers need credits for each other and for the client (`grant`, or earned). The full walkthrough is in
[docs_technical/discovery](discovery/WALKTHROUGH.md) and the evidence in the
[Discovery acceptance](../src/modules/discovery/ACCEPTANCE.md).

## Public file sharing

A node root whose `node.json` has `"files":{}` hosts immutable public shares; any node downloads them, verifying every piece
(see `talksphere help files`). As with torrents, a share has no practical size limit: a version 2 share (the default)
records one hash-tree root per file, every 4 MiB request carries a proof that its pieces belong to that root, and an
interrupted download resumes with only the missing pieces, from the same or other hosts.

```sh
echo '{"version":1,"files":{}}' > host.json
cargo run --locked -- node-init --node-root /tmp/ts-host --config host.json
cargo run --locked -- serve --node-root /tmp/ts-host --listen 127.0.0.1:7301 &
cargo run --locked -- node-ctl --node-root /tmp/ts-host files-share --path ./my-folder
cargo run --locked -- node-ctl --node-root /tmp/ts-client files-download --share <SHARE-ID> --via <HOST-ID> --max-spend 50000 --output ./downloaded
cargo run --locked -- node-ctl --node-root /tmp/ts-client files    # progress, from another terminal
cargo test --locked --test files_process
```

Hosts serve files where they are (`--copy` stores a copy) and withdraw a share whose file changes. The default price is
one credit per MiB, and the downloader needs credits at the host (`grant`, or earned). An identity the host does not trust
may run one download at a time there. Throughput between two local nodes is about 1.5 MiB/s on a 2015 laptop (a
4 GiB share took 45 minutes), bounded by per-request copying, hashing and durable writes. See the
[walkthrough](files/WALKTHROUGH.md), the [large shares plan](../plans/19_Large_file_sharing/PLAN.md) and the
[acceptance evidence](../src/modules/file_sharing/ACCEPTANCE.md).

## Computation

A node root whose `node.json` has `"computation":{}` sells time-bounded JavaScript evaluation to identities it trusts;
any node can buy it and check a result by running it again locally (see `talksphere help computation`). The requester
reserves the maximum price for its time limit and pays for the measured time: by default one credit per second, at least
one, for up to 10 seconds and 64 KiB of source and result.

```sh
echo '{"version":1,"computation":{}}' > provider.json
cargo run --locked -- node-init --node-root /tmp/ts-provider --config provider.json
cargo run --locked -- serve --node-root /tmp/ts-provider --listen 127.0.0.1:7361 &
cargo run --locked -- node-ctl --node-root /tmp/ts-provider trust --peer <CLIENT-ID> --millionths 1
cargo run --locked -- node-ctl --node-root /tmp/ts-client compute --via <PROVIDER-ID> --source '6*7' --max-ms 1000 --max-spend 1
cargo run --locked -- node-ctl --node-root /tmp/ts-client compute-check --operation <OPERATION> --deterministic
cargo test --locked --test computation_process
```

Each computation runs in its own worker process with no file, network or timer access, its own CPU, memory and file
limits, and a kill at the deadline. That is defence in depth, not a sandbox: a provider runs code only for requesters
whose local trust reaches `minimumTrust`, and paying is not enough. A provider crash never runs a source twice. See the
[walkthrough](computation/WALKTHROUGH.md), the [module guide](../src/modules/computation/README.md) and the
[acceptance evidence](../src/modules/computation/ACCEPTANCE.md).

## Node API: applications driving their node

A node root whose `node.json` has a `nodeApi` section serves the standard CR2SE Node API on a loopback address: a local
application (a UI client or an agent) opens a session with a client token and then connects to peers, reads their
Boards, invokes services within its spending allowance and moves large values through blobs (see
`talksphere help node-api`). Without the section nothing listens.

```sh
echo '{"version":1,"nodeApi":{"listen":"127.0.0.1:7372","clients":{"ui":{"spending":100,"perRequest":10}}}}' > client.json
cargo run --locked -- node-init --node-root /tmp/ts-app --config client.json
cargo run --locked -- node-api-token --node-root /tmp/ts-app --client ui --create ./ui.token
cargo run --locked -- serve --node-root /tmp/ts-app --contact <PROVIDER-CONTACT> &
echo '{"operation":"connection.open","address":"127.0.0.1","port":7371,"expected_peer_id":"<PROVIDER-ID>"}' \
  | cargo run --locked --example node_api_client -- 127.0.0.1:7372 ./ui.token
cargo test --locked --test node_api_process
```

`node-ctl` stays the operator's own interface. See the [walkthrough](node-api/WALKTHROUGH.md), the
[module guide](../src/modules/node_api/README.md) and the [acceptance evidence](../src/modules/node_api/ACCEPTANCE.md).

## Native Storage exercise

Run the bounded Linux exercise over authenticated loopback. It stores and
retrieves a detached object across provider reopen, runs one paid byte check,
renews and removes the lease, and compares both local account views.

```sh
cargo run --locked -- help storage
cargo run --locked --example storage -- run
cargo test --locked --example storage
```

The test suite covers a separate provider process, provider-opened wanted
work and recovery of encrypted bytes from an independent provider.
See the [Storage exercise guide](storage/EXERCISE.md).

## Messaging exercise

Run the bounded Linux exercise over authenticated loopback with four nodes (sender, recipient and two providers): paid replicas,
recovery with decryption through a protected identity, one delivery of two replicas, a paid byte check, renewal and a removal that
releases credits once.

```sh
cargo run --locked -- help messaging
cargo run --locked --example messaging -- run
cargo test --locked --example messaging
```

See the [Messaging exercise guide](messaging/EXERCISE.md).

## Hosted pages exercise

Run the bounded Linux exercise over authenticated loopback with four nodes (two hosts, a publisher that only dials out and a reader): the same signed page stored at both hosts at exact prices, read and verified with the publisher
offline and from one host alone, a newer page encrypted for one reader, the best-known version across hosts, renewal, a paid byte check and a removal that releases credits once.

```sh
cargo run --locked -- help pages
cargo run --locked --example pages -- run
cargo test --locked --example pages
```

See the [hosted pages exercise guide](pages/EXERCISE.md).

## Public feeds exercise

Run the bounded Linux exercise over authenticated loopback with five nodes (two hosts, a direct publisher that serves its own feed, a publisher that only dials out and a reader): paid fixed-price pages read and checked
locally, signed posts stored at two hosts and read with the publisher offline, a restricted post that only its audience can open, finite read budgets and one merged newest-first view of both delivery modes.

```sh
cargo run --locked -- help feeds
cargo run --locked --example feeds -- run
cargo test --locked --example feeds
cargo test --locked --lib modules::public_feeds
```

See the [public feeds exercise guide](feeds/EXERCISE.md) and the [module guide](../src/modules/public_feeds/README.md).

## Local Services exercise

Run `cargo run --locked --example services` for an explicitly installed custom text
handler using real Board/Ledger contracts: it prints `price=7, remaining=93`.
Use `cargo run --locked -- help services` or
`cargo run --locked --example services -- --help` for details;
`cargo test --locked --example services` checks the complete example.
This demonstration uses volatile stores and starts fresh on every run; it opens
no network connection. Protected-store recovery is exercised independently by
`cargo test --locked modules::services::recovery_tests`. See the
[Services guide](../src/modules/services/README.md) for ownership and recovery rules.
