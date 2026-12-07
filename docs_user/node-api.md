# Node API

The Node API lets your own program (an app with a screen, a bot, an agent) use your node. It is the standard CR2SE local
interface: one JSON object per line over TCP, only on your own computer. It is off unless you turn it on.

Continue from [Getting started](getting-started.md).

## Turn it on

Name each application in `node.json`, with the most it may spend in total and per request.

```bash
cat > ~/ts/app.json <<'JSON'
{"version":1,"nodeApi":{"listen":"127.0.0.1:7372","clients":{"my-app":{"spending":100,"perRequest":10}}}}
JSON
APP=$(talksphere node-init --node-root ~/ts/app --config ~/ts/app.json)
talksphere node-api-token --node-root ~/ts/app --client my-app --create ~/ts/my-app.token
talksphere serve --node-root ~/ts/app > ~/ts/app.log 2>&1 &
APP_PID=$!
sleep 1
```

The token file is the application's password. Revoke it with `node-api-token --client my-app --revoke`.

## Try it

The repository has a small client in Python. Run this from a copy of the repository.

```bash
python3 interop/python/node_api_client.py 127.0.0.1:7372 ~/ts/my-app.token <<JSON
{"operation":"connection.open","address":"127.0.0.1","port":7000,"expected_peer_id":"$SERVER"}
@save C result.connection_id
{"operation":"board.get","connection_id":"{{C}}"}
{"operation":"ledger.balance","connection_id":"{{C}}"}
JSON
```

`board.get` lists what the server offers. Other operations buy services (`service.invoke`), move large data (`blob.*`)
and transfer credits (`ledger.*`). The full message format is in the
[CR2SE Node API specification](https://github.com/beothorn/CR2SE/tree/main/modules/node-api), and a longer example is
in the [technical walkthrough](../docs_technical/node-api/WALKTHROUGH.md).

```bash
kill $APP_PID
```
