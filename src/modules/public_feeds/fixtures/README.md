# Public Feeds fixture provenance

Source revision: [CR2SE 24c1cf1](https://github.com/beothorn/CR2SE/tree/24c1cf1a427ff655f17bdb27d7f3e38d9885264a) (the pinned Public Feeds specification, which already includes the fixes of
[issue #15](https://github.com/beothorn/CR2SE/issues/15) and [issue #16](https://github.com/beothorn/CR2SE/issues/16)).

- `definition.json`: the complete section 13 JSON definition from the [specification](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/README.md#13-required-service-definition), re-indented
  only. The production catalogue embeds it as its independently pinned schema source.
- `offering.json`: the section 8 shape with the [acceptance harness](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/acceptanceTests/README.md) terms: `readPrice` 3,
  `maximumResults` 10 and otherwise complete valid limits (four attachments, 1024-byte bodies, 4096-byte attachments, 8192-byte messages, 16384-byte responses). `PUBLISHER_ID` is replaced by the
  test identity in tests.
- `generate.py` and `vectors.json`: canonical bytes, hashes and signatures for PF-01 (the specification's own vector, asserted equal to its published bytes, hash and signature by the generator), PF-02 (two
  attachments with a multibyte body, a reordering, an altered alt text, and absent versus present-empty file names) and the legacy PF-01 identity (`SHA-256(publicKey)` alone, with a valid signature
  for those bytes). They use PyNaCl (libsodium) and Python `hashlib` and no TalkSphere code; the canonical layouts are re-written in the generator from specification sections 4 and 5. The publisher
  is the specification's RFC 8032 test key. Rust tests consume the literal bytes and verify the Python signatures with the Rust verifier.

Regenerate with `python3 generate.py` in this directory. These are independent byte fixtures, not evidence of a working feed provider.
