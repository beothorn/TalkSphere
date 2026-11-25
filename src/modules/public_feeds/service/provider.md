# Provider

`FeedProvider` serves only its own identity's provided offering. `assess` validates the request against the offering's `maximumResults` before any price is agreed. `execute` takes one feed snapshot, selects and verifies the page, stages the
complete result in memory and journals the request and terms. `prepare`, `commit`, `abort` and `status` follow the Services participant contract; a restart rebuilds the staged result from the journal and a changed feed makes the
coordinator's comparison fail instead of substituting content. Nothing is charged for a failure; an empty page is a charged success. No remote check evidence is served.
