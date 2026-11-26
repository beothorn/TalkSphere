# Node authority

- `NodeAuthority`: what a service family needs from the node identity, signing with the
  node's Ed25519 key (`identity`, `public_key`, `sign`) and agreement with its persistent
  X25519 key (`agree`). Any type with both capabilities qualifies.
- `EncryptionCredential::encryption_credential()`: the node's Board `identityEncryption`
  member (identity public key, persistent X25519 public key and binding signature, unpadded
  Base32), or nothing when the identity cannot provide it. `NodeAuthority` includes it.
- `from_credentials(credentials)`: the authority of a running node, sharing the protected
  identity (and its exclusive store lock) that Transport already loaded. No second store
  is opened.
- `load(identity_store)`: loads the protected identity at a path for a caller without
  credentials (node initialization). Fails for a missing, locked or inconsistent store and
  never creates a key. The store stays locked while the authority lives.

Private keys never leave Identity. Each operation is bounded by Identity's per-operation
byte limits (65548 bytes to sign, one 32-byte remote key per agreement).
