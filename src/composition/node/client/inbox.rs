//! The client's durable record of messages it received, deduplicated by `(senderId, messageId)`.
//!
//! Callers: the message commands. A message read from any replica is recorded once; another replica of the same message is
//! recognized before it is paid for again. The record holds identifiers, sizes and times only, never plaintext: the
//! decrypted message goes only to the new owner-only file the operator names.
use super::durable::{CatalogError, Durable};
use crate::{
    composition::node::control::protocol::{hex, unhex},
    modules::identity::{api::IdentityId, text},
};
use serde_json::{Value, json};
use std::path::Path;

/// Most received messages remembered.
pub const MAXIMUM_MESSAGES: usize = 4096;
/// Largest inbox file.
const MAXIMUM_FILE_BYTES: u64 = 4 * 1_048_576;

/// One received message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// Its verified sender.
    pub sender: IdentityId,
    /// Its message identifier.
    pub message: [u8; 32],
    /// The provider it was recovered from.
    pub provider: IdentityId,
    /// That provider's placement identifier.
    pub placement: [u8; 32],
    /// The sender's claimed creation time, Unix seconds.
    pub created_at: u64,
    /// The plaintext length in bytes.
    pub size: u64,
    /// Unix seconds when this node read it.
    pub read_at: u64,
}

/// Whether a message was new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// First time; now recorded.
    New,
    /// Already received from some replica; nothing recorded.
    Duplicate,
}

/// The durable inbox of one identity.
pub struct Inbox(Durable<Received>);

impl Inbox {
    /// Open the inbox at `path` for `owner`.
    /// # Errors
    /// As [`Durable::open`].
    pub fn open(path: &Path, owner: IdentityId) -> Result<Self, CatalogError> {
        tracing::trace!("Opening the client inbox");
        Durable::open(
            path,
            owner,
            MAXIMUM_MESSAGES,
            MAXIMUM_FILE_BYTES,
            encode,
            decode,
        )
        .map(Self)
    }

    /// Every received message, oldest read first.
    pub fn list(&self) -> Vec<Received> {
        tracing::trace!("Listing received messages");
        self.0.list()
    }

    /// Whether `(sender, message)` was already received.
    pub fn seen(&self, sender: IdentityId, message: [u8; 32]) -> bool {
        tracing::trace!("Checking whether a message was received");
        self.0
            .list()
            .iter()
            .any(|r| r.sender == sender && r.message == message)
    }

    /// Record a received message once.
    /// # Errors
    /// `Full` or `Write`; nothing changes on failure.
    pub fn record(&self, received: Received) -> Result<Arrival, CatalogError> {
        tracing::trace!("Recording a received message");
        self.0.update(|entries| {
            if entries
                .iter()
                .any(|r| r.sender == received.sender && r.message == received.message)
            {
                return Ok(Arrival::Duplicate);
            }
            entries.push(received);
            Ok(Arrival::New)
        })
    }
}

// JSON form of one received message.
fn encode(r: &Received) -> Value {
    tracing::trace!("Encoding a received message record");
    json!({
        "sender": text::format(r.sender), "message": hex(&r.message), "provider": text::format(r.provider),
        "placement": hex(&r.placement), "createdAt": r.created_at, "size": r.size, "readAt": r.read_at,
    })
}

// Parse one stored record strictly.
fn decode(v: &Value) -> Option<Received> {
    tracing::trace!("Decoding a received message record");
    if v.as_object()?.len() != 7 {
        return None;
    }
    let fixed = |name: &str| -> Option<[u8; 32]> { unhex(v[name].as_str()?)?.try_into().ok() };
    Some(Received {
        sender: text::parse(v["sender"].as_str()?).ok()?,
        message: fixed("message")?,
        provider: text::parse(v["provider"].as_str()?).ok()?,
        placement: fixed("placement")?,
        created_at: v["createdAt"].as_u64()?,
        size: v["size"].as_u64()?,
        read_at: v["readAt"].as_u64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // A message from one sender at provider `p`.
    fn received(sender: u8, message: u8, p: u8) -> Received {
        Received {
            sender: IdentityId([sender; 32]),
            message: [message; 32],
            provider: IdentityId([p; 32]),
            placement: [p; 32],
            created_at: 5,
            size: 12,
            read_at: 9,
        }
    }

    // A message is recorded once whichever replica it came from; the same ID from another sender is a different message.
    #[test]
    fn messages_are_deduplicated_by_sender_and_id() {
        let path = super::super::durable::tests::path();
        let inbox = Inbox::open(&path, IdentityId([1; 32])).unwrap();
        assert_eq!(inbox.record(received(2, 7, 3)), Ok(Arrival::New));
        assert_eq!(inbox.record(received(2, 7, 4)), Ok(Arrival::Duplicate));
        assert_eq!(inbox.record(received(5, 7, 4)), Ok(Arrival::New));
        drop(inbox);
        let inbox = Inbox::open(&path, IdentityId([1; 32])).unwrap();
        assert!(inbox.seen(IdentityId([2; 32]), [7; 32]));
        assert!(!inbox.seen(IdentityId([2; 32]), [8; 32]));
        assert_eq!(inbox.list().len(), 2);
        let mut bad = encode(&received(2, 7, 3));
        bad["readAt"] = json!("soon");
        assert!(decode(&bad).is_none());
    }
}
