# Discovery terms

`Terms.parse(offering, publisher)` validates a provided `cr2se.discovery` version 1 offering with pricing model
`cr2se.discovery.v1` and returns its exact values.

- Requires the `cr2se.identity` precondition, no fixed Board `price`, and the publisher as credit issuer.
- Prices `indexBasePrice`, `indexRecordPrice`, `resolveIdentityPrice`, `locateSharePrice`, `findTrustPrice`,
  `listIdentitiesPrice` and `listTrustPrice` are integers of at least one.
- Limits `maximumIndexRecords`, `maximumLookupResults` and `maximumListResults` are in `1 .. 2^32-1`;
  `maximumEndpointsPerRecord` is in `1 .. 65535`; `maximumIndexBytes`, `maximumIndexRetentionSeconds`,
  `maximumRecordLifetimeSeconds` and `checkResponseSeconds` are positive; `maximumClockSkewSeconds` may be zero.
- Fails with Unsupported for another service, version or model, Invalid for any other rule, and Limit when a maximal
  batch's price exceeds uint64.

`indexPrice(R)` is `indexBasePrice + R × indexRecordPrice` for `1 <= R <= maximumIndexRecords`, overflow-checked.
`operationPrice(op)` is the fixed price of a lookup or list operation, whatever its result size; it is Invalid for index.

`Operation` names the six operations by their exact wire spellings: `index`, `resolveIdentity`, `locateShare`,
`findTrust`, `listIdentities`, `listTrust`.
