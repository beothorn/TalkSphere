# Message

An `Attachment` has `mediaType` (3 to 255 bytes, lowercase `token/token`), optional `fileName` (no NUL, `/` or `\`), optional `altText`, `dataSize`, the 32-byte SHA-256 `dataHash` and the `data`.
`Content` holds `messageId`, `publisherId`, `publishedAt`, `body` and the ordered `attachments`; a `Message` adds `publisherPublicKey`, the 64-byte `publisherSignature` and the calculated `messageHash`.

`Content.validate(limits)` requires a body unless there is an attachment, then enforces the body, attachment count, attachment and message limits. `canonicalBytes(limits)` produces
`"CR2SE-OPEN-SOCIAL-MESSAGE-V1" || messageId || publisherId || u64(publishedAt) || text(body) || u32(count) || attachments`, each attachment being
`"CR2SE-OPEN-SOCIAL-ATTACHMENT-V1" || text(mediaType) || optional(fileName) || optional(altText) || u64(dataSize) || dataHash || data`, where `text` is a u64 byte length and the UTF-8 bytes and `optional` is
`0x00` or `0x01 || text`. `decode(bytes, limits)` is the exact inverse; it refuses a wrong prefix, truncation, trailing bytes, invalid UTF-8, a presence tag other than 0 or 1 and any size or hash that disagrees with the
data, checking every length against the remaining bytes before taking it. `canonicalLen()` is the checked byte length used for the response-size accounting.

`Attachment.displayName()` returns the suggested file name without control characters, bidirectional overrides or path separators, at most 128 bytes, or `attachment` when nothing usable remains; it is for display only and must never be joined to a path.
