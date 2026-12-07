# Run a server

A server is a node that others can reach. You need a machine with a reachable IP address and one open TCP port (7000
here).

## With Docker

```sh
docker run -d --name talksphere --restart unless-stopped -p 7000:7000 -v talksphere:/data ghcr.io/beothorn/talksphere
docker logs talksphere
```

The log shows your node ID. Users connect with `ID?address=YOUR_SERVER_IP&port=7000`. The address must be an IP
address, not a host name.

If the image cannot be downloaded, build it from the source instead:

```sh
git clone https://github.com/beothorn/TalkSphere.git
cd TalkSphere
docker compose up -d --build
```

By default the server offers Storage, Messages, Pages and Feeds hosting, Discovery and File sharing.
[Computation](computation.md) is off; add `-e TALKSPHERE_COMPUTATION=yes` when you first create the server to turn it on.

**Everything the server owns, including its secret keys, is in the `talksphere` volume.** Deleting the volume deletes the
server's identity.

The server keeps up to 256 MiB of stored files and may issue 10¹² credits in total.

## Control it

`ctl` is the short form of `node-ctl` inside the container.

```sh
docker exec talksphere ctl status
```

Give a user credits (they tell you their ID):

```sh
docker exec talksphere ctl grant --peer USER_ID --amount 1000000
docker exec talksphere ctl trust --peer USER_ID --millionths 1
```

The user then records them on their own computer:

```sh
talksphere node-ctl --node-root ~/ts/me own --peer SERVER_ID --amount 1000000
talksphere node-ctl --node-root ~/ts/me trust --peer SERVER_ID --millionths 1
```

To share files from the server, copy them into the container first:

```sh
docker cp ./photos talksphere:/data/photos
docker exec talksphere ctl files-share --path /data/photos
```

## Settings

- **Features and prices** (`node.json`) are fixed when the server is first created. To choose your own, mount a file:
  add `-v $PWD/node.json:/config/node.json:ro` to the first `docker run`.
- **Policy** (`policy.json`: limits, starting credits, [earning credits](earning-credits.md)) can change any time:

```sh
docker cp policy.json talksphere:/data/node/policy.json
docker restart talksphere
```

## Update

Your data stays in the volume.

```sh
docker pull ghcr.io/beothorn/talksphere
docker rm -f talksphere
docker run -d --name talksphere --restart unless-stopped -p 7000:7000 -v talksphere:/data ghcr.io/beothorn/talksphere
```

## Back up

The node must be stopped. The backup holds the secret keys, so protect it. See [Backup](backup.md) for what it holds.

```sh
docker stop talksphere
docker run --rm -v talksphere:/data ghcr.io/beothorn/talksphere \
  talksphere node-backup --node-root /data/node --output /data/backup
docker cp talksphere:/data/backup ./talksphere-backup
docker start talksphere
```

## Without Docker

[Install](../README.md#install) TalkSphere, then:

```sh
echo '{"version":1,"credits":{"issuance":1000000000},"messaging":{},"hostedPublications":{},"discovery":{},"files":{}}' > node.json
talksphere node-init --node-root ~/ts/server --config node.json
talksphere serve --node-root ~/ts/server --listen 0.0.0.0:7000
```

Use your system's service manager (for example systemd) to keep it running.
