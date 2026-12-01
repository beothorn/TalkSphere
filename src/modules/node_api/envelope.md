# Node API envelopes

`Request::parse(fields)` gives a request when `id` is a string of 1 to 128 UTF-8 bytes and `operation` a non-empty
string, and nothing otherwise (the session then closes). Accessors read one field and fail `invalid_request`:

- `field(name)`: any present value; `text(name)` and `optional_text(name)`: non-empty strings;
- `uint64(name)`: a canonical decimal string; `uint32(name)`: an exact JSON integer;
- `base64(name, maximum)`: canonical padded Base64 of at most `maximum` decoded bytes.

`ok(id, result)` and `error(id, error)` are the terminal response lines; `progress(request_id, phase, bytes)` is a
progress event with no `id` or `ok`; `refusal(id, code)` is the line sent before closing an unopened session.
