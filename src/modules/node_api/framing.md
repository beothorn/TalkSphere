# Node API framing

`LineDecoder::push(bytes)` takes reads of any size and returns the complete lines they finish, without the LF. It fails
`TooLarge` as soon as a line passes 1048576 bytes, without buffering more.

`parse(line)` returns the line's JSON object. It fails `Malformed` for invalid UTF-8, invalid JSON, trailing data,
duplicate members at any depth, nesting deeper than 32 containers and a top-level value that is not an object. Numbers
keep their exact text. Either failure closes the session.
