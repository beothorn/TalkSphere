# File Sharing Services binding

- `client`: the requester contract (see `client.md`).
- `provider`: the Services provider adapter (see `provider.md`).
- `participant` and `journal`: the staged result of each accepted read.
- `recovery.resume(coordinator, context, provider)`: at startup, after the participant recovered and handlers are
  registered, resumes every unfinished File Sharing operation from the coordinator's record: recorded commits are
  delivered, aborts released and never-staged operations aborted. Idempotent.
