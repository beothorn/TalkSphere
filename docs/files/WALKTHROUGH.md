# Public File Sharing walkthrough

An indexer, two hosts and one outbound-only client on one machine. Both hosts share the same directory tree, publish their
address and share records at the indexer, and the client configured only with the indexer locates and downloads it.

Run it from the repository root after `cargo build --locked`:

```sh
docs/files/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
```

Identities, IDs and times differ on every run. The output below is from a real run with the temporary directory removed
from paths. What to notice:

- `files-share` prints the share ID and its files; both hosts compute the same ID from the same bytes.
- A host's signed record is indexed for 2 credits and the catalog page costs 1.
- The first download stops at its spending bound of 80 after the manifest and one 16 KiB piece (64 credits); the second
  resumes, takes pieces from both hosts and extracts the verified tree into a new directory.

```text
$ talksphere node-ctl --node-root a files-share --path share
{
  "files": [
    {
      "bytes": 40000,
      "path": [
        "docs",
        "big.txt"
      ]
    },
    {
      "bytes": 26,
      "path": [
        "readme.txt"
      ]
    }
  ],
  "manifestBytes": 274,
  "share": "fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec"
}

$ talksphere node-ctl --node-root a files-publish --share fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec --via cr2se:4FRSM67WX2UGRHGOWJVPW5ZO4UZ57PVSCAG34FCX6FY62O6GHTUQ --max-spend 10
{
  "hosts": [
    {
      "host": "cr2se:4FRSM67WX2UGRHGOWJVPW5ZO4UZ57PVSCAG34FCX6FY62O6GHTUQ",
      "indexId": "abdd6bc30e8306aa9e1f84768dc1b6c31a00d39705ba433d06c07cca29eb2c7d",
      "price": 2,
      "storedUntil": 1796592752
    }
  ],
  "sequence": 1,
  "share": "fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec"
}

$ talksphere node-ctl --node-root b files-publish --share fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec --via cr2se:4FRSM67WX2UGRHGOWJVPW5ZO4UZ57PVSCAG34FCX6FY62O6GHTUQ --max-spend 10
{
  "hosts": [
    {
      "host": "cr2se:4FRSM67WX2UGRHGOWJVPW5ZO4UZ57PVSCAG34FCX6FY62O6GHTUQ",
      "indexId": "ff4e253a60f791f9e36dd061938dde559494c462da9558d5f9a3cca182173152",
      "price": 2,
      "storedUntil": 1796592753
    }
  ],
  "sequence": 1,
  "share": "fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec"
}

$ talksphere node-ctl --node-root k files-catalog --via cr2se:ILDPA2A5PNLSHQE5SM4JPKUA5E67GUPUXIW345YQFLWY3U47CBQQ?address=127.0.0.1&port=7352 --max-spend 5
{
  "host": "cr2se:ILDPA2A5PNLSHQE5SM4JPKUA5E67GUPUXIW345YQFLWY3U47CBQQ",
  "more": false,
  "price": 1,
  "shares": [
    {
      "expiresAt": 1796592752,
      "share": "fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec"
    }
  ]
}

$ talksphere node-ctl --node-root k files-download --share fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec --locate --indexers cr2se:4FRSM67WX2UGRHGOWJVPW5ZO4UZ57PVSCAG34FCX6FY62O6GHTUQ --max-spend 80
{
  "complete": false,
  "extractedFiles": null,
  "hosts": [
    {
      "dropped": "spending_bound",
      "host": "cr2se:5SOKKJF47I52CSCQNTMR25EJPAUT4WDVIUGZV4COW5OBINK4OLLA",
      "spent": 66
    },
    {
      "dropped": "spending_bound",
      "host": "cr2se:ILDPA2A5PNLSHQE5SM4JPKUA5E67GUPUXIW345YQFLWY3U47CBQQ",
      "spent": 0
    }
  ],
  "locateSpent": 3,
  "missingPieces": 3,
  "share": "fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec",
  "spent": 69,
  "storedPieces": 1,
  "uncertainPieces": 0
}

$ talksphere node-ctl --node-root k files-download --share fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec --locate --indexers cr2se:4FRSM67WX2UGRHGOWJVPW5ZO4UZ57PVSCAG34FCX6FY62O6GHTUQ --max-spend 400 --output downloaded
{
  "complete": true,
  "extractedFiles": 2,
  "hosts": [
    {
      "dropped": null,
      "host": "cr2se:5SOKKJF47I52CSCQNTMR25EJPAUT4WDVIUGZV4COW5OBINK4OLLA",
      "spent": 65
    },
    {
      "dropped": null,
      "host": "cr2se:ILDPA2A5PNLSHQE5SM4JPKUA5E67GUPUXIW345YQFLWY3U47CBQQ",
      "spent": 29
    }
  ],
  "locateSpent": 3,
  "missingPieces": 0,
  "share": "fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec",
  "spent": 97,
  "storedPieces": 3,
  "uncertainPieces": 0
}

$ cat downloaded/readme.txt
Hello from a shared tree.

$ talksphere node-ctl --node-root k files
{
  "at": 1795987965,
  "downloads": [
    {
      "missingPieces": 0,
      "share": "fea74118d718dfb782690d1a692587a0029a5123dc350898fd47b706eeb149ec"
    }
  ],
  "hosted": null
}

$ talksphere node-ctl --node-root k balance --peer cr2se:ILDPA2A5PNLSHQE5SM4JPKUA5E67GUPUXIW345YQFLWY3U47CBQQ
{
  "issued": 0,
  "owned": 970,
  "peer": "cr2se:ILDPA2A5PNLSHQE5SM4JPKUA5E67GUPUXIW345YQFLWY3U47CBQQ",
  "trust": 1
}

```
