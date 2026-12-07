# Client journey handoff to the Android client

The [walkthrough](WALKTHROUGH.md) is the reference sequence; the [acceptance record](ACCEPTANCE.md) lists the evidence and the
known limits. Upstream: [CR2SE 3219a71](https://github.com/beothorn/CR2SE/tree/3219a71753bd54a780e7b047e564bd7867ff3584). A
phone reimplements the client side below; servers stay TalkSphere node roots.

## CR2SE operations a phone client performs

| Area | Operations | Where TalkSphere does it |
| --- | --- | --- |
| Identity and Transport | One protected identity; authenticated outbound connections kept alive with pings and bounded reconnects; serve requests the server opens on the phone's own connection | `composition::node::authority`, peer policy `Connection` |
| Board metadata | Read a server's Board and the definition of each family offering it uses; verify the server's `identityEncryption` credential (its signing key verifies receipts) | `commands::families::family_selection`, `messaging::credential` |
| Storage (provider side) | Serve the server's wanted Storage over the phone's connection: store, retrieve, renew, check and remove of sealed server data; earn the server's credits once per object | node Storage provider, `fulfil` |
| Messaging (requester) | `store` the identical signed, encrypted message at several servers; `discover` pending messages; `recover` with a signed request; verify sender, payload and the server's receipt; decrypt; deduplicate by `(sender, messageId)`; `status`, `renew`, `remove` with release credits | `commands::messages`, `messaging::{signing, encryption, receipt, receive}` |
| Hosted Publications (requester) | `store` signed publications (page manifest and resources, feed posts), public or for verified readers; `list` and `get` with exact price bounds; verify signatures, HP-09 bindings, sizes and hashes locally | `commands::publications`, `pages::hosted`, `public_feeds::hosted` |
| Public Feeds (requester) | Fixed-price `read` of a direct feed with the local PF-11 check; merge direct and hosted posts by `(publisher, messageId)` with conflicts apart | `public_feeds::{service::wire, merge}` |

## Policies the client applies

- **Spending:** every paid operation has an explicit ceiling; the exact price comes from the provider's validated terms and a
  quote above it is refused before anything is reserved.
- **Unknown outcomes:** a paid request without a reply is unknown, recorded and never retried silently.
- **Durable catalogs before replies:** placements, received messages and subscriptions are written before a result is shown;
  sizes used for pricing come only from the client's own records.
- **Trust:** the client trusts the servers it pays; servers give zero-trust peers no paid work, and raise trust from verified
  contributions.
- **Content:** message plaintext, page files and post text are untrusted application data; show them inert and keep
  attachments in a restricted environment, file names only through `Attachment::display_name`.
- **Keys:** share the encryption credential out of band (a QR code); verify every credential for its identity before
  encrypting to it.

## What servers do for phones

Servers provide Messaging and Hosted Publications, pay phones in their own credits for holding sealed copies of what they host,
check and renew those copies over the phones' connections, exclude holders that failed a check, show the credit float they need,
and rebuild hosted content from phone copies after losing their own. See [`node-ctl replicas`](../../src/composition/node/control/commands.md)
and the [protection guide](../../src/composition/node/replicas/protect.md).
