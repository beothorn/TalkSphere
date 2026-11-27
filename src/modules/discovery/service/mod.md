# Discovery Services binding

- `client`: the requester contract and the included retention check rules (see `client.md`).
- `provider`: the Services provider adapter (see `provider.md`).
- `participant` and `journal`: durable preparation and idempotent commitment (see `participant.md`, `journal.md`).
- `recovery.resume(coordinator, context, provider)`: at startup, after the participant recovered and the handlers are
  registered, resumes every unfinished Discovery operation from the coordinator's own record: a recorded commit is
  delivered with its retained decision time, a recorded abort is released, and an operation the participant never saw is
  aborted. Running it twice changes nothing.
