# Discovery walkthrough

Three indexing servers and one outbound-only client on one machine. B dials A and C dials B; the client K is configured
with A only. B and C sign their address records and index them; A reads B's Board and so learns that B indexes. K then
resolves B at A, finds C through B, reaches and authenticates C at its signed endpoint, and B runs the free retention
check of its placement at A.

Run it from the repository root after `cargo build --locked`:

```sh
docs_technical/discovery/walkthrough.sh "$(mktemp -d)" "$PWD/target/debug/talksphere"
```

The script funds each requester with 100 credits at each provider (`grant`, `trust`, and `own` on the requester side).
Identities, record IDs, placement IDs and times differ on every run. The output below is from a real run, with the
temporary directory removed from paths.

What to notice:

- `discovery-publish` signs version 1 of the record with the listening address and pays 2 credits (index base 1 plus
  1 per record).
- `discovery-resolve` costs 1 credit and returns B's signed record and its endpoint.
- `discovery-lookup` stops with `enough` once C's record is verified; each visit is a separately paid query.
- `fetch` reaches C at the endpoint from its signed record and authenticates C's identity.
- `discovery-check` is free and passes for the exact bytes B indexed.

```text
$ talksphere node-init --node-root a --config indexer.json
 INFO talksphere::composition::node::init: Node initialized
cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ

$ talksphere node-init --node-root b --config indexer.json
 INFO talksphere::composition::node::init: Node initialized
cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ

$ talksphere node-init --node-root c --config indexer.json
 INFO talksphere::composition::node::init: Node initialized
cr2se:DBNN3ULIDQAHZYEZNVV5XWHJLXO7EKC245BAOVY4DLWY4PZLNXKA

$ talksphere node-init --node-root k
 INFO talksphere::composition::node::init: Node initialized
cr2se:VP7UMWLYZRHLFZTF6AI5D6T2ZUM4GNUEYEBAEXJ5BOFU7NHY2A4A

$ talksphere node-ctl --node-root b discovery-publish --via cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ --max-spend 10
{
  "hosts": [
    {
      "host": "cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ",
      "indexId": "5ea26be40656e646f0c19950621ec101c1e55d57850fe00888ae2c046eb0200a",
      "price": 2,
      "storedUntil": 1795868674
    }
  ],
  "record": {
    "expiresAt": 1795868674,
    "issuedAt": 1795782274,
    "recordId": "ce1505049d93ac9e23a85eb4b6e3aff32bc4e1bb282fd14c57d1f9605bdab796",
    "sequence": 1,
    "signer": "cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ",
    "statement": {
      "endpoints": [
        "127.0.0.1:7252"
      ],
      "kind": "address"
    }
  }
}

$ talksphere node-ctl --node-root c discovery-publish --via cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ --max-spend 10
{
  "hosts": [
    {
      "host": "cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ",
      "indexId": "c12376cd30dbd6d42ad8ee154491a510232ebcbc4a4c3142f99f02ae28fc5efa",
      "price": 2,
      "storedUntil": 1795868675
    }
  ],
  "record": {
    "expiresAt": 1795868675,
    "issuedAt": 1795782275,
    "recordId": "05035072e4b979eacb9cf4e1d5d284910b45922d1f3cd684e6816ff33adebc08",
    "sequence": 1,
    "signer": "cr2se:DBNN3ULIDQAHZYEZNVV5XWHJLXO7EKC245BAOVY4DLWY4PZLNXKA",
    "statement": {
      "endpoints": [
        "127.0.0.1:7253"
      ],
      "kind": "address"
    }
  }
}

$ talksphere node-ctl --node-root k discovery-resolve --identity cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ --via cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ --max-spend 5
{
  "candidates": [
    "cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ"
  ],
  "indexer": "cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ",
  "price": 1,
  "records": [
    {
      "expiresAt": 1795868674,
      "issuedAt": 1795782274,
      "recordId": "ce1505049d93ac9e23a85eb4b6e3aff32bc4e1bb282fd14c57d1f9605bdab796",
      "sequence": 1,
      "signer": "cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ",
      "statement": {
        "endpoints": [
          "127.0.0.1:7252"
        ],
        "kind": "address"
      }
    }
  ]
}

$ talksphere node-ctl --node-root k discovery-lookup --identity cr2se:DBNN3ULIDQAHZYEZNVV5XWHJLXO7EKC245BAOVY4DLWY4PZLNXKA --via cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ --max-spend 10
{
  "records": [
    {
      "expiresAt": 1795868675,
      "issuedAt": 1795782275,
      "recordId": "05035072e4b979eacb9cf4e1d5d284910b45922d1f3cd684e6816ff33adebc08",
      "sequence": 1,
      "signer": "cr2se:DBNN3ULIDQAHZYEZNVV5XWHJLXO7EKC245BAOVY4DLWY4PZLNXKA",
      "statement": {
        "endpoints": [
          "127.0.0.1:7253"
        ],
        "kind": "address"
      }
    }
  ],
  "spent": 2,
  "stop": "enough",
  "visits": [
    {
      "indexer": "cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ",
      "price": 1,
      "result": "answered"
    },
    {
      "indexer": "cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ",
      "price": 1,
      "result": "answered"
    }
  ]
}

$ talksphere node-ctl --node-root k fetch --contact cr2se:DBNN3ULIDQAHZYEZNVV5XWHJLXO7EKC245BAOVY4DLWY4PZLNXKA?address=127.0.0.1&port=7253
{
  "encryption": {
    "state": "verified",
    "x25519PublicKey": "d96edd14724284965fe3e4dd512f99af685e5245569515c8d60a0168aba36f61"
  },
  "provided": [
    {
      "checkPrice": 3,
      "creditIssuer": "cr2se:DBNN3ULIDQAHZYEZNVV5XWHJLXO7EKC245BAOVY4DLWY4PZLNXKA",
      "description": "Store requester-selected data for a requester-selected period.",
      "id": "storage-standard",
      "info": {
        "checkResponseSeconds": 5,
        "maximumBytes": 16384,
        "maximumRetentionSeconds": 86400,
        "maximumRetrieveBytes": 16384,
        "maximumTotalRetentionSeconds": 604800,
        "minimumRetentionSeconds": 1
      },
      "preconditions": [
        "cr2se.identity"
      ],
      "pricing": {
        "byteStorageDurationFactor": {
          "denominator": 2,
          "numerator": 1
        },
        "byteUsageFactor": {
          "denominator": 2,
          "numerator": 1
        },
        "minimumPrice": 1,
        "model": "cr2se.storage.v1",
        "removePrice": 2,
        "renewalByteStorageDurationFactor": {
          "denominator": 2,
          "numerator": 1
        },
        "retrievalByteUsageFactor": {
          "denominator": 2,
          "numerator": 1
        }
      },
      "service": "cr2se.storage",
      "serviceVersion": 1
    },
    {
      "creditIssuer": "cr2se:DBNN3ULIDQAHZYEZNVV5XWHJLXO7EKC245BAOVY4DLWY4PZLNXKA",
      "description": "Index and query signed, expiring identity address, public-share availability, and published trust records.",
      "id": "discovery-standard",
      "info": {
        "checkResponseSeconds": 30,
        "maximumClockSkewSeconds": 300,
        "maximumEndpointsPerRecord": 16,
        "maximumIndexBytes": 32768,
        "maximumIndexRecords": 16,
        "maximumIndexRetentionSeconds": 604800,
        "maximumListResults": 256,
        "maximumLookupResults": 32,
        "maximumRecordLifetimeSeconds": 2592000
      },
      "preconditions": [
        "cr2se.identity"
      ],
      "pricing": {
        "findTrustPrice": 1,
        "indexBasePrice": 1,
        "indexRecordPrice": 1,
        "listIdentitiesPrice": 2,
        "listTrustPrice": 2,
        "locateSharePrice": 1,
        "model": "cr2se.discovery.v1",
        "resolveIdentityPrice": 1
      },
      "service": "cr2se.discovery",
      "serviceVersion": 1
    }
  ],
  "publisher": "cr2se:DBNN3ULIDQAHZYEZNVV5XWHJLXO7EKC245BAOVY4DLWY4PZLNXKA"
}

$ talksphere node-ctl --node-root b discovery-check --placement 5ea26be40656e646f0c19950621ec101c1e55d57850fe00888ae2c046eb0200a --via cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ
{
  "indexer": "cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ",
  "outcome": "pass",
  "placement": "5ea26be40656e646f0c19950621ec101c1e55d57850fe00888ae2c046eb0200a",
  "price": 0
}

$ talksphere node-ctl --node-root k discovery-identities --via cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ --max-spend 2
{
  "identities": [
    "cr2se:VP7UMWLYZRHLFZTF6AI5D6T2ZUM4GNUEYEBAEXJ5BOFU7NHY2A4A",
    "cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ"
  ],
  "more": false,
  "price": 2
}

$ talksphere node-ctl --node-root k discovery
{
  "indexer": null,
  "indexers": [
    "cr2se:WIZZ2UV7HIQJGKIOGC5L5OGB3RLFHDOOW3O2DKL6AEUY2WUU75DQ"
  ],
  "ownRecordVersion": null,
  "placements": []
}

$ talksphere node-ctl --node-root k balance --peer cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ
{
  "issued": 0,
  "owned": 96,
  "peer": "cr2se:MYGHAATLURVTLJIRUL7EQ53DRJNAEX44Q7KDOPSQT5BCDT6QF7UQ",
  "trust": 1
}

```
