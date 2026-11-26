//! Message commands: send one encrypted, signed message to several servers, discover and read messages addressed to this
//! node, and manage the placements it sent.
//!
//! Callers: the control dispatch. Every paid step goes through [`Handler::paid`], so it is bounded by `maximum` and by the
//! exact price the Messaging client computes. A placement is recorded in the client catalog from the validated committed
//! output before the reply is built, so a paid placement is never lost; a server that fails is reported on its own and the
//! others still complete. Plaintext comes from and goes to files the control client reads and writes; it is never in a
//! reply, a log or a catalog. The recipient's encryption key is used only after its credential verified for that identity.
use super::{Handler, families::messaging_error, hex, now, unavailable};
use crate::{
    composition::{
        messaging::SystemRandom,
        node::{
            client::{
                inbox::{Arrival as Stored, Received},
                placements::{Family, Placement, Role},
            },
            control::protocol::{Code, ControlError, Request, unhex},
        },
    },
    modules::{
        identity::{api::Contact, contact, text},
        messaging::{
            codec::{self, Response},
            credential, encryption,
            ids::{MessageId, PayloadHash, PlacementId, RecoveryId, RemovalId},
            metadata::Metadata,
            operation::{DiscoverInput, RemoveInput, RenewInput, StatusInput, StoreInput},
            ports::Entropy as _,
            receipt,
            receive::{Arrival, Inbox, ProviderKey, Recipient},
            signing,
            state::Encoding,
        },
        peer_protocol::engine::endpoint::requests::{Plan, Reply},
    },
};
use serde_json::{Value, json};
use std::time::Instant;

/// Largest plaintext one message may carry; the encrypted payload must still fit the provider's bound.
const MAXIMUM_PLAINTEXT_BYTES: usize = 15_360;

impl Handler {
    /// Dispatch one message command and journal its outcome.
    pub(super) fn message_operation(&self, request: &Request) -> Result<Value, ControlError> {
        tracing::trace!("Running a message command");
        let start = Instant::now();
        let result = match request.op.as_str() {
            "credential" => self.credential(),
            "message-send" => self.message_send(request, start),
            "message-inbox" => self.message_inbox(request, start),
            "message-read" => self.message_read(request, start),
            "message-status" => self.message_status(request, start),
            "message-renew" => self.message_renew(request, start),
            "message-remove" => self.message_remove(request, start),
            _ => self.messages(),
        };
        self.note(request, None, &result);
        result
    }

    // This node's own identity and encryption credential, to share with senders out of band (a contact QR code).
    fn credential(&self) -> Result<Value, ControlError> {
        tracing::trace!("Showing the node's encryption credential");
        let field = self
            .owners
            .authority
            .encryption_credential()
            .ok_or_else(|| unavailable("the node's encryption credential"))?;
        Ok(json!({"identity": text::format(self.owners.local), "identityEncryption": field}))
    }

    // Encrypt once to the recipient's verified key, sign, and store the identical message at every server.
    fn message_send(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Sending a message to several servers");
        let to = text::parse(request.text("to")?)
            .map_err(|_| ControlError::new(Code::Invalid, "to must be a canonical CR2SE ID"))?;
        let credential_document: Value =
            serde_json::from_slice(&request.bytes("credential", 4096)?)
                .map_err(|_| ControlError::new(Code::Invalid, "the credential file is not JSON"))?;
        let key = credential::find_recipient_key(&credential_document, to)
            .map_err(|_| {
                ControlError::new(
                    Code::Refused,
                    "the recipient's credential does not verify for that identity",
                )
            })?
            .ok_or_else(|| {
                ControlError::new(Code::Refused, "the credential holds no encryption key")
            })?;
        let plaintext = zeroize::Zeroizing::new(request.bytes("data", MAXIMUM_PLAINTEXT_BYTES)?);
        if plaintext.is_empty() {
            return Err(ControlError::new(
                Code::Invalid,
                "the message must not be empty",
            ));
        }
        let servers = self.contacts(request, "via")?;
        let retention = request.u64("retentionSeconds")?;
        let maximum = request.u64("maximum")?;
        let created_at = now();
        let mut id = MessageId([0; 32]);
        SystemRandom
            .fill(&mut id.0)
            .map_err(|_| unavailable("randomness"))?;
        let metadata = Metadata {
            message_id: id,
            sender_id: self.owners.local,
            recipient_id: to,
            sender_created_at: created_at,
            encoding: Encoding::IdentityEncryptedV1,
            payload_size: 0,
            payload_hash: PayloadHash([0; 32]),
        };
        let payload =
            encryption::encrypt(&plaintext, &metadata, &key.x25519_public_key, &SystemRandom)
                .map_err(messaging_error)?;
        let message = signing::sign_message(
            self.owners.authority.as_ref(),
            to,
            id,
            created_at,
            Encoding::IdentityEncryptedV1,
            payload,
        )
        .map_err(messaging_error)?;
        let input = StoreInput {
            message,
            retention_seconds: retention,
        };
        let results: Vec<Value> = servers
            .iter()
            .map(|server| {
                self.store_message(server, &input, maximum, start)
                    .unwrap_or_else(|e| json!({"server": text::format(server.expected_id), "error": e.code.name(), "message": e.message}))
            })
            .collect();
        Ok(json!({"messageId": hex(&id.0), "to": text::format(to), "servers": results}))
    }

