# Codec

`parse_request(value)` accepts `{operation:"read", selector, fromInclusive?, toExclusive?, beforePublishedAt?, beforeMessageId?, limit:uint32}` and applies the selector and cursor rules (`Invalid` for a wrong field combination or type,
`Unsupported` for an unknown selector). `request_value` is its inverse. `parse_output(value)` accepts `{operation:"read", selector, messages, more, price}` where each message has `messageId`, `publisherId`, `publishedAt`, `body`,
`attachments` (each with `mediaType`, optional `fileName` and `altText`, `dataSize`, `dataHash`, `data`), `messageHash`, `publisherPublicKey` and `publisherSignature`; it checks types and fixed lengths only. Unknown fields are ignored
and duplicate names are invalid. `output_value`, `message_value` and `parse_message` convert one message.
