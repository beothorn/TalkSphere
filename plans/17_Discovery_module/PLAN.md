# Discovery plan

Roadmap milestone 18. All 24 steps are implemented; see the [acceptance evidence](../../src/modules/discovery/ACCEPTANCE.md).

Use the pinned [Discovery specification](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/discovery/README.md),
[input contract](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/discovery/inputs/README.md),
[output contract](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/discovery/outputs/README.md),
[pseudocode](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/discovery/pseudocode/README.md)
and [DI acceptance cases](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/discovery/acceptanceTests/README.md),
together with the [Peer Protocol check binding](https://github.com/beothorn/CR2SE/blob/554246ba529f6f25e5a7d18350715f1d4d1ae69b/modules/peer-protocol/README.md#check-binding-and-retries).
Planning against 3219a71 found four defects, reported as
[0012](../../CR2SE%20bugs/0012-discovery-identity-key-pseudocode.md) ([#17](https://github.com/beothorn/CR2SE/issues/17)),
[0013](../../CR2SE%20bugs/0013-discovery-record-time-validation.md) ([#18](https://github.com/beothorn/CR2SE/issues/18)),
[0014](../../CR2SE%20bugs/0014-discovery-candidate-deduplication.md) ([#19](https://github.com/beothorn/CR2SE/issues/19)) and
[0015](../../CR2SE%20bugs/0015-discovery-absent-placement-report.md) ([#20](https://github.com/beothorn/CR2SE/issues/20));
all four are fixed upstream in [a100bc5](https://github.com/beothorn/CR2SE/commit/a100bc5) and
[554246b](https://github.com/beothorn/CR2SE/commit/554246ba529f6f25e5a7d18350715f1d4d1ae69b), the pinned revision.
The address-record vector was recomputed independently and matches.

## Checklist

- [x] **1.** Settle the four reported Discovery defects upstream and pin the resulting revision.
- [x] **2.** Validate Discovery offerings, prices and advertised limits.
- [x] **3.** Encode and validate canonical network endpoints.
- [x] **4.** Encode, sign and verify address, share and trust records.
- [x] **5.** Decide record currency, supersession and equivocation per record key.
- [x] **6.** Compute discovery keys and order candidates by XOR distance.
- [x] **7.** Validate every operation's input and calculate its exact price.
- [x] **8.** Persist index placements atomically and durably.
- [x] **9.** Maintain bounded current-record views over placements and the cache.
- [x] **10.** Answer exact lookups with complete tied groups and candidate indexers.
- [x] **11.** Page identity and trust listings with exclusive cursors.
- [x] **12.** Provide the included retention check exactly once per placement.
- [x] **13.** Check lookup and listing results locally on the requester.
- [x] **14.** Serve paid Discovery operations through Services and Ledger.
- [x] **15.** Recover index batches and check allowances across coordination failures.
- [x] **16.** Bind Discovery invocations and retention checks to Peer Protocol.
- [x] **17.** Run bounded iterative lookups under explicit spending budgets.
- [x] **18.** Publish each node's own signed address record with persisted sequences.
- [x] **19.** Add Discovery to node configuration, the registry and the Board.
- [x] **20.** Feed authenticated observations and verified results into the cache.
- [x] **21.** Add `node-ctl` commands to index, look up, list and check.
- [x] **22.** Exercise Discovery between authenticated server and client processes.
- [x] **23.** Document the module and expose discoverable help.
- [x] **24.** Publish acceptance evidence and the Public File Sharing handoff.

## Details

Keep protocol code under `src/modules/discovery/`, organized by responsibility:
`codec/` for endpoints and the three record kinds, `records/` for currency and
supersession, `index/` for placements and current views, `service/` for the
Services adapter, client and recovery, and `lookup/` for the requester-side
iterative lookup. Composition goes in `src/composition/node/families/discovery.rs`.
The codecs must work without an indexer (DI-16), because Public File Sharing
reuses share records. Every implementation step includes unit tests for its
happy paths and failure paths; integration boundaries also get cross-module tests.

### 1. Settle the four reported Discovery defects upstream and pin the resulting revision

Done. Reports 0012 to 0014 were pseudocode corrections that change no wire
value (a100bc5); section 11 now also says `indexerLimit` counts entries and
candidate groups are returned whole. Report 0015 was settled with the
`discovery_record_unavailable` failure, mirroring Storage's
`storage_byte_unavailable`, so a lost placement fails its check without
confusing it with a refused, consumed allowance (554246b). The four issues are
closed and the reports marked resolved.

### 2. Validate Discovery offerings, prices and advertised limits

Recognize `cr2se.discovery` version 1 with pricing model `cr2se.discovery.v1`,
the `cr2se.identity` precondition, all seven positive prices and all nine `info`
limits in their stated ranges, and no Board fixed `price`. Reject an offering
with any field missing or out of range before spending. Add the complete
required service definition (section 24) to the standards catalogue so
`service.get` serves it. Test with the DI fixture terms.

### 3. Encode and validate canonical network endpoints

Encode IPv4, IPv6 and DNS endpoints with ports 1 to 65535; validate DNS label
and name lengths, lowercase letters, digits and hyphen placement; and require
strictly ascending unsigned order of the complete canonical bytes. Parse without
trusting counts or lengths. Cover every DI-02 rejection, including unknown
address kinds and trailing bytes.

### 4. Encode, sign and verify address, share and trust records

Build the exact domain-separated signing bytes for each record kind, sign with
an identity's signing capability, derive the record ID as SHA-256 of the signing
bytes, and verify by deriving the CR2SE ID from the public key before checking
the signature. Match the pinned address vector (DI-01) and add independently
computed share and trust fixtures. Reject the DI-03 cases, including the share
boolean `2`, a score above one billion and `issuedAt >= expiresAt` (report 0013).
Accept trust scores 0 and 1000000000.

### 5. Decide record currency, supersession and equivocation per record key

Implement section 8 currency with overflow-checked skew and lifetime arithmetic
(DI-04). For each record key (identity; host and share; evaluator and subject),
select the greatest `(sequence, issuedAt)`, keep every tied record with a
different record ID ordered by record ID, and treat a latest negative share
record as a withdrawal (DI-07, DI-08). Expired bytes may be kept as history but
are never current.

### 6. Compute discovery keys and order candidates by XOR distance

Use the raw identity ID as the identity key (report 0012) and the two specified
hashed keys for shares and trust. Compare 256-bit big-endian XOR distances.
Order candidate entries by distance, then record ID, returning only complete
candidate groups within `indexerLimit` and rejecting a closest group that does
not fit (report 0014). Cover DI-10 with fixed key and distance
pairs.

### 7. Validate every operation's input and calculate its exact price

Parse the six operations with exactly their own known fields, rejecting fields
that belong to another operation and partial `listTrust` cursors. Check limits
against the offering. Compute `indexBasePrice + R × indexRecordPrice` with
overflow checks; every other operation has its fixed price regardless of result
size. No invalid input is charged (DI-05 price 8, DI-12 partial cursors).

### 8. Persist index placements atomically and durably

Validate every record of a batch, its count, byte sum and unique record IDs, and
compute each `storedUntil` before writing anything. Write all placements, each
with a random 32-byte `indexId`, the exact bytes, requester, `acceptedAt`,
`storedUntil`, terms and one available check allowance, in one durable commit,
or none. Repeated indexing of the same bytes creates a separate placement.
Inject write failures and restart (DI-05, DI-06).

### 9. Maintain bounded current-record views over placements and the cache

Derive the lookup views (address by identity, share by share ID, trust by
subject and by evaluator) from placements and the uncommitted cache. A newer
record supersedes an older one for lookup without ending the older placement
(DI-06). Bound records per signer, per key and per requester so one identity
cannot evict others through cheap volume; the cache may be evicted, placements
may not before `storedUntil`.

### 10. Answer exact lookups with complete tied groups and candidate indexers

Implement `resolveIdentity`, `locateShare` and `findTrust` with the ordering of
sections 14 to 16: complete tied groups only, rejection before acceptance when
the first group exceeds `recordLimit`, and candidate indexers that currently
advertise a compatible Discovery offering. Map the result-limit rejection to
`resource_limit`. Cover DI-07, DI-08 and DI-09, including the paid empty answer.

### 11. Page identity and trust listings with exclusive cursors

Build the known-identity set from current records, candidate entries and local
connection observations, ordered by unsigned bytes; page it with an exclusive
cursor and the immediate `more` rule. Page current trust records by
`(evaluatorId, subjectId, recordId)` so tied records can span pages, without
filtering by score. Cover DI-11 and DI-12.

### 12. Provide the included retention check exactly once per placement

On the provider, accept a zero-price check only from the placement's owner,
with the matching record ID, before `storedUntil` and with the allowance
available; return the exact bytes, and consume the allowance only after
complete evidence was sent. On the requester, compare bytes and record ID within
`checkResponseSeconds`. Lost bytes produce `discovery_record_unavailable`, which
consumes the allowance and is the only refusal the requester maps to `fail`.
Cover DI-13.

### 13. Check lookup and listing results locally on the requester

Validate a complete response against the original request and the selected
terms: record kind, key, signatures, currency, ordering, complete groups,
cursor and limits, and internally valid candidate entries. Return `pass`,
`fail` or `inconclusive`, and never alter Ledger trust from returned trust
records (DI-09, DI-14).

### 14. Serve paid Discovery operations through Services and Ledger

Register a Services handler that agrees issuer and exact price before execution,
reserves and commits through Ledger, and applies nonzero-trust and credit rules
before acceptance (section 21). Pre-acceptance refusals are uncharged. Add a
requester client with an explicit maximum price per call, following the Hosted
Publications service client.

### 15. Recover index batches and check allowances across coordination failures

Join Services' SV-09 local recovery so a crash or lost acknowledgement never
leaves a partial batch, a charge without placements, or a doubly consumed
allowance (DI-16). Inject faults at each commit point, as the Messaging and
Hosted Publications crash tests do.

### 16. Bind Discovery invocations and retention checks to Peer Protocol

Carry the six operations as invoke-mode exchanges and the retention check as
`mode:"check"` with evidence `indexId`, `recordId` and `record`. A lost reply
after acceptance is outcome unknown and is never retried automatically. Test
over authenticated in-process connections, including malformed and truncated
responses.

### 17. Run bounded iterative lookups under explicit spending budgets

Start from configured contacts and remembered indexers, order the frontier by
XOR distance, query the closest unqueried candidate with a separately authorized
maximum price, verify the answer locally, and add new candidates. Stop on enough
verified evidence, an empty frontier, or the query, time, byte or credit budget.
Deduplicate identities, cap the frontier and referrals per source, and authenticate
every referred identity on connection (DI-15).

### 18. Publish each node's own signed address record with persisted sequences

Sign the node's address record from its configured listen endpoints, persisting
the greatest published `(sequence, issuedAt)` before release so a restart never
reuses or lowers it. Republish before expiration and index it at chosen
indexers under the policy's spending limits. Outbound-only clients publish no
address record. Publishing trust records stays off by default; when enabled,
convert Ledger millionths to Discovery billionths exactly.

### 19. Add Discovery to node configuration, the registry and the Board

Add a `discovery` section to `node.json`; `{}` gives profile defaults for prices
and limits. Install the provider only when the section exists, advertise only
what works, and keep minimum-profile nodes without Discovery unchanged (DI-16).
Validate the section with exact error messages.

### 20. Feed authenticated observations and verified results into the cache

Record authenticated connection observations as local metadata for
`listIdentities`, and add verified records from paid answers to the cache under
the step 9 bounds. Never export an observation as proof and never record
unauthenticated input as a fact. Log only bounded, sanitized peer fields.

### 21. Add `node-ctl` commands to index, look up, list and check

Add `discovery-index`, `discovery-resolve`, `discovery-locate`, `discovery-trust`,
`discovery-identities`, `discovery-trust-list`, `discovery-check` and
`discovery-lookup`, each bounded by the quoted price and `--max-spend`, with
unknown outcomes journaled. Clients use these to find servers they were not
configured with. Add detailed help for every command and option.

### 22. Exercise Discovery between authenticated server and client processes

With three servers and two outbound-only clients: servers index their address
records at each other; a client configured with one server resolves and then
connects to a second; an equivocating signer is exposed; a record is withdrawn;
a server restarts and passes its retention check; and refusals cost nothing.
Check at trace level that logs hold no secrets.

### 23. Document the module and expose discoverable help

Write the module README (purpose, status, callers, dependencies, boundaries,
upstream links, build, run and test from the root), companion `.md` files for
every public contract, the root README, and a `talksphere help discovery` topic.
Add the walkthrough to the operator documentation.

### 24. Publish acceptance evidence and the Public File Sharing handoff

Map DI-01 to DI-16 to tests and commands, report measured coverage, list known
limits, and hand off the share-record codec and
`locateShare` to milestone 19. Mark roadmap milestone 18 complete only then.
