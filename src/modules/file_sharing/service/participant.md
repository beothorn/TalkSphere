# Participant

`recover()` admits work and leaves prepared operations to Services. `prepare(key, result)` stages once and returns a token;
`prepareFrom(key, result, source)` also journals the request the result can be regenerated from. `commit` and `abort` are
idempotent and refuse the opposite finished state; `result(key)` returns the staged or committed result, or nothing for a
committed result that could not be produced again after a restart.
