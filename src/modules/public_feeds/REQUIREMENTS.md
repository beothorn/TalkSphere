# Public Feeds requirements reconciliation

Baseline: [CR2SE 24c1cf1](https://github.com/beothorn/CR2SE/tree/24c1cf1a427ff655f17bdb27d7f3e38d9885264a) (the head of `main` when this milestone started; `git log` of the CR2SE checkout shows it as
"Merge verified feed posts by publisher and message ID"). Sources:
[specification](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/README.md),
[inputs](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/inputs/README.md),
[outputs](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/outputs/README.md),
[pseudocode](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/pseudocode/README.md),
[acceptance cases PF-01 to PF-13](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/public-feeds/acceptanceTests/README.md) and the
[Hosted Publications proposal](https://github.com/beothorn/CR2SE/blob/24c1cf1a427ff655f17bdb27d7f3e38d9885264a/modules/hosted-publications/README.md) with its case HP-09.

**Proposal status.** The Hosted Publications proposal is [CR2SE #14](https://github.com/beothorn/CR2SE/issues/14): checked with `gh issue view 14` when this module started, it is **open** with no comments, so the
hosted delivery mode was then a proposal. It was [accepted in CR2SE 3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584); [beothorn/CR2SE#14](https://github.com/beothorn/CR2SE/issues/14) closed on 2026-11-26 without changing HP-09. The earlier feed findings ([#15](https://github.com/beothorn/CR2SE/issues/15), the selector missing from the read output, and
[#16](https://github.com/beothorn/CR2SE/issues/16), the merge identity) are resolved in the pinned revision and recorded as bugs [0010](../../../CR2SE%20bugs/0010-feed-read-selector.md) and
[0011](../../../CR2SE%20bugs/0011-feed-merge-identity.md). If upstream changes any of these before accepting the proposal, recheck every step.

Two selectors are pinned precisely because they were corrected upstream: **PF-06 and PF-11** (the read output echoes the request's selector and a check with a missing or different selector **fails**,
even when every returned message satisfies the original selector) and **PF-12** (a reader deduplicates by `(publisherId, messageId)`, treats two different canonical byte strings for one pair as a local
conflict and omits that pair).

## Acceptance cases to owners

| Case | Rule | Owner | Plan step |
| --- | --- | --- | --- |
| PF-01 | canonical bytes, identity derivation, signature; the legacy identity vector is rejected | `message`, `signing`, `fixtures/vectors.json` | 3, 4 |
| PF-02 | attachments, optional-string presence, ordering and tamper detection | `message`, `signing` | 3, 4 |
| PF-03 | publication validation and atomic durable publication | `message` (rules), `store` | 3, 5 |
| PF-04 | author provenance, imports verified like a reader | `signing`, `store` | 4, 5 |
| PF-05 | newest-first `latest` with an exclusive cursor | `page`, `selector` | 6, 7 |
| PF-06 | `since` and half-open `interval`, selector echoed | `selector`, `page`, `service::check` | 6, 7, 9 |
| PF-07 | selector and cursor validation, limits, no charge on rejection | `selector`, `service::provider` | 6, 8 |
| PF-08 | byte-bounded consecutive selection; invalid offering | `terms`, `page` | 2, 7 |
| PF-09 | empty page, charged retries, concurrent changes | `page`, `service::provider` | 7, 8 |
| PF-10 | immutability, withdrawal, retained verified content | `store` | 5 |
| PF-11 | complete output, pass, fail and inconclusive | `service::check`, `service::client` | 9 |
| PF-12 | merging, dedup by publisher and message ID, conflicts | `merge` | 14 |
| PF-13 | restart, independence from other families, SV-09 cuts | `store`, `service::coordinator_tests`, `service::crash_tests` | 5, 11 |
| HP-09 | hosted feed post bindings (`messageId` = publication ID, publisher, time) | `hosted` | 12, 13 |

## Finite profile bounds

Services values share a logical budget of depth 12, 4096 nodes and 65536 bytes, and a hosted publication's content is at most 16384 bytes. This profile therefore refuses an offering above
`maximumResults` 64, `maximumMessageBytes` 16384 or `maximumResponseBytes` 32768, so that one complete read result (message fields, attachment fields, hashes and signatures included) fits one
Services value. Smaller offerings are unaffected. Messages themselves may be up to 16384 canonical bytes, which is also the largest hosted feed post (a restricted post adds 61 + 104 per reader + 16
envelope bytes, so a message sent to readers must be correspondingly smaller). The upstream example offering advertises 20000000-byte messages; a conforming node of this profile advertises less.

## Gaps and choices

1. **Hosted posts carry no message signature.** HP-09 stores the canonical message bytes (which contain no key or signature) as the content of a `feed-post` publication, so a hosted post is authenticated by the
   *publication* signature, and the reader checks the three bindings between the publication metadata and the embedded message. Merging therefore compares canonical bytes, the one representation both delivery
   modes share.
2. **A hosted post's message ID equals its publication ID.** The publisher draws one random 32-byte value for both, so the dedup key `(publisherId, messageId)` is the same for a direct read and a hosted
   post of one message.
3. **Check evidence travels as an expectation.** The check needs the publisher, the agreed price and the offering limits, none of which the provider sends; the requester supplies them as the Services
   `expectations` value. Missing values give `inconclusive`.
4. **Pagination and the byte bound.** The cursor is exclusive and selection stops at the first non-fitting message, as specified; `more` is true exactly when another matching message exists after the last one.

## Rules the module enforces itself

Exact fixed lengths (IDs, keys, hashes 32, signatures 64), big-endian canonical lengths, checked arithmetic, lengths checked against the remaining bytes before any allocation, valid UTF-8 only,
strict 0/1 optional tags, no trailing bytes, an empty body only with an attachment, no charge for any failed or incomplete read, and untrusted text, media types and file names that are never used as paths.
