# Discovery provider adapter

- Serves only requests addressed to the provider's own provided offering by the authenticated requester.
- Assessment prices an index batch from its record count and byte length, before the records arrive, and judges a
  lookup completely, so a result-limit rejection happens before acceptance. Factors are always empty.
- Execution validates the request completely and journals its effect: an index batch with fixed placement identifiers,
  or a query with its exact result. An index result is a template with zero times; finalization fills in the
  coordinator's decision time, and the batch is stored at exactly that time.
- The retention check returns `{indexId, recordId, record}` with the exact retained bytes. Lost bytes are reported as
  `EvidenceUnavailable`, which Peer Protocol carries as `discovery_record_unavailable`; any other refusal is a concealed
  `not_available`.
