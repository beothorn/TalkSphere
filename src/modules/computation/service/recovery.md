# Computation recovery

`resume(coordinator, context, provider)` resumes every unfinished Computation operation from the coordinator's durable
record and returns how many reached a final decision:

- a recorded commit is delivered;
- a recorded abort is released;
- an operation the provider never staged, or failed itself, is aborted without a charge.

Nothing is executed again. Running it twice changes nothing. It fails with the first error of an operation that cannot
be resumed.
