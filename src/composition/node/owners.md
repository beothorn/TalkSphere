# Node owners

`open(layout, config, local, create)` opens every durable owner of one node, or creates
them fresh when `create` is set, and returns the recovered set. Order follows the Storage
handoff: Storage bytes and journal; the Ledger (initialized with the configured issuance
and internal budgets) and Services coordinator under the same identity; Storage participant
recovery against Services decisions; then the Board. Prepared effects resolve from durable
Services decisions before anything is reachable from the network. A failing owner stops
startup with a message naming the stage and no secret or payload; a second opener cannot
share the exclusive stores.

A provider handler is installed only when an offering is configured. A requester-only
node still installs the Storage requester client so it can buy from others. The Board
holds only derived publication state, so on reopen a stored snapshot naming any offering the
configuration no longer publishes (Storage, wanted Storage or an optional family) is discarded;
an unreadable snapshot stops startup instead. Provider stores such as `storage/` are never
touched, and their contents are not served until the offering is configured again. The Services
registry recognizes every family's pinned definition through one composite catalogue, but only
the families actually registered can be selected. Every optional family is composed
([Messaging](families/messaging.md), [Hosted Publications](families/hosted.md), the
[publisher-served page and feed](families/direct.md), [Discovery](families/discovery.md),
[File Sharing](families/files.md) and [Computation](families/computation.md)): their clients on every node, their
providers when configured, resumed after the coordinator opens and
before publication. A Computation provider admits only requesters whose local trust reaches the section's
`minimumTrust`, and its workers run this executable's `compute-worker` command; its values use their own budget
(`COMPUTATION_BUDGET`, 262144 bytes) so 64 KiB sources and results fit.

`Owners::publish` publishes the configured Board and every definition (or an empty Board) after
`open` succeeded; it may be repeated and replaces the previous publication.

`open` takes the node's [authority](authority.md); the node's identity is the one it signs as.

The result exposes the local identity, the node authority, validated policy, Peer Protocol endpoint, Services
registry/runtime/authority, Ledger and its authority, and the requester lease catalog. The
Storage value budget is fixed (depth 12, 4096 nodes, 65536 bytes), which bounds objects to
16384 bytes in this profile.

`open` also reads the optional [policy file](../policy/params.md) (`Owners::params`, `Owners::policy`) and opens the
[observation store](observation_store.md). `peer_view(peer, now)` returns the peer's current local trust (zero when
unreadable) and recorded observations for policy decisions.

`bootstrap(peer, now)` applies the bootstrap credit policy to a newly authenticated peer: durable record first, then the finite grant and a trust raise.

`observe(peer, event)` records a verified observation (`CheckPassed`, `CheckFailed`, `ContributionVerified`, `Failed`) and lets the
[trust policy](../policy/contracts.md) adjust local trust: a new value is written to the Ledger only when the policy returns one,
within the configured steps and ceiling. Events come only from local verification: a wanted contribution whose committed store
validated, a conclusive paid check, or a stream the peer failed or cancelled. An inconclusive check, a claimed balance or any
peer-supplied text changes nothing. Automatic trust is off unless `trust` steps are configured with a nonzero ceiling.
