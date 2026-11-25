# Hosted feed posts

`build_post(signer, draft, limits, entropy)` draws one random 32-byte ID used as both the message ID and the publication ID, encodes the canonical message bytes (attachments inline), encrypts them for the chosen audience when restricted
and signs a `feed-post` publication with the draft's sequence. A restricted audience lists reader identities in strictly ascending order with each one's X25519 key.

`open_post(publication, expectedPublisher, opening)` verifies the publication signature for the intended publisher, requires the kind `feed-post`, opens a restricted post locally with the reader's key (`NotAvailable` otherwise,
indistinguishable from unauthorized), decodes the embedded message under the reader's limits and requires the three bindings: `messageId` equals the publication ID, `publisherId` the publication's publisher and `publishedAt`
the publication's time. Any mismatch is `Invalid`. The accepted `Post` carries the exact canonical bytes so a hosted post and a direct read of one message can be compared.
