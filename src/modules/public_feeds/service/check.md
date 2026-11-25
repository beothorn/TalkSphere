# Check

`evaluate(evidence)` returns `pass`, `fail` or `inconclusive`. Evidence is the publisher, the agreed read price, the original request, the offering limits and the received output (`Missing`, `Malformed` or `Complete`).
Missing publisher, price, request, limits or output, or more than 1024 messages, is inconclusive. Otherwise it fails unless: the echoed selector equals the request's selector, the price equals the agreed price, the request limit is
within `maximumResults`, there are no more messages than the limit, every message verifies for the publisher within the limits, satisfies the selector and the cursor, the messages strictly descend by `(publishedAt, messageId)`,
the canonical lengths sum to at most `maximumResponseBytes`, and an empty page does not claim `more`. The check proves neither completeness nor that `more` is true.
