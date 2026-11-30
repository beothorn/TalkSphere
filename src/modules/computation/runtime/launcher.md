# Computation launcher

An `Executor` runs one `Request` under a limit of `limit_ms` and returns an `Observation`: the `Event` and the monotonic
`elapsed` time from handing over the source.

- `Evaluated(evaluation)`: a complete reply arrived before the deadline;
- `LimitReached`: the deadline came first, or the reply arrived at or after it; the worker is stopped and `elapsed` is the
  limit;
- `Failed`: the worker could not start, exited without a well-formed reply or sent too much.

`Worker { program, arguments, directory }` is the executor used by a node. It starts the program without a shell, with an
empty environment, the given private working directory, no standard error and its own process group, and kills that whole
group at the deadline. It never retries.
