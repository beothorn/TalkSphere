# Family configuration

A node provides the optional service families only when `node.json` has a section
for them. An absent or `null` section installs no provider and publishes no
offering. A present section may be empty, `{}`: every term it omits takes the
pinned acceptance fixture's value with the size bounds widened to the node's
finite profile.

| Section | Family | Term members | Capacity members (defaults) |
| --- | --- | --- | --- |
| `messaging` | `cr2se.messaging` v1 | `pricing`, `checkPrice`, `info` | `placements` (256), `payloadBytes` (1 MiB), `perSender` (64), `perRecipient` (64) |
| `hostedPublications` | `cr2se.hosted-publication` v1 | `pricing`, `checkPrice`, `info` | `placements` (512), `contentBytes` (4 MiB), `perPublisher` (128) |
| `pages` | publisher-served `cr2se.page` v1 | `price`, `info` | none |
| `feeds` | publisher-served `cr2se.open-social-messaging` v1 | `pricing`, `info` | `messages` (256) |
| `discovery` | `cr2se.discovery` v1 | `pricing`, `info` | `placements` (4096), `bytes` (4 MiB), `perRequester` (256), `perSigner` (64), `perKey` (16), `records` (4096 cached) |
| `files` | `cr2se.public-file-sharing` v1 and v2 | `pricing`, `info` | `shares` (64), `bytes` (256 MiB of copied shares) |
| `computation` | `cr2se.computation` v1 | `pricing`, `info`, `minimumTrust` | `running` (2), `perIdentity` (1), `memoryBytes` (256 MiB per worker) |

`info` members replace only what they name. Profile defaults: payloads, hosted
content and page resources at most 16384 bytes (`PROFILE_MAXIMUM_CONTENT_BYTES`);
retention up to one day per period and one week in total; feeds up to 16 results,
16384-byte messages and 32768-byte responses; Discovery batches of up to 16 records
and 32768 bytes (`PROFILE_MAXIMUM_INDEX_BYTES`), a week of retention, 32 lookup
results and 256-entry pages, with the pinned example's whole-credit prices; File
Sharing manifests and downloads up to 4 MiB, 16384 files and 64 catalog records per
page at one credit per MiB, which operators may only narrow. A `files` section also
publishes the version 2 offering `public-files-v2` with the same terms
(`offeringValues`, `offerings`; `treeOfferingId()` names it).

Computation defaults to one credit per second of execution with a minimum of one,
limits from 1 ms to 10 s and 64 KiB of source and of result. Operators may raise the
limit to one minute (`PROFILE_MAXIMUM_EXECUTION_MS`) but not the text bounds
(`PROFILE_MAXIMUM_COMPUTATION_TEXT_BYTES`), and may advertise only runtimes this
build has. `perIdentity` may not exceed `running`. `minimumTrust` is an admission
setting, not a term: computation runs only for requesters whose local trust, in
millionths, is at least that value. It ranges from 1 (the default: any trusted
identity) to 1000000; 0 is refused, so an unknown identity never runs code.

## Contract

- `Family`: one of `Messaging`, `Hosted`, `Pages`, `Feeds`, `Discovery`, `Files`, `Computation`. `ALL` lists them in the
  fixed order used for serialization and publication. `section()` gives the
  `node.json` member name and `offering_id()` the Board offering identifier.
- `Section::defaults(family)`: the configuration `{}` selects.
- `Section::parse(family, value)`: `null` gives nothing; an object gives a section
  with defaults applied, or fails with `Member(name)` (wrong shape or unknown
  member) or `Value(name)` (zero capacity, a setting out of range, a size above the profile, or terms that
  the Board or the family's own term parser refuses). Errors name members, never
  values.
- `Section::validate()`: the checks above, run against a placeholder issuer.
- `Section::offering_value(issuer)` and `Section::offering(issuer)`: the complete
  offering this node publishes for `issuer`, as JSON and as the Board parses it.
- `Section::capacity(name)`: one capacity value, or nothing for a name this
  family lacks. `Section::setting(name)`: one admission setting, likewise. `Section::to_json()`: an operator document that parses back to
  the same section.
- `Families`: at most one section per family. `set(family, value)` replaces it,
  `get(family)` reads it, `iter()` lists configured sections in order and
  `to_json()` gives every section member, `null` when unconfigured.
