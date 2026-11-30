# Computation in a node

`cr2se.computation` version 1, against
[CR2SE e8efdd6](https://github.com/beothorn/CR2SE/tree/e8efdd6f8b33963faa2d891031de503becd7b5d5).

`install(section, inputs, registry, context)` installs:

- the **client** on every node, so any node can buy computation;
- the **provider**, only when the `computation` section is present. Its journal lives under `computation/journal` in the
  node root. Each computation runs in a worker process started from `inputs.program` (this executable) with the hidden
  command `compute-worker` (`WORKER_COMMAND`), in the owner-only directory `computation/work`. Attempts interrupted by a
  restart are failed without a charge before anything else happens. The section's `running` and `perIdentity` capacity
  bound concurrent computations, `memoryBytes` bounds each worker's address space, and `inputs.trusted` decides who may
  run code at all; node composition admits identities whose local trust reaches the section's `minimumTrust`.

`Installed::resume(coordinator, context)` resumes unfinished computations after the Services coordinator opens and before
the Board publishes. Errors name the failing stage and stop startup; nothing is published.
