# Signing

`signingBytes(hash) = "CR2SE-OPEN-SOCIAL-SIGNATURE-V1" || hash`. `sign(signer, content, limits)` requires `content.publisherId` to be the signer's identity, hashes the canonical bytes and signs the signing bytes.
`verify(message, expectedPublisher, limits)` derives the CR2SE ID from the public key (`SHA-256(0x01 0x01 || key)`) and requires it to equal both the message's publisher and the expected feed owner, rebuilds the
canonical bytes, requires the supplied `messageHash` to equal the recalculation and verifies the Ed25519 signature. It names no failing field.
