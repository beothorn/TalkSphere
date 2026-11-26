# Discovery records

A record is `signing bytes || 64-byte Ed25519 signature`. Its record ID is SHA-256 of the signing bytes.

| Kind | Signing bytes |
|---|---|
| Address | `"CR2SE-DISCOVERY-ADDRESS-V1" || identityId || publicKey || u64be(sequence) || u64be(issuedAt) || u64be(expiresAt) || u16be(endpoint count) || canonical endpoints in ascending order` |
| Share | `"CR2SE-DISCOVERY-SHARE-V1" || hostId || publicKey || shareId || u64be(sequence) || u64be(issuedAt) || u64be(expiresAt) || u8(available: 0 or 1)` |
| Trust | `"CR2SE-DISCOVERY-TRUST-V1" || evaluatorId || publicKey || subjectId || u64be(sequence) || u64be(issuedAt) || u64be(expiresAt) || u32be(score)` |

A trust score is exact billionths, `0 .. 1000000000`; zero is a statement of distrust, unlike having no record.

- `Record.decode(bytes, maximumEndpoints)` returns a verified record or Invalid. It rejects unknown domains, truncated
  or trailing bytes, an endpoint count of zero or above `maximumEndpoints`, unsorted or duplicate endpoints, another
  availability byte, a score above one billion, `issuedAt >= expiresAt`, a signer ID that is not
  `SHA-256(0x01 || 0x01 || publicKey)`, and a signature that does not verify.
- `Record.sign(signer, claim)` signs a claim (sequence, issuedAt, expiresAt, body) with the signer's identity key and
  returns the verified record. It is Invalid for a claim that breaks a rule above and Unavailable when signing fails.
- A record exposes its signer, public key, claim, kind, ID, exact bytes, signing bytes, its supersession key and its
  version `(sequence, issuedAt)`.
- The supersession key is the signer for address records, `(host, share)` for share records and
  `(evaluator, subject)` for trust records.

A verified record proves who made the statement, not that it is true, current or reachable.
