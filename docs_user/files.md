# File sharing

Share a file or a whole folder. People download it by its **share ID**, every piece is verified, and an interrupted
download continues where it stopped. Shares are **public**: anyone with the ID can buy them from the host.

Continue from [Getting started](getting-started.md). Here the server hosts and Alice downloads.

## Share

```bash
mkdir -p ~/ts/photos
echo "holiday" > ~/ts/photos/readme.txt
head -c 200000 /dev/urandom > ~/ts/photos/picture.bin
server files-share --path ~/ts/photos
SHARE=$(server files | field share)
```

Files are served from where they are. If one changes, the share is withdrawn; add `--copy` to keep a copy instead.

## Download

```bash
alice files-download --share "$SHARE" --via "$SERVER" --max-spend 100 --output ~/ts/downloaded
ls ~/ts/downloaded
```

The default price is one credit per MiB. Run the same command again to resume. `alice files` shows progress.

## Stop sharing

```bash
server files-withdraw --share "$SHARE"
```

To let people find hosts of a share without knowing their address, see [Discovery](discovery.md): the host runs
`files-publish` and the downloader uses `files-download --locate`.
