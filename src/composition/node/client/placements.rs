//! The client's own record of its placements at other nodes: messages it sent, messages addressed to it that it discovered,
//! and publications it stored at hosts.
//!
//! Callers: the message and publication commands record a placement from a validated committed result **before** they
//! reply, so a paid placement is never forgotten; the Messaging and Hosted Publications clients read sizes from it to price
//! recoveries, renewals and checks ([`Sizes`]). A provider's reply never sets a size: a sent or stored size is the client's
//! own, a discovered size is the one the provider committed to in discovery and the client checks the recovered message
//! against it. Placements at distinct providers of one item are its replicas ([`super::super::replicas::report::Agreement`]).
use super::durable::{CatalogError, Durable};
use crate::{
    composition::node::{
        control::protocol::{hex, unhex},
        replicas::report::Agreement,
    },
    modules::{
        hosted_publications,
        identity::{api::IdentityId, text},
        messaging,
        services::{self, contract::OperationKey},
    },
};
use serde_json::{Value, json};
use std::path::Path;

/// Most placements the catalog holds.
pub const MAXIMUM_PLACEMENTS: usize = 4096;
/// Largest catalog file.
const MAXIMUM_FILE_BYTES: u64 = 8 * 1_048_576;

/// Which family a placement belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// A Messaging placement.
    Messaging,
    /// A hosted publication placement.
    Hosted,
}

/// This node's part in a placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// It sent the message.
    Sender,
    /// The message is addressed to it; it discovered the placement.
    Recipient,
    /// It stored the publication.
    Publisher,
}

/// One placement at another node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// The family.
    pub family: Family,
    /// This node's part.
    pub role: Role,
    /// The provider holding it.
    pub provider: IdentityId,
    /// How the provider was reached (`ID?address=..&port=..`, or the ID alone for a live connection).
    pub contact: String,
    /// The provider's placement identifier.
    pub placement: [u8; 32],
    /// The item: the message ID or the publication ID, shared by its replicas.
    pub item: [u8; 32],
    /// The other identity: the recipient of a sent message, the sender of a received one, `None` for a publication.
    pub peer: Option<IdentityId>,
    /// The payload or content size the price depends on.
    pub size: u64,
    /// Unix seconds of the provider's committed acceptance.
    pub accepted_at: u64,
    /// Unix seconds when the placement expires.
    pub expires_at: u64,
    /// Unix seconds of the last conclusive check, if any.
    pub last_checked: Option<u64>,
    /// Whether the placement ended (removed, recovered or found gone); ended placements count for nothing.
    pub ended: bool,
}

impl Agreement for Placement {
    fn holder(&self) -> IdentityId {
        tracing::trace!("Reading a placement's provider");
        self.provider
    }
    // An ended placement counts as already expired.
    fn expires_at(&self) -> u64 {
        tracing::trace!("Reading a placement's expiry");
        if self.ended { 0 } else { self.expires_at }
    }
    fn confirmed_at(&self) -> u64 {
        tracing::trace!("Reading a placement's acceptance time");
        self.accepted_at
    }
    fn last_checked(&self) -> Option<u64> {
        tracing::trace!("Reading a placement's last check");
        self.last_checked
    }
}

/// The durable placement catalog of one identity.
pub struct Catalog(Durable<Placement>);

impl Catalog {
    /// Open the catalog at `path` for `owner`.
    /// # Errors
    /// As [`Durable::open`].
    pub fn open(path: &Path, owner: IdentityId) -> Result<Self, CatalogError> {
        tracing::trace!("Opening the client placement catalog");
        Durable::open(
            path,
            owner,
            MAXIMUM_PLACEMENTS,
            MAXIMUM_FILE_BYTES,
            encode,
            decode,
        )
        .map(Self)
    }

    /// Every placement, oldest first.
    pub fn list(&self) -> Vec<Placement> {
        tracing::trace!("Listing client placements");
        self.0.list()
    }

    /// The placement `placement` of `family` at `provider`.
    pub fn get(
        &self,
        family: Family,
        provider: IdentityId,
        placement: [u8; 32],
    ) -> Option<Placement> {
        tracing::trace!("Reading one client placement");
        self.0
            .list()
            .into_iter()
            .find(|p| p.family == family && p.provider == provider && p.placement == placement)
    }

