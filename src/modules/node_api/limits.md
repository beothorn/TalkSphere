# Node API limits

Fixed by version 1: `VERSION` 1, `MAXIMUM_MESSAGE_BYTES` 1048576 (before the LF), `MAXIMUM_DEPTH` 32,
`MAXIMUM_CHUNK_BYTES` 65536 and `MAXIMUM_ID_BYTES` 128.

`Limits` are the node's own bounds: `maximum_blob_bytes` (default 67108864, at least 65536), the blob bytes one session
and all sessions together may hold, the requests one session may have in flight, and the blobs and connections one
session may hold. `valid()` says whether the blob limit is at least 65536, each quota holds at least one largest blob and
every count is positive.
