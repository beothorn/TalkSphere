# Troubleshooting

| You see | What to do |
| --- | --- |
| `the node is not running or its control socket is unreachable` | Start it with `talksphere serve --node-root DIR`, and use the same `DIR`. |
| `control socket could not be bound` | The node folder's path is too long (the limit is about 100 characters). Use a shorter one, such as `~/ts/me`. |
| A request fails and you were not charged | Usually not enough credits, `--max-spend` below the price, or no connection. Check `status` and `balance`. |
| `unknown_outcome` | The connection broke after your request was sent. It may or may not have happened. Check before sending it again. |
| Not enough credits although the server granted them | Both sides must record them: the server with `grant`, you with `own`. See [Credits](credits.md). |
| Cannot connect | The server must be running, its port open, and the contact must use an IP address and the exact ID. |
| Computation is refused | The provider must trust your ID. |
| A new `node-init` is refused | The folder is not empty. Choose a new one; TalkSphere never overwrites a node. |

## Look at the logs

Logs go to standard error. For more detail:

```sh
RUST_LOG=talksphere=debug talksphere serve --node-root ~/ts/me
```

## Command help

```sh
talksphere --help
talksphere help node-ctl
```
