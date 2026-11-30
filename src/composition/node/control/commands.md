# Control commands

Accounting (local Ledger only): `grant` issues finite credits once per request id (a resend with the
same parameters repeats the reply; reuse with other parameters is refused; memory spans the node's
lifetime); `own` and `trust` set absolute values, so repeating them is safe; `balance` shows the
issuer-separated view for one peer.

Inspection: `status` (identity, address, role, leases, unknown outcomes, live connection count and connected peer IDs, balances at known
providers), `leases` and `outcomes` (optionally unknown only).

Paid Storage, always under an explicit spending ceiling:
- `fetch` authenticates a contact and returns its provided offerings and `encryption`, its Board `identityEncryption`
  credential as `verified` (with `x25519PublicKey`), `absent` or `invalid`; it caches the definition of the first offering of each
  family this node can request (File Sharing, Storage, Discovery, Messaging, Hosted Publications, Page, feeds); a validated Discovery
  offering also makes the peer a candidate indexer at this node's own indexer. A contact may be an ID alone: the request then uses
  the peer's live authenticated connection, whichever side opened it, and fails at once without charge when there is none.
- `store` sends a nonempty object (at most 16384 bytes); the lease is cataloged only after the result
  is validated.
- `retrieve`, `renew`, `remove` and `check` use the cataloged lease and provider. These have exact
  fixed prices that the provider requires as the quote maximum, so the node computes the price from the
  selected terms and refuses when it exceeds the ceiling. Retrieved bytes are returned only after
  validation (a full retrieval also rechecks the whole-object hash). Renewal defaults its expected
  expiry to the cataloged one. A check keeps its expected byte local.

An exchange that was opened and then lost is reported as `unknown_outcome`, recorded in the journal and
never retried or replaced by another store. A local spending refusal at the quote is raised before
acceptance and is reported as `insufficient`. Only Storage operations exist; other optional families
return `unsupported`.

`wanted-add` queues one object for the next client that fulfils this node's [wanted offering](../wanted.md); `fulfil` offers to fulfil a peer's wanted terms. `status` also reports the wanted queue.
`replica-add` seals a hosted item and adds it to the [replica book](../replicas/mod.md); `replicas` lists items, the target and confirmed replicas,
each item's `failedHolders`, a `holders` float (per holder: `copies`, `ownedCredits`, `upcomingCost` of one renewal at the wanted
minimum price plus one check per interval until expiry, and `underfunded`), and the `protected` hosted placements (source, placement,
part item IDs, backup size, expiry). The node never acquires holder credits by itself.
`policy-show` returns the validated peer policy parameters and node-wide counters; `policy-explain --peer ID` returns the local observations about a peer and what admission, quota, trust and bootstrap would decide for it now. Only configuration and local observations appear, never peer-supplied text.

## Messages

- `credential` returns this node's ID and `identityEncryption` credential, to share with senders out of band.
- `message-send {to, credential, data, via, retentionSeconds, maximum}` verifies the recipient's credential for `to`, encrypts
  `data` once, signs, and stores the identical message at each server in `via` (comma-separated contacts), each bounded by
  `maximum`. Each server is reported separately; a stored placement is cataloged before the reply.
