# Discovery checks

- `verify(request, response, terms, window, now)` is the local check of a lookup or listing. Pass when the price is exact,
  the selector is echoed, every record verifies, has the requested kind and key and is current, ties share one version in
  record-ID order, groups are whole and ordered (hosts by distance then ID, evaluators by ID, candidates by distance then
  record ID), counts are within limits, cursors are respected and `more` is only set on a full page. Fail when one property
  is false; Inconclusive when the original request is unusable.
- `verifyIndex(records, response, terms)` checks an index result: one placement per submitted record in order with its ID,
  distinct placement identifiers, the agreed price and exact storage end times.
- `retention(expected, recordId, evidence, unavailable, timely)` is the retention check outcome: Pass for the exact bytes
  in time, Fail for different bytes or a timely `discovery_record_unavailable`, Inconclusive for anything missing or late.

No check proves completeness, reachability, possession or honest scores, and none changes Ledger trust.
