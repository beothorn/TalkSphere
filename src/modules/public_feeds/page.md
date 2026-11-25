# Page selection

`select(snapshot, request, limits)` keeps messages the offering permits, applies the selector, then the cursor, orders by `(publishedAt, messageId)` descending (unsigned bytes) and takes consecutive messages until the limit is reached
or the next message would make the sum of canonical message lengths exceed `maximumResponseBytes`. It never skips a larger message to fit a smaller older one. `more` is true exactly when another matching message follows the last
returned one; an empty page has `more` false.