    /// Every placement of one item (its replicas), in insertion order.
    pub fn of_item(&self, family: Family, item: [u8; 32]) -> Vec<Placement> {
        tracing::trace!("Listing the placements of one item");
        self.0
            .list()
            .into_iter()
            .filter(|p| p.family == family && p.item == item)
            .collect()
    }

    /// Record a placement, replacing an earlier record of the same placement at the same provider.
    /// # Errors
    /// `Full` or `Write`; nothing changes on failure.
    pub fn put(&self, placement: Placement) -> Result<(), CatalogError> {
        tracing::trace!("Recording a client placement");
        self.0.update(|entries| {
            entries.retain(|p| {
                !(p.family == placement.family
                    && p.provider == placement.provider
                    && p.placement == placement.placement)
            });
            entries.push(placement);
            Ok(())
        })
    }

    /// Change one recorded placement.
    /// # Errors
    /// `Corrupt` when it is not recorded (nothing changes), `Write` when persisting fails.
    pub fn change(
        &self,
        family: Family,
        provider: IdentityId,
        placement: [u8; 32],
        change: impl FnOnce(&mut Placement),
    ) -> Result<Placement, CatalogError> {
        tracing::trace!("Changing a client placement");
        self.0.update(|entries| {
            let found = entries
                .iter_mut()
                .find(|p| p.family == family && p.provider == provider && p.placement == placement)
                .ok_or(CatalogError::Corrupt)?;
            change(found);
            Ok(found.clone())
        })
    }
}

/// The catalog as the families' requester size port.
pub struct Sizes(pub std::sync::Arc<Catalog>);

impl messaging::service::client::Placements for Sizes {
    // A Messaging payload size this node recorded for that provider's placement; `Denied` otherwise.
    fn payload_size(
        &self,
        _key: OperationKey,
        provider: IdentityId,
        placement: messaging::ids::PlacementId,
    ) -> Result<u64, services::Error> {
        tracing::trace!("Reading a recorded Messaging placement size");
        self.0
            .get(Family::Messaging, provider, placement.0)
            .map(|p| p.size)
            .ok_or(services::Error::Denied)
    }
}

impl hosted_publications::service::client::Placements for Sizes {
    // A hosted content size this node recorded for that host's placement; `Denied` otherwise.
    fn content_size(
        &self,
        _key: OperationKey,
        provider: IdentityId,
        placement: hosted_publications::ids::PlacementId,
    ) -> Result<u64, services::Error> {
        tracing::trace!("Reading a recorded hosted placement size");
        self.0
            .get(Family::Hosted, provider, placement.0)
            .map(|p| p.size)
            .ok_or(services::Error::Denied)
    }
}

// JSON form of one placement.
fn encode(p: &Placement) -> Value {
    tracing::trace!("Encoding a client placement");
    json!({
        "family": match p.family { Family::Messaging => "messaging", Family::Hosted => "hostedPublications" },
        "role": match p.role { Role::Sender => "sender", Role::Recipient => "recipient", Role::Publisher => "publisher" },
        "provider": text::format(p.provider), "contact": p.contact, "placement": hex(&p.placement),
        "item": hex(&p.item), "peer": p.peer.map(text::format), "size": p.size,
        "acceptedAt": p.accepted_at, "expiresAt": p.expires_at, "lastChecked": p.last_checked, "ended": p.ended,
    })
}

