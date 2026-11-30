# Computation completion records

An `Outcome` is `Result(text)`, `TimeLimitReached` or `ExecutionError(optional diagnostic)`. A `Completion` adds the billed
milliseconds and the final price.

`from_observation(terms, input, observation)` chooses the record of one attempt:

- a reached limit bills the requested limit at the maximum price, whenever it was observed;
- otherwise the billed time is the measured time rounded up to whole milliseconds, at least 1 and at most the limit;
- a result text above `maximumResultBytes` becomes an execution error with the diagnostic `TOO_LARGE`;
- a worker failure is no completion: it fails `Unavailable` and the invocation is not charged.

`outcome_of(event, result_bytes)` is the outcome part of that choice alone.

`value()` encodes the record with `outcome` (`result`, `timeLimitReached` or `executionError`), `billedMilliseconds`,
`price` and the text field the outcome allows. `parse(value, terms, input)` validates a received record and fails
`Invalid` for an unknown outcome, a missing or forbidden text field, a billed time outside 1 to the limit, a reached limit
that does not bill the limit and charge the maximum price, a result above `maximumResultBytes` or a price that is not
the exact formula. Unknown extension fields are ignored.
