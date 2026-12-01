# Node API blobs

`NodeQuota` counts blob bytes reserved by every session (`used()`).

`Blobs::new(dir, limits, quota)` is one session's store, kept in the new owner-only directory `dir`. Handles are random
opaque text, never paths.

- `create(length)`: a new blob of exactly `length` bytes, reserved against the session and node quotas; `resource_limit`
  when the length, the blob count or a quota would be exceeded.
- `write(handle, offset, data)`: appends 1 to 65536 bytes where the last write ended, never past the length; any other
  write is `invalid_request` and changes nothing.
- `finish(handle)`: at the exact length, makes the blob immutable; `invalid_request` before that.
- `read(handle, offset, length)`: up to `length` (1 to 65536) bytes of a finished blob and whether they reach its end;
  `offset` may equal the length.
- `close(handle)`: deletes the blob and releases its reservation; `conflict` while pinned.
- `pin(handle)` returns a finished blob's content and pins it; `unpin(handle)` releases one pin.
- `publish(content)`: stores content as a new finished blob, as for a large result.
- `reserved()`: the bytes the session reserved.

An unknown handle is `invalid_handle` everywhere. Dropping the store deletes its directory and releases every
reservation.
