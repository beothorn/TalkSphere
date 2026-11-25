# Public Feeds plan

Roadmap milestone 16. Steps 1 to 15 are implemented (pinned contracts and vectors, terms, canonical messages, signing, the durable feed and local publication, selectors, page selection, the paid read service, the local check, the real-endpoint exchange and SV-09 recovery); the rest follow in order.

Use the pinned [Public Feeds specification](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/README.md), [PF acceptance cases](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/acceptanceTests/README.md), and [Hosted Publications proposal](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/hosted-publications/README.md). Verify the proposal status against [CR2SE #14](https://github.com/beothorn/CR2SE/issues/14).

## Checklist

- [x] **1.** Pin the feed contracts and independent test vectors.
- [x] **2.** Validate feed offerings and their advertised limits.
- [x] **3.** Encode and decode canonical messages and attachments.
- [x] **4.** Sign publisher messages and verify their provenance.
- [x] **5.** Persist locally authorized publications atomically.
- [x] **6.** Validate read selectors and exclusive cursors.
- [x] **7.** Select byte-bounded pages from one consistent snapshot.
- [x] **8.** Serve paid reads through Services and Ledger.
- [x] **9.** Verify paid results against the original read request.
- [x] **10.** Fetch publisher-served pages over authenticated Peer Protocol.
- [x] **11.** Recover paid reads across coordination failures.
- [x] **12.** Build hosted feed posts from canonical message bytes.
- [x] **13.** Read and verify hosted posts across independent hosts.
- [x] **14.** Merge verified posts from subscribed publishers.
- [x] **15.** Demonstrate both feed delivery modes over authenticated connections.
- [ ] **16.** Document the feed exercise and expose discoverable help.
- [ ] **17.** Publish acceptance evidence and the client journey handoff.

## Details

Keep feed-specific behavior in the Public Feeds module and reuse the [Hosted Publications contracts](../../src/modules/hosted_publications/HANDOFF.md). Include focused unit tests with each implementation step and cross-module tests at each integration boundary.

### 1. Pin the feed contracts and independent test vectors

Record the input, output, pseudocode, required definition and acceptance revisions for both delivery modes. Recheck proposal #14 before adopting a newer revision. Pin PF-06 and PF-11 for selector handling and PF-12 for conflicting signed observations.

### 2. Validate feed offerings and their advertised limits

Recognize the complete cr2se.open-social-messaging v1 definition and its fixed positive read price. Reject inconsistent message and response byte caps, unsupported terms and invalid issuers before spending.

### 3. Encode and decode canonical messages and attachments

Use checked lengths, ordered attachments and explicit optional-string presence. Verify UTF-8 byte lengths, media types, safe filenames, exact attachment sizes and hashes, and rejection of trailing bytes against PF-02 and PF-03.

### 4. Sign publisher messages and verify their provenance

Match the independent PF-01 bytes, domain-separated hash signature and CR2SE identity derivation. Reject the legacy identity vector, tampering and a signer different from the authenticated feed under PF-04.

### 5. Persist locally authorized publications atomically

Generate message IDs using secure randomness and verify imported messages with the same reader rules. Test conflicting IDs, write and signing failures, restart, withdrawal and preservation of previously verified content under PF-03, PF-10 and PF-13.

### 6. Validate read selectors and exclusive cursors

Cover latest, since and half-open intervals, paired cursor fields, inclusive lower bounds and limits with PF-05 through PF-07.

### 7. Select byte-bounded pages from one consistent snapshot

Sort by descending timestamp then unsigned ID, apply selector before cursor and stop at the first non-fitting message. Test accurate more, empty results and concurrent publication between pages under PF-05 through PF-09.

### 8. Serve paid reads through Services and Ledger

Install the publisher handler and publish its Board offering after recovery. Return the requested selector, complete messages, more and exact price. Charge once even for an empty success and refuse invalid or unauthorized requests before charging.

### 9. Verify paid results against the original read request

Implement PF-11 local pass, fail and inconclusive outcomes using the agreed publisher, selector, order, count, byte limits, hashes, signatures and price. Require complete evidence before accepting content.

### 10. Fetch publisher-served pages over authenticated Peer Protocol

Use the selected Board offering and an explicit spending ceiling. Exercise inline and detached attachments, interrupted delivery and a separately authorized retry against changing content.

### 11. Recover paid reads across coordination failures

Exercise SV-09 cuts around preparation, decision and acknowledgement with durable Services and Ledger owners. Verify one charge and exact retained output after restart, and preserve uncertainty after lost remote success.

### 12. Build hosted feed posts from canonical message bytes

Reuse Hosted Publications signing, placement and restricted envelopes. Keep attachments inline and bind publication ID, publisher and timestamp to the embedded message under HP-09.

### 13. Read and verify hosted posts across independent hosts

List and get under finite budgets, authenticate the publication signature, open restricted content locally and validate all three HP-09 bindings. Exercise unauthorized readers, omission, conflicting sequences and host pagination by sequence and publication ID.

### 14. Merge verified posts from subscribed publishers

Deduplicate by publisher and message ID, detect conflicting bytes, and sort by publication time with deterministic identity tie-breakers. Exercise shared IDs across authors, duplicate replicas, independent failures and inert text and attachments under PF-12.

### 15. Demonstrate both feed delivery modes over authenticated connections

Exercise an outbound-only publisher, two hosts and a reader alongside a direct paid feed. Verify restricted access, pagination and exact balances, and run direct reads with optional families absent under PF-13.

### 16. Document the feed exercise and expose discoverable help

Provide build, run, test and detailed help commands with CLI tests. Describe local authorization, spending bounds, safe content handling and the supported deployment profile.

### 17. Publish acceptance evidence and the client journey handoff

Map PF-01 through PF-13, HP-09 and applicable SV-09 cuts to executed tests. Run the repository checks and measure production coverage above 80%. Document composition, remaining limits and the catalog and command work owned by the client journey before checking the roadmap milestone.
