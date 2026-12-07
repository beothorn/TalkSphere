# Public File Sharing walkthrough

An indexer, two hosts and one outbound-only client on one machine. Both hosts share the same directory tree, publish their
address and share records at the indexer, and the client configured only with the indexer locates and downloads it.

Run it from the repository root after `cargo build --locked`:

```sh
docs_technical/files/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
```

Identities, IDs and times differ on every run. The output below is from a real run with the temporary directory removed
from paths. What to notice:

- `files-share` prints the share ID, its files, `manifestVersion` 2 (one piece root per file: 210 bytes here, and about
  the same for a file of any size) and `inPlace` (the files are served where they are). Both hosts compute the same ID.
- A host's signed record is indexed for 2 credits and the catalog page costs 1.
- The first download stops at its spending bound of 5: 3 for the lookups, 1 for the manifest and 1 for one request, which
  returned all three pieces of `big.txt` with their range proof (one credit per MiB, at least one per request).
- `files` shows the progress without contacting anyone: pieces and bytes stored of the total, and no download running.
- The second download fetches only the missing piece and extracts the verified tree into a new directory.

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
  "inPlace": true,
  "manifestBytes": 210,
  "manifestVersion": 2,
  "share": "11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba"
}

$ talksphere node-ctl --node-root a files-publish --share 11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba --via cr2se:UKSGUOMUWPHEQLKTYSRRPLDPLET74U4U5GQWPZCI42DXDNAATS6Q --max-spend 10
{
  "hosts": [
    {
      "host": "cr2se:UKSGUOMUWPHEQLKTYSRRPLDPLET74U4U5GQWPZCI42DXDNAATS6Q",
      "indexId": "9e50092655b4619f5265ea9d0f37ce731910011aae938fe0c278d1077fbf18ff",
      "price": 2,
      "storedUntil": 1796646793
    }
  ],
  "sequence": 1,
  "share": "11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba"
}

$ talksphere node-ctl --node-root b files-publish --share 11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba --via cr2se:UKSGUOMUWPHEQLKTYSRRPLDPLET74U4U5GQWPZCI42DXDNAATS6Q --max-spend 10
{
  "hosts": [
    {
      "host": "cr2se:UKSGUOMUWPHEQLKTYSRRPLDPLET74U4U5GQWPZCI42DXDNAATS6Q",
      "indexId": "cf7989f6c99a5c98080f1c22b135bc4ae6edb6f91c34a67abb119c446c5e5d68",
      "price": 2,
      "storedUntil": 1796646794
    }
  ],
  "sequence": 1,
  "share": "11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba"
}

$ talksphere node-ctl --node-root k files-catalog --via cr2se:4QB22AJORIOANHH2HTKWJHIGKSW4V32TFBM4KFP73ZWIWEYFOC4A?address=127.0.0.1&port=7352 --max-spend 5
{
  "host": "cr2se:4QB22AJORIOANHH2HTKWJHIGKSW4V32TFBM4KFP73ZWIWEYFOC4A",
  "more": false,
  "price": 1,
  "shares": [
    {
      "expiresAt": 1796646793,
      "share": "11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba"
    }
  ]
}

$ talksphere node-ctl --node-root k files-download --share 11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba --locate --indexers cr2se:UKSGUOMUWPHEQLKTYSRRPLDPLET74U4U5GQWPZCI42DXDNAATS6Q --max-spend 5
{
  "complete": false,
  "extractedFiles": null,
  "hosts": [
    {
      "dropped": "spending_bound",
      "host": "cr2se:4QB22AJORIOANHH2HTKWJHIGKSW4V32TFBM4KFP73ZWIWEYFOC4A",
      "spent": 2
    },
    {
      "dropped": "spending_bound",
      "host": "cr2se:2OR5J7QKNCHKGT37LF6MA4VLMPSZTMFLBOROLBQXDNGN7TRTQYGA",
      "spent": 0
    }
  ],
  "locateSpent": 3,
  "missingPieces": 1,
  "share": "11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba",
  "spent": 5,
  "storedPieces": 3,
  "uncertainPieces": 0
}

$ talksphere node-ctl --node-root k files
{
  "at": 1796041997,
  "downloads": [
    {
      "active": false,
      "missingPieces": 1,
      "share": "11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba",
      "storedBytes": 40000,
      "storedPieces": 3,
      "totalBytes": 40026,
      "totalPieces": 4
    }
  ],
  "hosted": null
}

$ talksphere node-ctl --node-root k files-download --share 11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba --locate --indexers cr2se:UKSGUOMUWPHEQLKTYSRRPLDPLET74U4U5GQWPZCI42DXDNAATS6Q --max-spend 400 --output downloaded
{
  "complete": true,
  "extractedFiles": 2,
  "hosts": [
    {
      "dropped": null,
      "host": "cr2se:4QB22AJORIOANHH2HTKWJHIGKSW4V32TFBM4KFP73ZWIWEYFOC4A",
      "spent": 1
    },
    {
      "dropped": null,
      "host": "cr2se:2OR5J7QKNCHKGT37LF6MA4VLMPSZTMFLBOROLBQXDNGN7TRTQYGA",
      "spent": 0
    }
  ],
  "locateSpent": 3,
  "missingPieces": 0,
  "share": "11bb6456eeb52424b5411d2a5c4d4c5923bc5359b7ba1a756466f10fdfadfeba",
  "spent": 4,
  "storedPieces": 1,
  "uncertainPieces": 0
}

$ cat downloaded/readme.txt
Hello from a shared tree.

$ talksphere node-ctl --node-root k balance --peer cr2se:4QB22AJORIOANHH2HTKWJHIGKSW4V32TFBM4KFP73ZWIWEYFOC4A
{
  "issued": 0,
  "owned": 996,
  "peer": "cr2se:4QB22AJORIOANHH2HTKWJHIGKSW4V32TFBM4KFP73ZWIWEYFOC4A",
  "trust": 1
}
```
