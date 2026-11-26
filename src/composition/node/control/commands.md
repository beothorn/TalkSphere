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
  family this node can request (Storage, Messaging, Hosted Publications, Page, feeds). A contact may be an ID alone: the request then uses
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
