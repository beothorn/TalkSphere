# Publisher-served page and feed in a node

The publisher is the provider of `cr2se.page` and `cr2se.open-social-messaging`, so
only a node that accepts connections serves them. A phone-profile client publishes
through Hosted Publications instead and installs only the readers.

`install(pages, feeds, inputs, registry, context)`:

- always registers the **Page reader** and the **feed reader**;
- with a `pages` section, serves the node's page from the owner-only directory
  `pages/site/` in the node root (`/` is `index.html`, `/a/b` is the file `a/b`; symbolic
  links are refused and each resource is at most `maximumResourceBytes`), journaling
  staged results under `pages/journal`;
- with a `feeds` section, opens the durable feed under `feeds/feed/` (at most `messages`
  messages, checked against the offering's limits), a `FeedPublisher` that signs new
  messages with the node authority and is the only way to add to the feed, and the feed
  provider journaling under `feeds/journal`.

`Inputs` holds both family directories, the node authority, both pinned catalogues and
the value budget.

`Installed` exposes the page provider and its site directory, and the feed provider with
its store and publisher (each absent when not configured). `Installed::resume` resumes
unfinished feed reads before the Board publishes; page results are rebuilt from their
journal when the coordinator asks for them, so they need no resume.

Errors name the family and failing stage and stop startup; nothing is published.
