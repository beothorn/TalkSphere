# Computation terms

`Terms` are the validated terms of a `cr2se.computation` version 1 offering, model `cr2se.computation.v1`:

- `minimum_price`, and `execution_time`: the rate numerator over denominator credits per millisecond;
- `minimum_execution_ms` and `maximum_execution_ms`: the range a requested limit must fall in;
- `maximum_source_bytes` and `maximum_result_bytes`: the largest source and result text, in UTF-8 bytes;
- `runtimes`: the advertised runtime pairs, non-empty and without duplicates.

`parse(offering, publisher)` refuses another service, version or pricing model, a fixed price or a check price, a missing
`cr2se.identity` precondition, an issuer other than the publisher, any zero value, a minimum above the maximum, an empty or
duplicated runtime list, and terms whose maximum price is not representable.

`price_for(billed)` is `max(minimumPrice, ceil(billed × numerator ÷ denominator))` and fails `Invalid` for zero.
`maximum_price(limit)` is the price of the limit and fails `Invalid` outside the range. `offers(pair)` says whether a pair
is advertised.
