# Getting started

This page creates one server and two users, Alice and Bob, on your computer. Run the blocks in order, in one terminal.
You need TalkSphere [installed](../README.md#install).

## The ideas

- A **node** is one participant. Everything it owns lives in one folder, its *node root*.
- Every node has an **ID** that starts with `cr2se:`. It is public; the keys in the node root are secret.
- A **contact** is an ID plus where to reach it: `ID?address=IP&port=PORT`.
- A **server** accepts connections. A **user** node only connects out, so it works behind a home router.
- Services cost **credits**. Each paid command takes `--max-spend`, the most you accept to pay.
- `talksphere serve` runs a node. `talksphere node-ctl` tells a running node what to do.

## 1. Create the nodes

The server's `node.json` names the optional features it offers and how many credits it may issue in total. Its `policy.json` lets users
[earn credits](earning-credits.md).

```bash
mkdir -p ~/ts
cat > ~/ts/server.json <<'JSON'
{"version":1,"credits":{"issuance":1000000000},"messaging":{},"hostedPublications":{},"discovery":{},"files":{},"computation":{}}
JSON
SERVER=$(talksphere node-init --node-root ~/ts/server --config ~/ts/server.json)
ALICE=$(talksphere node-init --node-root ~/ts/alice)
BOB=$(talksphere node-init --node-root ~/ts/bob)
cat > ~/ts/server/policy.json <<'JSON'
{"version":1,"credit":{"wanted":{"creditsPerObject":200,"maximumObjectBytes":4096,"retentionSeconds":3600}}}
JSON
```

## 2. Start them

```bash
SERVER_AT="$SERVER?address=127.0.0.1&port=7000"
talksphere serve --node-root ~/ts/server --listen 127.0.0.1:7000 > ~/ts/server.log 2>&1 &
SERVER_PID=$!
sleep 1
talksphere serve --node-root ~/ts/alice --contact "$SERVER_AT" > ~/ts/alice.log 2>&1 &
ALICE_PID=$!
talksphere serve --node-root ~/ts/bob --contact "$SERVER_AT" > ~/ts/bob.log 2>&1 &
BOB_PID=$!
sleep 2
```

## 3. Add shortcuts

```bash
server() { talksphere node-ctl --node-root ~/ts/server "$@"; }
alice() { talksphere node-ctl --node-root ~/ts/alice "$@"; }
bob() { talksphere node-ctl --node-root ~/ts/bob "$@"; }
# Print one text field of a JSON reply, for example: alice leases | field leaseId
field() { grep -o "\"$1\": *\"[^\"]*\"" | head -n 1 | cut -d'"' -f4; }
```

## 4. Give Alice and Bob credits

The server issues credits and the user records them. [Credits](credits.md) explains why there are two sides.

```bash
server grant --peer "$ALICE" --amount 1000000
server trust --peer "$ALICE" --millionths 1
alice own --peer "$SERVER" --amount 1000000
alice trust --peer "$SERVER" --millionths 1

server grant --peer "$BOB" --amount 1000000
server trust --peer "$BOB" --millionths 1
bob own --peer "$SERVER" --amount 1000000
bob trust --peer "$SERVER" --millionths 1
```

## 5. Check that it works

```bash
alice status
```

`connections` should be 1 and the server's ID should be listed. Now try [Storage](storage.md) or
[Messages](messaging.md).

## Stop everything

```sh
kill $SERVER_PID $ALICE_PID $BOB_PID
```

The nodes stay in `~/ts`. Starting `talksphere serve` again with the same folders brings them back.
