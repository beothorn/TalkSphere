# 0021: Computation results have no advertised size bound, and an oversized one is free

- Status: resolved
- Affected CR2SE module(s): Computation
- Upstream revision: [42213c7](https://github.com/beothorn/CR2SE/tree/42213c7764ef7e29c8512741ad25269a9d754a03)
- Specification/contract/pseudocode/vector sections: [§6 Offering limits](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/computation/README.md#6-offering-limits-and-shape),
  [§10 Completion record](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/computation/README.md#10-completion-record),
  [pseudocode §7 and §8](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/computation/pseudocode/README.md#8-result-and-diagnostic-bounds)
- Upstream issue/fix: [#26](https://github.com/beothorn/CR2SE/issues/26), fixed in [e8efdd6](https://github.com/beothorn/CR2SE/commit/e8efdd6f8b33963faa2d891031de503becd7b5d5)

## Problem and evidence

The offering advertises `maximumSourceBytes` but nothing bounds the result text (§6). Every implementation must bound
it, because the completion record travels as one value. The pseudocode handles a result above the provider's private
`maximumResultBytes` as `failAcceptedInvocationWithoutCharge(RESULT_RESOURCE_LIMIT)`, an uncharged service failure,
after the whole execution has run (§7, §8). §8 says only that version 1 "does not advertise a portable result-size …
guarantee".

## Minimal reproduction

`"x".repeat(2**30)` in JavaScript with `maxExecutionMilliseconds` 60000. The provider spends up to 60 s computing,
then cannot return the 1 GiB result, so the invocation is uncharged. Repeating it gives the requester unlimited free
computation, bounded only by trust. A requester cannot learn the limit before accepting.

## Expected behavior

A requester can know the largest result an offering returns. A result above it is a defined, billable completion,
since the provider did the work the requester asked for and agreed to pay for.

## Actual or ambiguous behavior

The limit is private, and exceeding it makes a completed execution free.

## Impact

Abuse: free compute for anyone holding enough credit to be accepted. Interoperability: different private limits make
the same request succeed or fail unpredictably.

## Proposed protocol correction

1. Add `maximumResultBytes` (range 1 .. 2^64-1) to the required `info` fields, bounding the UTF-8 result text.
2. A result text longer than it ends as a billable `executionError` at the time it was observed, with no result. The
   diagnostic may say the result was too large; it is not standardized.

Alternatives: a new outcome `resultTooLarge` (a wire change to the outcome set); or the requester stating a lower
bound in its input. Either way the record stays bounded and the work stays billed.

## TalkSphere handling

The Computation plan advertises and enforces a result bound as proposed here once settled. Until then it refuses to
implement an uncharged oversized-result path.

## Resolution

Fixed upstream in [e8efdd6](https://github.com/beothorn/CR2SE/commit/e8efdd6f8b33963faa2d891031de503becd7b5d5) as proposed; the issue is closed. TalkSphere
implements it in the [Computation plan](../plans/20_Computation_module/PLAN.md).
