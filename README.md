# TalkSphere

## What is TalkSphere?

TalkSphere is a server and command line tool for social features without ads or a central company. You run a **node**.
Nodes store files for each other, carry private messages, host small websites and posts, and share files, and they pay
each other in credits that each provider issues itself.

It implements the [CR2SE](https://github.com/beothorn/CR2SE) protocol.

> **TalkSphere is a proof of concept for Linux.** It has not been security audited. Messages and files stored with
> `--encrypt` are encrypted, but other traffic between nodes is **not** hidden from the network. There is no graphical
> app yet.

## Quickstart

[Install](#install) it, then paste this into a terminal. It starts a server and a user on your computer, stores a file
and gets it back.

```bash
mkdir -p ~/ts-demo && cd ~/ts-demo
echo '{"version":1,"credits":{"issuance":1000000000}}' > server.json
SERVER=$(talksphere node-init --node-root server --config server.json)
ME=$(talksphere node-init --node-root me)
CONTACT="$SERVER?address=127.0.0.1&port=7000"

talksphere serve --node-root server --listen 127.0.0.1:7000 > server.log 2>&1 &
sleep 1
talksphere serve --node-root me --contact "$CONTACT" > me.log 2>&1 &
sleep 2

# The server gives you credits, and you record them.
talksphere node-ctl --node-root server grant --peer "$ME" --amount 1000000
talksphere node-ctl --node-root server trust --peer "$ME" --millionths 1
talksphere node-ctl --node-root me own --peer "$SERVER" --amount 1000000
talksphere node-ctl --node-root me trust --peer "$SERVER" --millionths 1

echo "hello TalkSphere" > hello.txt
talksphere node-ctl --node-root me fetch --contact "$CONTACT" > /dev/null
talksphere node-ctl --node-root me store --contact "$CONTACT" --file hello.txt \
  --retention-seconds 600 --max-spend 100000 --encrypt
LEASE=$(talksphere node-ctl --node-root me leases | grep -o '"leaseId": *"[^"]*"' | cut -d'"' -f4)
talksphere node-ctl --node-root me retrieve --lease "$LEASE" --max-spend 100000 --output hello.back
cat hello.back
```

Stop both nodes with:

```bash
kill %1 %2
```

## Install

You need Linux and [Rust](https://rustup.rs). Then:

```bash
cargo install --locked --git https://github.com/beothorn/TalkSphere
```

This puts `talksphere` in `~/.cargo/bin`. Check it with `talksphere --version`. Run the same command with `--force` to
update.

## Install with Docker

On a server with Docker, one command starts a node that others can connect to on port 7000:

```bash
docker run -d --name talksphere --restart unless-stopped -p 7000:7000 -v talksphere:/data ghcr.io/beothorn/talksphere
```

Get its ID and check on it:

```bash
docker logs talksphere
```

```bash
docker exec talksphere ctl status
```

To build the image yourself instead, clone the repository and run `docker compose up -d --build`. More in
[Run a server](docs_user/server.md).

## Learn more

- **[User guide](docs_user/README.md)**: every feature, with examples.
  [Storage](docs_user/storage.md) ·
  [Messages](docs_user/messaging.md) ·
  [Pages](docs_user/pages.md) ·
  [Feeds](docs_user/feeds.md) ·
  [File sharing](docs_user/files.md) ·
  [Server](docs_user/server.md)
- [Demo](demo/README.md): a whole network with many simulated users, in Docker.
- [Technical docs](docs_technical/README.md): internals, advanced usage, building and testing.
- [Contributing](AGENTS.md) · [Roadmap](plans/PLAN.md)