    // Store at one server and catalog the validated placement before replying.
    fn store_message(
        &self,
        server: &Contact,
        input: &StoreInput,
        maximum: u64,
        start: Instant,
    ) -> Result<Value, ControlError> {
        tracing::trace!("Storing a message at one server");
        let remote = self.messaging_remote(server, start)?;
        let (plan, price) = remote.store(input).map_err(messaging_error)?;
        let (output, charged, _) = self.paid(server, plan, price, maximum, start)?;
        let Response::Store(stored) = codec::parse_response(&output).map_err(messaging_error)?
        else {
            return Err(ControlError::new(
                Code::Refused,
                "the server returned no store result",
            ));
        };
        let metadata = &input.message.metadata;
        self.owners
            .client
            .placements
            .put(Placement {
                family: Family::Messaging,
                role: Role::Sender,
                provider: server.expected_id,
                contact: contact::format(*server).unwrap_or_default(),
                placement: stored.placement_id.0,
                item: metadata.message_id.0,
                peer: Some(metadata.recipient_id),
                size: metadata.payload_size,
                accepted_at: stored.accepted_at,
                expires_at: stored.expires_at,
                last_checked: None,
                ended: false,
            })
            .map_err(|_| unavailable("the client placement catalog"))?;
        Ok(json!({
            "server": text::format(server.expected_id), "placementId": hex(&stored.placement_id.0),
            "acceptedAt": stored.accepted_at, "expiresAt": stored.expires_at, "price": charged,
        }))
    }

    // Discover messages addressed to this node at every server and record each placement's committed size.
    fn message_inbox(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Discovering messages at several servers");
        let servers = self.contacts(request, "via")?;
        let maximum = request.u64("maximum")?;
        let mut found = Vec::new();
        let mut failures = Vec::new();
        for server in &servers {
            match self.discover_at(server, maximum, start) {
                Ok(mut entries) => found.append(&mut entries),
                Err(e) => failures.push(json!({"server": text::format(server.expected_id), "error": e.code.name(), "message": e.message})),
            }
        }
        Ok(json!({"messages": found, "failures": failures}))
    }

    // One paid discovery page at one server; placements are recorded with the size the server committed to.
    fn discover_at(
        &self,
        server: &Contact,
        maximum: u64,
        start: Instant,
    ) -> Result<Vec<Value>, ControlError> {
        tracing::trace!("Discovering messages at one server");
        let remote = self.messaging_remote(server, start)?;
        let limit = remote.terms().maximum_discover_results.min(64);
        let (plan, price) = remote.discover(DiscoverInput {
            cursor: None,
            limit,
        });
        let (output, _, _) = self.paid(server, plan, price, maximum, start)?;
        let Response::Discover(page) = codec::parse_response(&output).map_err(messaging_error)?
        else {
            return Err(ControlError::new(
                Code::Refused,
                "the server returned no discovery page",
            ));
        };
        let mut entries = Vec::new();
        for entry in page.messages {
            self.owners
                .client
                .placements
                .put(Placement {
                    family: Family::Messaging,
                    role: Role::Recipient,
                    provider: server.expected_id,
                    contact: contact::format(*server).unwrap_or_default(),
                    placement: entry.placement_id.0,
                    item: entry.message_id.0,
                    peer: Some(entry.sender_id),
                    size: entry.payload_size,
                    accepted_at: entry.accepted_at,
                    expires_at: entry.expires_at,
                    last_checked: None,
                    ended: false,
                })
                .map_err(|_| unavailable("the client placement catalog"))?;
            entries.push(json!({
                "server": text::format(server.expected_id), "placementId": hex(&entry.placement_id.0),
                "messageId": hex(&entry.message_id.0), "sender": text::format(entry.sender_id),
                "createdAt": entry.sender_created_at, "payloadBytes": entry.payload_size,
                "expiresAt": entry.expires_at,
                "read": self.owners.client.inbox.seen(entry.sender_id, entry.message_id.0),
            }));
        }
        Ok(entries)
    }

