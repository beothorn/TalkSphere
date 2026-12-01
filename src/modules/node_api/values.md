# Node API values

`decode(json, schema, blobs)` turns client JSON into a Services value following the schema descriptor: objects (unknown
members ignored, optional members may be absent), arrays, booleans, 32-bit integers as JSON integers, 64-bit integers
as decimal strings, floats as `{"$float"|"$double": hex bits}`, text as strings and bytes as `{"$base64": text}`. Bytes
may instead be `{"$blob": handle, "length": n}` and text `{"$textBlob": handle, "length": n}`, naming a finished blob of
the session whose length must be `n`. The result's `pinned` lists the blobs pinned; the caller unpins them. Failures:
`invalid_request` for a mismatch, `invalid_handle` for a foreign blob, `unsupported` for an unknown schema type; nothing
stays pinned then.

`encode(value, blobs)` turns a result into JSON the same way. Bytes or text longer than `INLINE_BYTES` (4096) become new
finished blobs; if they do not fit the quotas the result fails `resource_limit` and none of them remains.
