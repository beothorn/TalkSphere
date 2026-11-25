# Recovery

`resume(coordinator, context, provider)` finishes every unfinished feed read after a restart: a recorded commit is delivered, a recorded abort is released and a read the provider never staged is aborted. It returns how many
reached a final decision and is safe to run twice. A read changes no state, so recovery never charges a second time and never executes a read again.