    // Recover one discovered message, verify the sender and the server's receipt, decrypt, and deliver it once.
    fn message_read(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Reading one message");
        let message: [u8; 32] = request
            .bytes("message", 32)?
            .try_into()
            .map_err(|_| ControlError::new(Code::Invalid, "message must be 32 bytes of hex"))?;
        let maximum = request.u64("maximum")?;
        let candidates: Vec<Placement> = self
            .owners
            .client
            .placements
            .of_item(Family::Messaging, message)
            .into_iter()
            .filter(|p| p.role == Role::Recipient && !p.ended && p.expires_at > now())
            .collect();
        let first = candidates.first().ok_or_else(|| {
            ControlError::new(
                Code::Denied,
                "no discovered copy of that message; run message-inbox",
            )
        })?;
        if let Some(sender) = first.peer
            && self.owners.client.inbox.seen(sender, message)
        {
            return Ok(json!({"messageId": hex(&message), "duplicate": true}));
        }
        let mut last = ControlError::new(Code::Unavailable, "no server returned the message");
        for placement in &candidates {
            match self.recover_from(placement, maximum, start) {
                Ok(received) => return Ok(received),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    // Recover from one cataloged placement.
    fn recover_from(
        &self,
        placement: &Placement,
        maximum: u64,
        start: Instant,
    ) -> Result<Value, ControlError> {
        tracing::trace!("Recovering a message from one server");
        let server = contact::parse(&placement.contact, 1024)
            .map_err(|_| ControlError::new(Code::Invalid, "the cataloged contact is unusable"))?;
        let provider_key = self.provider_key(&server, start)?;
        let remote = self.messaging_remote(&server, start)?;
        let hash = self.discovered_hash(&remote, &server, placement, maximum, start)?;
        let mut recovery = RecoveryId([0; 32]);
        SystemRandom
            .fill(&mut recovery.0)
            .map_err(|_| unavailable("randomness"))?;
        let input = receipt::sign_request(
            self.owners.authority.as_ref(),
            server.expected_id,
            PlacementId(placement.placement),
            MessageId(placement.item),
            hash,
            recovery,
        )
        .map_err(messaging_error)?;
        let (plan, price) = remote
            .recover(input, placement.size)
            .map_err(messaging_error)?;
        let (output, charged, _) = self.paid(&server, plan, price, maximum, start)?;
        let Response::Recover(recovered) =
            codec::parse_response(&output).map_err(messaging_error)?
        else {
            return Err(ControlError::new(
                Code::Refused,
                "the server returned no message",
            ));
        };
        let own_key = self
            .owners
            .authority
            .encryption_credential()
            .and_then(|field| {
                credential::find_recipient_key(
                    &json!({"identityEncryption": field}),
                    self.owners.local,
                )
                .ok()
                .flatten()
            })
            .ok_or_else(|| unavailable("the node's encryption key"))?;
        let recipient = Recipient {
            id: self.owners.local,
            encryption_key: self.owners.authority.as_ref(),
            encryption_public_key: own_key.x25519_public_key,
        };
        let Arrival::New(received) = Inbox::new(1)
            .accept(&recipient, &provider_key, &recovered)
            .map_err(|_| {
                ControlError::new(Code::Refused, "the message or its receipt did not verify")
            })?
        else {
            return Err(ControlError::new(
                Code::Refused,
                "the message was not delivered",
            ));
        };
        self.owners
            .client
            .placements
            .change(
                Family::Messaging,
                server.expected_id,
                placement.placement,
                |p| p.ended = true,
            )
            .map_err(|_| unavailable("the client placement catalog"))?;
        let arrival = self
            .owners
            .client
            .inbox
            .record(Received {
                sender: received.sender_id,
                message: received.message_id.0,
                provider: server.expected_id,
                placement: placement.placement,
                created_at: received.sender_created_at,
                size: received.content.len() as u64,
                read_at: now(),
            })
            .map_err(|_| unavailable("the inbox"))?;
        let mut reply = json!({
            "messageId": hex(&received.message_id.0), "sender": text::format(received.sender_id),
            "createdAt": received.sender_created_at, "server": text::format(server.expected_id),
            "price": charged, "duplicate": arrival == Stored::Duplicate,
        });
        if arrival == Stored::New {
            reply["data"] = json!(hex(&received.content));
        }
        Ok(reply)
    }

    // The payload hash a placement was discovered with, read from a fresh discovery when the catalog lacks it.
    fn discovered_hash(
        &self,
        remote: &crate::modules::messaging::wire::Remote,
        server: &Contact,
        placement: &Placement,
        maximum: u64,
        start: Instant,
    ) -> Result<PayloadHash, ControlError> {
        tracing::trace!("Reading a discovered payload hash");
        let limit = remote.terms().maximum_discover_results.min(64);
        let (plan, price) = remote.discover(DiscoverInput {
            cursor: None,
            limit,
        });
        let (output, _, _) = self.paid(server, plan, price, maximum, start)?;
        let Response::Discover(page) = codec::parse_response(&output).map_err(messaging_error)?
        else {
            return Err(ControlError::new(
                Code::Refused,
                "the server returned no discovery page",
            ));
        };
        page.messages
            .iter()
            .find(|e| e.placement_id.0 == placement.placement && e.payload_size == placement.size)
            .map(|e| e.payload_hash)
            .ok_or_else(|| {
                ControlError::new(Code::Denied, "the server no longer lists that message")
            })
    }

    // The server's signing key from its own verified Board credential, which receipt verification needs.
    fn provider_key(&self, server: &Contact, start: Instant) -> Result<ProviderKey, ControlError> {
        tracing::trace!("Reading a server's signing key from its Board");
        let cache = self.fresh_cache()?;
        let Reply::Metadata(board) =
            self.exchange(server, server.expected_id, Plan::Board(cache), start, false)?
        else {
            return Err(ControlError::new(Code::Refused, "the server sent no Board"));
        };
        let board: Value = serde_json::from_slice(board.bytes())
            .map_err(|_| ControlError::new(Code::Refused, "the server Board is not valid JSON"))?;
        let key = credential::find_recipient_key(&board, server.expected_id)
            .ok()
            .flatten()
            .ok_or_else(|| {
                ControlError::new(Code::Refused, "the server publishes no verified credential")
            })?;
        Ok(ProviderKey {
            id: server.expected_id,
            public_key: key.identity_public_key,
        })
    }

    // The sender's view of one of its placements: pending, or recovered with the recipient's verified receipt.
    fn message_status(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Asking a message placement's status");
        let (server, placement) = self.sent(request)?;
        let remote = self.messaging_remote(&server, start)?;
        let (plan, price) = remote.status(StatusInput {
            placement_id: PlacementId(placement.placement),
        });
        let (output, charged, _) =
            self.paid(&server, plan, price, request.u64("maximum")?, start)?;
        let Response::Status(status) = codec::parse_response(&output).map_err(messaging_error)?
        else {
            return Err(ControlError::new(
                Code::Refused,
                "the server returned no status",
            ));
        };
        let recovered = status.state == crate::modules::messaging::state::State::Recovered;
        if recovered {
            self.owners
                .client
                .placements
                .change(
                    Family::Messaging,
                    server.expected_id,
                    placement.placement,
                    |p| p.ended = true,
                )
                .map_err(|_| unavailable("the client placement catalog"))?;
        }
        Ok(json!({
            "placementId": hex(&placement.placement), "messageId": hex(&placement.item),
            "state": if recovered { "recovered" } else { "pending" }, "price": charged,
        }))
    }

    // Extend one sent placement from its cataloged expiry.
    fn message_renew(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Renewing a message placement");
        let (server, placement) = self.sent(request)?;
        let remote = self.messaging_remote(&server, start)?;
        let input = RenewInput {
            placement_id: PlacementId(placement.placement),
            expected_expires_at: placement.expires_at,
            additional_seconds: request.u64("seconds")?,
        };
        let (plan, price) = remote
            .renew(input, placement.size)
            .map_err(messaging_error)?;
        let (output, charged, _) =
            self.paid(&server, plan, price, request.u64("maximum")?, start)?;
        let Response::Renew(renewed) = codec::parse_response(&output).map_err(messaging_error)?
        else {
            return Err(ControlError::new(
                Code::Refused,
                "the server returned no renewal",
            ));
        };
        self.owners
            .client
            .placements
            .change(
                Family::Messaging,
                server.expected_id,
                placement.placement,
                |p| p.expires_at = renewed.expires_at,
            )
            .map_err(|_| unavailable("the client placement catalog"))?;
        Ok(json!({
            "placementId": hex(&placement.placement), "previousExpiresAt": renewed.previous_expires_at,
            "expiresAt": renewed.expires_at, "price": charged,
        }))
    }

    // Remove one sent placement early; the server issues release credits once.
    fn message_remove(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        tracing::trace!("Removing a message placement");
        let (server, placement) = self.sent(request)?;
        let remote = self.messaging_remote(&server, start)?;
        let mut removal = RemovalId([0; 32]);
        SystemRandom
            .fill(&mut removal.0)
            .map_err(|_| unavailable("randomness"))?;
        let input = RemoveInput {
            placement_id: PlacementId(placement.placement),
            removal_id: removal,
            expected_expires_at: placement.expires_at,
            minimum_release_credits: request.optional_u64("minimumRelease")?.unwrap_or(0),
        };
        let (plan, price) = remote.remove(input);
        let (output, _, _) = self.paid(&server, plan, price, request.u64("maximum")?, start)?;
        let Response::Remove(removed) = codec::parse_response(&output).map_err(messaging_error)?
        else {
            return Err(ControlError::new(
                Code::Refused,
                "the server returned no removal",
            ));
        };
        self.owners
            .client
            .placements
            .change(
                Family::Messaging,
                server.expected_id,
                placement.placement,
                |p| p.ended = true,
            )
            .map_err(|_| unavailable("the client placement catalog"))?;
        self.receive_release(server.expected_id, removed.release_credits)?;
        Ok(json!({
            "placementId": hex(&placement.placement), "removed": removed.removed,
            "releaseCredits": removed.release_credits, "price": removed.price,
        }))
    }

    // Mirror release credits the server issued to this node in the local record of what it holds from that issuer. The removal
    // committed once and a repeated removal is refused, so this runs once per removal; a crash before it leaves the operator to
    // reconcile with `own`.
    pub(super) fn receive_release(
        &self,
        issuer: crate::modules::identity::api::IdentityId,
        credits: u64,
    ) -> Result<(), ControlError> {
        tracing::trace!("Recording received release credits");
        if credits == 0 {
            return Ok(());
        }
        use crate::modules::ledger::authority::Action;
        let held = self
            .with_ledger(Action::Read, |c| self.owners.account.view(c, issuer))?
            .owned;
        let total = held.checked_add(credits).ok_or_else(|| {
            ControlError::new(Code::Limit, "the release would overflow the held balance")
        })?;
        self.with_ledger(Action::Administer, |c| {
            self.owners.account.set_owned(c, issuer, total)
        })
    }

    // Every message placement in the catalog and every received message, without contacting anyone.
    fn messages(&self) -> Result<Value, ControlError> {
        tracing::trace!("Listing cataloged messages");
        let placements: Vec<Value> = self
            .owners
            .client
            .placements
            .list()
            .iter()
            .filter(|p| p.family == Family::Messaging)
            .map(|p| json!({
                "role": match p.role { Role::Sender => "sent", Role::Recipient => "discovered", Role::Publisher => "published" },
                "server": text::format(p.provider), "placementId": hex(&p.placement), "messageId": hex(&p.item),
                "peer": p.peer.map(text::format), "payloadBytes": p.size, "expiresAt": p.expires_at, "ended": p.ended,
            }))
            .collect();
        let received: Vec<Value> = self
            .owners
            .client
            .inbox
            .list()
            .iter()
            .map(|r| json!({
                "sender": text::format(r.sender), "messageId": hex(&r.message), "server": text::format(r.provider),
                "createdAt": r.created_at, "bytes": r.size, "readAt": r.read_at,
            }))
            .collect();
        Ok(json!({"placements": placements, "received": received}))
    }

    // The sent placement a request names by `placement` and `provider`, with the contact that reached it.
    fn sent(&self, request: &Request) -> Result<(Contact, Placement), ControlError> {
        tracing::trace!("Resolving a sent message placement");
        let placement: [u8; 32] = unhex(request.text("placement")?)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| ControlError::new(Code::Invalid, "placement must be 32 bytes of hex"))?;
        let provider = text::parse(request.text("provider")?).map_err(|_| {
            ControlError::new(Code::Invalid, "provider must be a canonical CR2SE ID")
        })?;
        let found = self
            .owners
            .client
            .placements
            .get(Family::Messaging, provider, placement)
            .filter(|p| p.role == Role::Sender)
            .ok_or_else(|| ControlError::new(Code::Denied, "no such sent placement"))?;
        let server = contact::parse(&found.contact, 1024)
            .map_err(|_| ControlError::new(Code::Invalid, "the cataloged contact is unusable"))?;
        Ok((server, found))
    }
}
