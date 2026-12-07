# Client journey walkthrough

The exact commands of the [client journey](../../plans/14_Client_journey/PLAN.md) for one server and two clients that only
connect outward, with the output of a real run on 2026-11-26. Identifiers, times and placement IDs differ on every run. The
same sequence is the reference for the Android client: every step is one CR2SE requester operation, and nothing here depends on
TalkSphere internals beyond `node.json`, `policy.json` and `node-ctl`.

The whole walkthrough runs unattended, and was run to produce the output below:

```bash
cargo build --locked
docs_technical/client-journey/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
```

It starts the server on `127.0.0.1:7151` and the clients without a reachable listener, and stops all three on exit. The tests
in `tests/journey_process.rs` run the same flows with two servers, restarts, loss and failures.

## 1. Create the nodes

The server provides Messaging and Hosted Publications with profile defaults, and its `policy.json` pays 200 credits for each
object a client holds (`credit.wanted`), keeps one replica of what it hosts, and releases half of a placement's payments on an
early removal. The clients use the default `node.json`: they provide only the Storage the server wants.

```sh
echo '{"version":1,"messaging":{},"hostedPublications":{}}' > server.json
talksphere node-init --node-root s1 --config server.json
cp policy.json s1/policy.json
talksphere node-init --node-root alice
talksphere node-init --node-root bob
talksphere serve --node-root s1 --listen 127.0.0.1:7151 &
talksphere serve --node-root alice --listen 127.0.0.1:0 --contact '<S1-ID>?address=127.0.0.1&port=7151' &
talksphere serve --node-root bob --listen 127.0.0.1:0 --contact '<S1-ID>?address=127.0.0.1&port=7151' &
```

The `policy.json` used:

```json
{"version":1,"credit":{"releasePercent":50,"wanted":{"creditsPerObject":200,"maximumObjectBytes":4096,"retentionSeconds":3600}},
 "redundancy":{"target":1,"checkSeconds":600,"renewBeforeSeconds":600,"maxSpend":1000,"retrySeconds":5},
 "trust":{"contribution":200000,"ceiling":600000}}
```

## 2. Earn credits by holding the server's data

Each client trusts the server (`trust --peer <S1-ID> --millionths 1`) and offers to hold one object. Nothing is granted: the
200 credits are earned.

```text
$ talksphere node-ctl --node-root s1 wanted-add --file obj-alice
{
  "queued": 1
}
```

```text
$ talksphere node-ctl --node-root alice fulfil --contact cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ
{
  "balance": {
    "issued": 0,
    "owned": 200,
    "peer": "cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ",
    "trust": 1
  },
  "fulfilled": true,
  "publisher": "cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ"
}
```

## 3. Exchange an encrypted message

Bob shares his credential out of band (a QR code on a phone); Alice's node verifies it for Bob's ID before encrypting to it.

```text
$ talksphere node-ctl --node-root alice message-send --to cr2se:I6PQ2NTFF3DAQK3X4ZOZEJBOQXIDNLP5HVM63JMOCCDNFGT2O54Q --credential bob.credential --file note.txt --via cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ --retention-seconds 3600 --max-spend 100
{
  "messageId": "723630d6a3eeca82941388318a428fa07aa37918c8f17c15bc292fae6fde9ae4",
  "servers": [
    {
      "acceptedAt": 1795680424,
      "expiresAt": 1795684024,
      "placementId": "65be5e0f1d2d98904d45e70196788b13fad7e1f8b9a7adc17c6d1f42af9a0e20",
      "price": 1,
      "server": "cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ"
    }
  ],
  "to": "cr2se:I6PQ2NTFF3DAQK3X4ZOZEJBOQXIDNLP5HVM63JMOCCDNFGT2O54Q"
}
```

```text
$ talksphere node-ctl --node-root bob message-inbox --via cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ --max-spend 10
{
  "failures": [],
  "messages": [
    {
      "createdAt": 1795680424,
      "expiresAt": 1795684024,
      "messageId": "723630d6a3eeca82941388318a428fa07aa37918c8f17c15bc292fae6fde9ae4",
      "payloadBytes": 119,
      "placementId": "65be5e0f1d2d98904d45e70196788b13fad7e1f8b9a7adc17c6d1f42af9a0e20",
      "read": false,
      "sender": "cr2se:H6IW5WQYKXQMSRZ3HIZF72BRMUODFK2KGXHGQT4LOCIMTVIA5YCA",
      "server": "cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ"
    }
  ]
}
```

```text
$ talksphere node-ctl --node-root bob message-read --message 723630d6a3eeca82941388318a428fa07aa37918c8f17c15bc292fae6fde9ae4 --output note.read --max-spend 100
{
  "createdAt": 1795680424,
  "data": "14 bytes written to the output file",
  "duplicate": false,
  "messageId": "723630d6a3eeca82941388318a428fa07aa37918c8f17c15bc292fae6fde9ae4",
  "price": 1,
  "sender": "cr2se:H6IW5WQYKXQMSRZ3HIZF72BRMUODFK2KGXHGQT4LOCIMTVIA5YCA",
  "server": "cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ"
}
```

