# Computation handoff to the remaining milestones

- **Node API (milestone 22)** can expose `compute` and `compute-check` to local clients with the same explicit spending
  bound. A client API should pass the source as text and return the record's strings untouched; the kept computations
  (`client/computations`) are the requester's check material.
- **Full-feature PoC (milestone 23)** could add more runtime pairs behind the same `Executor` (each needs its own exact
  version name and the same conversion and limit semantics), and run workers inside stronger isolation such as Linux
  namespaces or seccomp where available, without changing the protocol. Trust policy can weight `compute-check` results
  more finely than one observation per check.

Open points: input data for programs (a File Sharing share ID could name it, downloaded and verified before the
computation); streaming larger results than the 64 KiB profile; and reporting the provider's measured startup cost in its
offering, so requesters can account for it.
