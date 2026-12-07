# Feeds

Short signed posts that others can follow.

Continue from [Getting started](getting-started.md).

## Post

```bash
alice feed-post --body 'Hello from Alice' --via "$SERVER" --retention-seconds 3600 --max-spend 1000
```

## Follow and read

```bash
bob feed-follow --publisher "$ALICE" --hosts "$SERVER"
bob feed-read --max-spend 1000
```

`feed-read` fetches new posts from everyone you follow and shows them newest first. `--max-spend` limits each source.

```bash
bob feed-show                         # what you already have, free
bob feed-unfollow --publisher "$ALICE"
```

Post text comes from other people: treat it as untrusted.

## More options

- `--readers ~/ts/bob.credential` on `feed-post` makes a post only those people can open.
- `--own-feed` serves your feed from your own node instead of a host. It needs a node that accepts connections and has
  `"feeds":{}` in its `node.json`. Readers follow it with `feed-follow --publisher ID --direct CONTACT`.
