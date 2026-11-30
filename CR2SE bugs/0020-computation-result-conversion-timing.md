# 0020: Computation result conversion is both billed and unbilled

- Status: resolved
- Affected CR2SE module(s): Computation
- Upstream revision: [42213c7](https://github.com/beothorn/CR2SE/tree/42213c7764ef7e29c8512741ad25269a9d754a03)
- Specification/contract/pseudocode/vector sections: [§3 Time](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/computation/README.md#3-time),
  [§7 Price agreement and settlement](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/computation/README.md#price-agreement-and-settlement),
  [pseudocode §7](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/computation/pseudocode/README.md#7-timed-execution-and-outcome-selection) and its
  [conformance list](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/computation/pseudocode/README.md#16-minimum-conformance-cases), [CO-04](https://github.com/beothorn/CR2SE/blob/42213c7764ef7e29c8512741ad25269a9d754a03/modules/computation/acceptanceTests/README.md)
- Upstream issue/fix: [#25](https://github.com/beothorn/CR2SE/issues/25), fixed in [e8efdd6](https://github.com/beothorn/CR2SE/commit/e8efdd6f8b33963faa2d891031de503becd7b5d5)

## Problem and evidence

Whether converting the evaluation value to result text is part of the timed, billed interval is stated both ways:

- **Specification §3:** the clock stops when the runtime "produces an evaluation value", so conversion to text comes
  after the clock stops.
- **Specification §7:** "The provider may not bill queueing, result conversion, result transmission, …".
- **CO-04:** "execute0.1ms; convert/transmit/cleanup500ms afterward … ASSERT billedMilliseconds=1".
- **Pseudocode §7:** the opposite. "The timed interval includes … standard conversion of the evaluation value to UTF-8
  result text … if it errors before the limit, the outcome is executionError; if it does not finish before the limit,
  the outcome is timeLimitReached". Its conformance list also requires "result conversion completing, throwing, and
  reaching the time limit".

## Minimal reproduction

JavaScript source `({toString() { while (true) {} }})`, `maxExecutionMilliseconds` 1000, rate 1/1000, minimum price 1.

- **Under §3/§7:** evaluation produces an object in about a millisecond and the clock stops. The provider must then
  convert it to text outside the timed interval. Conversion never finishes, so there is no defined completion: the
  provider either loops forever or must return an uncharged service failure.
- **Under the pseudocode:** the outcome is `timeLimitReached`, billed 1000 ms, price 1.

Similarly, a `toString` that throws is an uncharged service failure under one reading and a billed `executionError`
under the other.

## Expected behavior

One rule. The pseudocode's rule is the only one that bounds the provider's work: in many languages, standard string
conversion runs requester code (JavaScript `toString`/`Symbol.toPrimitive`, Python `__str__`, Lua `__tostring`).

## Actual or ambiguous behavior

Two conforming implementations give different outcomes and prices for the same source. A provider following §3/§7
can be made to run unbilled requester code without bound.

## Impact

Interoperability of completion records and prices, and provider exposure to unbounded unpaid work.

## Proposed protocol correction

Adopt the pseudocode's rule in the specification:

- **§3:** the clock stops when the runtime first produces result text, reports a language-level error (including one
  raised during conversion) or reaches the limit.
- **§7:** remove "result conversion" from the list of unbillable work.
- **CO-04:** convert inside the interval (for example "execute 0.1 ms; transmit/cleanup 500 ms afterward"), and add a
  case where conversion throws and one where conversion reaches the limit.

Compatibility: no wire change; only billed time and outcome for conversion-heavy sources change.

## TalkSphere handling

The [Computation plan](../plans/20_Computation_module/PLAN.md) waits for this to be settled before implementing timing.
No workaround.

## Resolution

Fixed upstream in [e8efdd6](https://github.com/beothorn/CR2SE/commit/e8efdd6f8b33963faa2d891031de503becd7b5d5) as proposed; the issue is closed. TalkSphere
implements it in the [Computation plan](../plans/20_Computation_module/PLAN.md).