- `message-inbox {via, maximum}` runs a paid discovery at each server and records each placement with the size the server
  committed to. `message-read {message, maximum}` recovers one discovered copy, verifies the sender and the server's receipt
  (the server's key comes from its verified Board credential), decrypts, and returns the plaintext as `data` only for a message
  not read before; the control client writes it to a new owner-only file. A read message is never paid for again. Reading costs
  a second discovery to obtain the payload hash the recovery request signs.
- A removal's release credits, issued in the server's Ledger, are mirrored once in this node's record of what it holds from
  that server (a crash between the two leaves the operator to reconcile with `own`).
- `message-status`, `message-renew {seconds}` and `message-remove {minimumRelease}` act on a sent placement named by
  `placement` and `provider`, updating the catalog from the validated result. `messages` lists the catalog without contacting
  anyone.

## Pages and feeds

- `page-publish {resources, via, retentionSeconds, maximum, sequence?, readers?}` builds one signed page snapshot from
  `{canonicalPath: hex}` resources (media types from extensions, `/` is HTML), restricted to verified reader credentials when
  given, and stores every resource and then the manifest at each host within `maximum` per host. `page-get {publisher, via,
  maximum}` lists and fetches each host's newest page, keeps the greatest verified sequence (reporting equivocation), and
  assembles it from any host, reporting missing and rejected resources. The control client writes the resources under a new
  owner-only directory, checking every path component again.
- `feed-post {body, direct | via, retentionSeconds, maximum, sequence?, readers?}` signs one post into this node's own direct feed,
  or stores it as a hosted publication at each host. `feed-follow {publisher, direct?, hosts?}` and `feed-unfollow {publisher}`
  keep the subscription catalog. `feed-read {maximum}` reads each followed direct feed and each host independently (a failing
  source does not hide the others), records verified posts and cursors, and returns the merged view; `feed-show` returns the
  view from the catalog only. Post text and attachment names are untrusted and returned inert.

Family offerings are selected by the identifiers TalkSphere nodes publish (`messaging-standard`,
`hosted-publication-standard`, `page`, `open-social-feed`).

Discovery (see `talksphere help discovery`), each paid step bounded by the exact price and `maximum`:
- `discovery` shows recorded placements, remembered indexers and the own record version without contacting anyone.
- `discovery-publish {via, maximum, endpoints?, lifetimeSeconds?}` records the next own version, signs the address record
  (the listening address by default; an unspecified IP is refused) and indexes it at each indexer;
  `discovery-trust-publish {subject, via, maximum}` signs this node's exact local trust (millionths x 1000) as a trust record;
  `discovery-index {record, via, maximum}` indexes a supplied record. Each placement is recorded before the reply.
- `discovery-resolve {identity}`, `discovery-locate {share}` and `discovery-trust {subject}`, with `{via, maximum, limit?}`, run one
  exact lookup at one indexer; `discovery-identities {after?}` and `discovery-trust-list {afterEvaluator?, afterSubject?,
  afterRecord?}` page a listing. An answer that fails its local check is refused; verified records are cached by this node's
  indexer and referred candidates are remembered.
- `discovery-check {placement, via}` runs the free included retention check; `discovery_record_unavailable` is reported as `fail`.
- `discovery-lookup {identity | share | subject, maximum, via?, queries?}` follows referrals from the contacts and remembered
  indexers, nearest first, with `maximum` bounding the total.

Public File Sharing (see `talksphere help files`), each paid step bounded by the exact price and `maximum`:
- `files-share {path}` builds and imports a local file or tree (host nodes only); `files-withdraw {share, via?, maximum?}`
  stops hosting and optionally indexes the negative record; `files-publish {share, via, maximum}` indexes the current record.
- `files-catalog {via, maximum, after?, limit?}` and `files-manifest {share, via, maximum}` fetch and check one page or one
  manifest (the manifest is kept).
- `files-download {share, maximum, via?, locate?, indexers?, queries?, maximumPerHost?, output?}` downloads missing verified
  pieces from the hosts given or found by a bounded Discovery lookup (each host's address resolved separately), reports spending
  and dropped hosts per host, journals unknown outcomes and extracts a complete share into `output`.
- `files` shows hosted shares and downloads without contacting anyone.

Computation (see `talksphere help computation`):
- `compute {via, source, maxMilliseconds, maximum, language?, languageVersion?}` runs source once at one provider. It is
  refused before anything is sent when the provider's maximum price at `maxMilliseconds` exceeds `maximum`; otherwise
  that maximum is reserved and the metered price settled. The reply is the record (`outcome`, `billedMilliseconds`,
  `result` or `diagnostic` as untrusted strings), the settled `price`, the `maximumPrice` and an `operation` identifier;
  the input and record are kept for checks. The language defaults to `javascript`, `ECMAScript 2024`.
- `compute-check {operation, deterministic?}` runs a kept computation again with this node's own worker and the same
  language and limit, and returns `pass`, `fail` (different results and `deterministic`) or `inconclusive`, with the
  local outcome and result. The provider is not contacted, paid or refunded; a pass or fail becomes a local trust
  observation of the provider.