```text
$ cat note.read
Lunch at noon?
```

The plaintext only reaches `note.read`; the reply says how many bytes were written.

## 4. Publish and read a profile page

```text
$ talksphere node-ctl --node-root alice page-publish --dir site --via cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ --retention-seconds 3600 --max-spend 100
{
  "hosts": [
    {
      "host": "cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ",
      "price": 3,
      "stored": 2
    }
  ],
  "publicationId": "5d0c7a8ac5bbe3572dcd3c9300c3eb3c4ed02c92d17b2636a9613ea3776e32c5",
  "resources": 1,
  "sequence": 1795680426
}
```

```text
$ talksphere node-ctl --node-root bob page-get --publisher cr2se:H6IW5WQYKXQMSRZ3HIZF72BRMUODFK2KGXHGQT4LOCIMTVIA5YCA --via cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ --output alice-page --max-spend 100
{
  "complete": true,
  "equivocating": false,
  "failures": [],
  "missing": [],
  "publicationId": "5d0c7a8ac5bbe3572dcd3c9300c3eb3c4ed02c92d17b2636a9613ea3776e32c5",
  "publisher": "cr2se:H6IW5WQYKXQMSRZ3HIZF72BRMUODFK2KGXHGQT4LOCIMTVIA5YCA",
  "rejected": [],
  "resources": "1 files written to the output directory",
  "sequence": 1795680426,
  "spent": 3
}
```

## 5. Post to and read a feed

```sh
talksphere node-ctl --node-root alice feed-post --body 'First post from a phone' --via <S1-ID> --retention-seconds 3600 --max-spend 100
talksphere node-ctl --node-root bob feed-follow --publisher <ALICE-ID> --hosts <S1-ID>
```

```text
$ talksphere node-ctl --node-root bob feed-read --max-spend 100
{
  "conflicts": [],
  "following": [
    "cr2se:H6IW5WQYKXQMSRZ3HIZF72BRMUODFK2KGXHGQT4LOCIMTVIA5YCA"
  ],
  "posts": [
    {
      "attachments": [],
      "body": "First post from a phone",
      "messageId": "141506106858d440bde0102399501c5f957c9a0109e74e32dc9002f18a773377",
      "publishedAt": 1795680431,
      "publisher": "cr2se:H6IW5WQYKXQMSRZ3HIZF72BRMUODFK2KGXHGQT4LOCIMTVIA5YCA",
      "sightings": 1
    }
  ],
  "sources": [
    {
      "failedHosts": 0,
      "posts": 1,
      "publisher": "cr2se:H6IW5WQYKXQMSRZ3HIZF72BRMUODFK2KGXHGQT4LOCIMTVIA5YCA",
      "recorded": true,
      "sequenceConflicts": [],
      "source": "hosted",
      "spent": 2
    }
  ]
}
```

## 6. What the server keeps and what everything cost

The server protects what it hosts as sealed replica items for contributing clients; the read message is no longer protected,
Alice's page (two publications) and post are (`items` abbreviated to the first):

```text
$ talksphere node-ctl --node-root s1 replicas
{
  "holders": [],
  "items": [
    { "confirmed": 0, "sealedBytes": 825, "state": "not redundant", "target": 1, "targetMet": false, ... },
    ...
  ],
  "protected": [
    { "backupBytes": 784, "parts": ["2a79a699..."], "source": "hostedPublications", ... },
    { "backupBytes": 907, "parts": ["93873de7..."], "source": "hostedPublications", ... },
    { "backupBytes": 916, "parts": ["3662b81f..."], "source": "hostedPublications", ... }
  ],
  "target": 1
}
```

The next client that runs `fulfil` receives one of them and earns again. Alice spent exactly what each reply reported:
200 − 1 (message) − 3 (page) − 2 (post) = 194.

```text
$ talksphere node-ctl --node-root alice balance --peer cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ
{
  "issued": 0,
  "owned": 194,
  "peer": "cr2se:P2RPQFZI2WZ42UCE4FGWYCODA3B6BI4VJC7PSOPHLNSE2OP4EQKQ",
  "trust": 1
}
```

## Continue from here

- `message-status`, `message-renew` and `message-remove` manage a sent copy (removal releases credits once, mirrored in the
  sender's record); `messages` lists everything without network traffic.
- `page-publish --readers FILES` and `feed-post --readers FILES` restrict content to verified credentials.
- `outcomes --unknown` lists operations whose reply was lost; they are never retried silently.
- `talksphere help journey` and `talksphere help node-ctl` describe every command and option.
