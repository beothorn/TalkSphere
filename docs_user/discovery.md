# Discovery

You know someone's ID but not their address. A server publishes a signed **address record** at an *indexer* (a server
with `"discovery":{}`), and others look it up there.

Continue from [Getting started](getting-started.md). The setup's server is the indexer; now add a second server.

## Add a second server and publish its address

```bash
SECOND=$(talksphere node-init --node-root ~/ts/second)
talksphere serve --node-root ~/ts/second --listen 127.0.0.1:7001 --contact "$SERVER_AT" > ~/ts/second.log 2>&1 &
SECOND_PID=$!
sleep 2
# The second server pays the indexer for keeping its record.
server grant --peer "$SECOND" --amount 100
server trust --peer "$SECOND" --millionths 1
talksphere node-ctl --node-root ~/ts/second own --peer "$SERVER" --amount 100
talksphere node-ctl --node-root ~/ts/second trust --peer "$SERVER" --millionths 1

talksphere node-ctl --node-root ~/ts/second discovery-publish --via "$SERVER" --max-spend 10
```

A server listening on `0.0.0.0` must say which address to publish: add `--endpoints 203.0.113.5:7000`.

## Look it up

```bash
alice discovery-resolve --identity "$SECOND" --via "$SERVER" --max-spend 10
```

`discovery-lookup` does the same but follows referrals to other indexers. A record is only a claim: TalkSphere still
verifies the ID when it connects.

```bash
kill $SECOND_PID
```
