# Client inbox

Messages this node received, kept in `client/inbox.json` (at most 4096), deduplicated by
`(sender, message)` across every replica.

- `Received`: `sender`, `message` ID, the `provider` and `placement` it was recovered
  from, the sender's `createdAt`, the plaintext `size` and `readAt`. No plaintext is ever
  recorded; decrypted text goes only to the output file the operator names.
- `Inbox::open(path, owner)`, `list()`, `seen(sender, message)` (checked before paying
  for another replica) and `record(received)`, which returns `New` or `Duplicate` and
  records only a new message.
