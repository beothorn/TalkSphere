# TalkSphere demo

A self-contained, isolated demo: real `talksphere serve` nodes in Docker Compose, a swarm of clients that keep using every
feature, and a live dashboard. Nothing here runs on your host except Docker, and nothing leaves the private compose network.
It is a demonstration of the PoC, not a benchmark or a security review.

## Run it

```sh
cd demo
docker compose up --build            # first build compiles the node (a few minutes)
```

Open **http://localhost:8080** for the dashboard (it refreshes every 3 s; `/summary.json` has the data). The `monitor`
container also prints the same table every 15 s: `docker compose logs -f monitor`.

```sh
docker compose up --build --scale client=16     # more clients
THINK=0.5 docker compose up                     # clients act faster (mean seconds between operations)
DEMO_SECONDS=300 docker compose up              # clients stop after five minutes
docker compose logs -f client                   # what the clients are doing
docker compose down -v                          # stop and wipe every node, key and credit
```

The image build uses host networking so package and crate downloads do not depend on Docker's container DNS. The nodes need about 2 GB of image and a few hundred MB of RAM. Everything is created fresh on `up` and kept in named volumes
until `down -v`: stopping with Ctrl-C and starting again keeps balances, leases and keys.

## Who is who

| Container | Address | Role |
|---|---|---|
| `alice` | 10.10.0.11 | Public File Sharing host; queues **wanted** objects clients earn credits for; indexes her address and share at carol |
| `carol` | 10.10.0.12 | The hub: **Discovery**, **Messaging**, **hosted pages and feed posts**, a direct **feed**, **Computation** (JavaScript, 2 s limit) and the issuer of the credits that pay erin; charges a transfer fee of 2 |
| `dave` | 10.10.0.13 | A plain paid **Storage** provider |
| `erin` | 10.10.0.14 | A **shop**: Storage paid in carol's credits, settled by a signed transfer |
| `client` x 8 | dynamic | Outbound-only nodes that fund themselves from the providers and keep using everything |
| `app` | dynamic | A local application driving its own node through the **Node API** with the independent Python client |
| `monitor` | dynamic, port 8080 | The dashboard |

Each provider is a real node with its own identity, keys, ledger and persistent root (a volume). Credits are finite and
issuer-separated: every provider grants each new client 10,000,000,000 of *its own* credits, and each client records and trusts
them. Peer policy is the node's own: a client no provider trusts is refused.

## What the clients do

Each client picks weighted random operations (about one every two seconds) and records every outcome:

| Feature | Operations |
|---|---|
| Storage | paid store (plain and sealed to the client's own key), retrieve, byte check, renew, remove; a store with a budget far too small; a retrieve of a lease that does not exist |
| Wanted role reversal | keep one of alice's wanted objects and earn her credits |
| Third-party settlement | store at erin, paid in carol's credits: the fee is learned from a declined quote, then one signed transfer settles it |
| Messaging | send an encrypted, signed message to another client through carol; discover and read the inbox |
| Hosted publications | publish a page with an asset; fetch another publisher's page; post to a hosted feed; follow and read feeds |
| Discovery | resolve alice's signed address record at carol |
| Public File Sharing | locate alice's share through carol's index and download and verify it from alice |
| Computation | a result, a language error and a time limit, at metered prices |
| Node API | `app` connects, reads a Board and a definition, runs a computation, stores a blob and reads a balance |
| Recovery | **device loss** (back up, delete the node, restore it on a fresh root, carry on) and **crash recovery** (kill -9 the process and restart it) |

Because everything is random and concurrent, you will also see the honest failure outcomes on the dashboard: `unknown_outcome`
when a crash or lost reply leaves a paid operation uncertain (never retried), `insufficient` for the underfunded store, and
`skipped` when a client had nothing to act on yet.

## Try things yourself

Every container has the `talksphere` binary. Look inside a provider while the swarm runs:

```sh
docker compose exec dave talksphere node-ctl --node-root /data/dave status
docker compose exec carol talksphere node-ctl --node-root /data/carol policy-show
docker compose exec alice talksphere node-ctl --node-root /data/alice leases
docker compose stop dave          # a provider disappears; watch the failures and recoveries
docker compose start dave
docker compose kill -s KILL carol # an abrupt crash; the node recovers its durable state on restart
docker compose start carol
```

## How it is built

- [`Dockerfile`](Dockerfile): a release build of the repository's node (the test hooks are debug-only, so they are off) and a
  slim runtime with Python 3. [`Dockerfile.dockerignore`](Dockerfile.dockerignore) keeps `target/`, `.git/` and local state out.
- [`lib/provider.py`](lib/provider.py), [`lib/client.py`](lib/client.py), [`lib/app.py`](lib/app.py): drivers that only call
  the `talksphere` command line, like an operator. They contain no protocol code.
- [`lib/monitor.py`](lib/monitor.py): the dashboard. Clients append results to a shared volume; providers publish their IDs,
  funding markers and status there. That volume is only demo plumbing: nodes talk to each other over the compose network.
- The Node API client is [`interop/python/node_api_client.py`](../interop/python/node_api_client.py), written from the
  specification.

See the [PoC report](../docs_technical/poc/REPORT.md) for what the PoC proves and its [known limits](../docs_technical/poc/REPORT.md#known-limits).
Run in a sandbox: it builds and runs a Rust node in your Docker.
