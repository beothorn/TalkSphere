# Computation requester client

`Client::new(definition, catalogue, values)` builds the requester contract for a definition the catalogue recognizes,
under Services value bounds `values`. It fails `Invalid` for unusable bounds.

As a Services requester:

- **Terms:** an offering must have valid Computation terms, issued by its publisher.
- **Price:** the quote is the metered model at the requested time limit — minimum price, rate and the limit as the
  maximum billed milliseconds — calculated from the requester's own input. The provider states no factors; any factor
  is refused.
- **Results:** a completion record must agree with the accepted terms and input (see the completion record rules).
- **Values:** inputs, records and the check's input and output are validated by shape.
- **Verify:** concludes nothing (`inconclusive`); the check is the requester's own local re-execution.
