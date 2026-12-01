# Node API operations

`execute(server, session, request, cancelled)` runs one version 1 operation and returns its result:

- `blob.create`, `blob.write`, `blob.finish`, `blob.read`, `blob.close` on the session's blobs;
- `connection.open` (an IP literal or canonical DNS name, port 1 to 65535, optional `expected_peer_id`),
  `connections.list` (only this session's connected ones), `connection.close`, `connection.ping`;
- `board.get`, `service.get`;
- `service.invoke` and `service.check`: the named service and version must be what the offering defines
  (`terms_changed` otherwise); arguments are decoded against the input or check schema, the maximum is reserved in the
  client's budget, and the result carries `final_price` and, for third-party credits, `transfer_fee` and
  `settlement_state`. A progress event announces bytes returned as blobs. A service without a remote check is
  `unsupported`.
- `service.offer` within `maximum_resource_price`;
- `ledger.balance`, `ledger.transfer` (121-byte order, 32-byte key, 64-byte signature, `maximum_fee`),
  `ledger.transfer.get` (owner ID, 16-byte transfer ID), `ledger.claim.redeem` (`ENVELOPE_BYTES` envelope and an optional
  TalkSphere `claim_id` that the result must match);
- `request.cancel`, which answers whether the request was active; the request still ends with its own response.

Anything else is `unknown_operation`; a second `session.open` is `invalid_request`. A request cancelled before it reaches
a port ends `cancelled`.