// Parse one stored placement strictly.
fn decode(v: &Value) -> Option<Placement> {
    tracing::trace!("Decoding a client placement");
    if v.as_object()?.len() != 12 {
        return None;
    }
    let fixed = |name: &str| -> Option<[u8; 32]> { unhex(v[name].as_str()?)?.try_into().ok() };
    let identity = |value: &Value| text::parse(value.as_str()?).ok();
    let contact = v["contact"].as_str()?;
    if contact.is_empty() || contact.len() > 512 {
        return None;
    }
    Some(Placement {
        family: match v["family"].as_str()? {
            "messaging" => Family::Messaging,
            "hostedPublications" => Family::Hosted,
            _ => return None,
        },
        role: match v["role"].as_str()? {
            "sender" => Role::Sender,
            "recipient" => Role::Recipient,
            "publisher" => Role::Publisher,
            _ => return None,
        },
        provider: identity(&v["provider"])?,
        contact: contact.to_string(),
        placement: fixed("placement")?,
        item: fixed("item")?,
        peer: match &v["peer"] {
            Value::Null => None,
            other => Some(identity(other)?),
        },
        size: v["size"].as_u64()?,
        accepted_at: v["acceptedAt"].as_u64()?,
        expires_at: v["expiresAt"].as_u64()?,
        last_checked: match &v["lastChecked"] {
            Value::Null => None,
            other => Some(other.as_u64()?),
        },
        ended: v["ended"].as_bool()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composition::{node::replicas::report::report, policy::Configured};

    // A sent message placement at provider `p`.
    pub(crate) fn sent(p: u8, item: u8, expires_at: u64) -> Placement {
        Placement {
            family: Family::Messaging,
            role: Role::Sender,
            provider: IdentityId([p; 32]),
            contact: text::format(IdentityId([p; 32])),
            placement: [p; 32],
            item: [item; 32],
            peer: Some(IdentityId([9; 32])),
            size: 120,
            accepted_at: 10,
            expires_at,
            last_checked: None,
            ended: false,
        }
    }

    // Placements survive a reopen, replace by provider and placement, and price only what was recorded.
    #[test]
    fn placements_persist_and_price_only_recorded_sizes() {
        use messaging::service::client::Placements as _;
        let path = super::super::durable::tests::path();
        let me = IdentityId([1; 32]);
        let catalog = Catalog::open(&path, me).unwrap();
        catalog.put(sent(2, 7, 100)).unwrap();
        catalog.put(sent(3, 7, 100)).unwrap();
        catalog
            .put(Placement {
                size: 130,
                ..sent(2, 7, 100)
            })
            .unwrap();
        assert_eq!(catalog.list().len(), 2);
        drop(catalog);
        let catalog = std::sync::Arc::new(Catalog::open(&path, me).unwrap());
        assert_eq!(catalog.of_item(Family::Messaging, [7; 32]).len(), 2);
        let sizes = Sizes(catalog.clone());
        let key = OperationKey {
            requester: me,
            connection: [0; 32],
            stream: 1,
        };
        assert_eq!(
            sizes.payload_size(
                key,
                IdentityId([2; 32]),
                messaging::ids::PlacementId([2; 32])
            ),
            Ok(130)
        );
        assert_eq!(
            sizes.payload_size(
                key,
                IdentityId([4; 32]),
                messaging::ids::PlacementId([2; 32])
            ),
            Err(services::Error::Denied)
        );
        let changed = catalog
            .change(Family::Messaging, IdentityId([3; 32]), [3; 32], |p| {
                p.ended = true
            })
            .unwrap();
        assert!(changed.ended);
        assert_eq!(
            catalog
                .change(Family::Hosted, IdentityId([3; 32]), [3; 32], |_| {})
                .err(),
            Some(CatalogError::Corrupt)
        );
    }

    // An item's placements are its replicas: distinct live providers count, ended or expired ones do not.
    #[test]
    fn placements_report_as_replicas() {
        let policy = Configured::new(Default::default());
        let copies = vec![
            sent(2, 7, 100),
            sent(3, 7, 100),
            Placement {
                ended: true,
                ..sent(4, 7, 100)
            },
        ];
        let r = report(&copies, 50, &policy, 60);
        assert_eq!(r.confirmed, 2);
        assert_eq!(report(&copies, 100, &policy, 60).confirmed, 0);
    }

    // A stored entry with a wrong member count, unknown family or bad identity is corruption.
    #[test]
    fn damaged_entries_are_refused() {
        let good = encode(&sent(2, 7, 100));
        assert!(decode(&good).is_some());
        for (name, value) in [
            ("family", json!("x")),
            ("provider", json!("nope")),
            ("size", json!(-1)),
            ("contact", json!("")),
        ] {
            let mut bad = good.clone();
            bad[name] = value;
            assert!(decode(&bad).is_none(), "{name}");
        }
        let mut extra = good.clone();
        extra["more"] = json!(1);
        assert!(decode(&extra).is_none());
    }
}
