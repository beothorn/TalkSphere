# Pages

Publish a small website from a folder. You sign it, servers host it, and readers can verify it is really yours, even
while you are offline.

A page has at most 32 files of 16384 bytes each, and `index.html` is the front page.

Continue from [Getting started](getting-started.md).

## Publish

```bash
mkdir -p ~/ts/site
echo "<h1>Alice's page</h1>" > ~/ts/site/index.html
alice page-publish --dir ~/ts/site --via "$SERVER" --retention-seconds 3600 --max-spend 1000
```

## Read

```bash
bob page-get --publisher "$ALICE" --via "$SERVER" --output ~/ts/alice-page --max-spend 1000
cat ~/ts/alice-page/index.html
```

`--output` must be a new folder. If you ask several servers, you get the newest version any of them has.

## Update it

Edit the files and publish again.

```bash
echo "<h1>Alice's page, updated</h1>" > ~/ts/site/index.html
alice page-publish --dir ~/ts/site --via "$SERVER" --retention-seconds 3600 --max-spend 1000
bob page-get --publisher "$ALICE" --via "$SERVER" --output ~/ts/alice-page-2 --max-spend 1000
cat ~/ts/alice-page-2/index.html
```

## A page only some people can read

Give the readers' [credentials](messaging.md#1-get-the-recipients-credential).

```bash
bob credential > ~/ts/bob.credential
alice page-publish --dir ~/ts/site --via "$SERVER" --retention-seconds 3600 --max-spend 2000 \
  --readers ~/ts/bob.credential
```
