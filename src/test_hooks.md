# Test hooks

Debug builds only; a release build never reads either variable and behaves normally.

- `unix_now()`: seconds since the Unix epoch, plus `TALKSPHERE_TEST_CLOCK_OFFSET_SECONDS` when set. Every wall-clock read
  of a node goes through it, so a node can be moved forward in time. Peers compare absolute times (quotes, Boards,
  expiries), so nodes that talk to each other must be moved together.
- `crash_point(point)`: aborts the process when `TALKSPHERE_TEST_CRASH_AT` names `point`. The points (`POINTS`) are
  `before_acceptance` (Services admission), `during_input` (complete input supplied), `before_commit` (commit decision
  about to be recorded), `after_commit` (commit delivered) and `during_result` (part of a result handed to Transport).
  An issuer also has `after_transfer`: a transfer durably applied, its answer not yet sent. Setting the variable on one
  process chooses which node crashes.
- `tap_record(direction, stream, framed)`: appends one JSON line (`direction` `in` or `out`, wire `stream`, `hex` of the
  framed record) to the file named by `TALKSPHERE_TEST_RECORD_TAP`, for every Peer Protocol record a node sends or
  receives. It is how the golden fixtures capture real bytes. Write failures are ignored, so it never changes behavior.
- `announce()`: logs a warning at startup when either hook is active.

Unknown points and unparsable offsets are ignored. `CLOCK_OFFSET` and `CRASH_AT` are the variable names.
