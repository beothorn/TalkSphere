# Node API handoff to the remaining milestones

**Full-feature PoC (milestone 23)** can build on the Node API:

- **Third-party payment:** the module already returns `transfer_fee` and `settlement_state`. The node needs to create
  and sign the single-invocation transfer and pass it as Peer Protocol payment.
- **Checks:** keep the expectations of API invocations (for example a stored object's bytes) so `service.check` can
  buy evidence and conclude.
- **Cancellation:** let the node loop cancel an open exchange, so the API can send Transport CANCEL instead of abandoning
  it.
- **Clients:** a UI or agent client can use `examples/node_api_client.rs` as a reference for sessions and blobs.

Open points:

- **Offers:** `service.offer` covers only wanted Storage offerings.
- **Metadata:** `service.get` is limited to services this node understands.
- **Progress:** progress is reported only for result blobs, not during long exchanges.
