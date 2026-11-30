# Computation local check

`check(executor, input, original, deterministic, result_bytes, memory_bytes)` runs the input once more on this node with
the same time limit and compares it with the provider's completion. The provider is not contacted, paid or refunded.

The `Verdict` is `Pass` when both outcomes are results with the same bytes, `Fail` when both are results that differ and
the requester says the source is deterministic, and `Inconclusive` otherwise, including a runtime this node lacks or a
local worker failure. The returned `Check` also carries the local outcome when there is one. A pass says nothing about
the billed duration or the program's safety. `Verdict::name` gives `pass`, `fail` or `inconclusive`.
