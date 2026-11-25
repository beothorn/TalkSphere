# Merge

`Observation` is one verified sighting of a message: the publisher whose feed it came from, the decoded fields, the exact canonical bytes and an optional local first-seen time. `Observation.direct(message, firstSeen)` records a message that
passed the local check and `Observation.hosted(post, firstSeen)` a hosted post that `open_post` accepted, so one message read either way is the same post. `merge(sources)` takes each subscription's publisher with its sightings (or its failure):
sightings vouched for by a feed that is not their publisher's are dropped and counted (`misattributed`); sightings are grouped by `(publisherId, messageId)`; identical bytes count once (`sightings`, earliest `firstSeen`); two different byte
strings for one pair are a conflict, omitted from the view and listed in `conflicts`; failed sources are listed in `failed`. The view is ordered newest first by `(publishedAt, publisherId, messageId)` descending and does not depend on
arrival order. Text and attachments stay inert: `Attachment.displayName()` exposes a file name without control characters, bidirectional overrides or separators, at most 128 bytes, or `attachment`.
