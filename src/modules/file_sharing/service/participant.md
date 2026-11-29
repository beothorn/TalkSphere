# Participant

`recover()` admits work and leaves prepared operations to Services. `prepare(key, result)` stages once and returns a token;
`commit` and `abort` are idempotent and refuse the opposite finished state; `result(key)` returns the staged or committed
result.
