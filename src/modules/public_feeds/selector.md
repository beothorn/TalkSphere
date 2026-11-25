# Read request

`ReadRequest` is a `selector` (`latest`; `since` with `fromInclusive`; `interval` with `fromInclusive < toExclusive`), an optional exclusive `cursor` (`beforePublishedAt` and a 32-byte `beforeMessageId`, both or neither) and a
`limit`. `from_parts` rejects an unknown selector (`Unsupported`), a bound used with the wrong selector, a lone cursor field or a cursor ID of another length (`Invalid`). `check_limit(maximumResults)` requires `1 <= limit <= maximumResults`.
`Selector.matches(time)`: `since` is `time >= from`; `interval` is `from <= time < to`. `Cursor.admits(time, id)` is true only for a pair strictly smaller than the cursor's `(time, id)` with unsigned byte order.
