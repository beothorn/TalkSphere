//! Discovery keys and XOR distance (CR2SE Discovery section 10).
//!
//! Callers: the indexer when ordering candidate indexers and share hosts, and the requester's iterative lookup. The identity key
//! is the raw identity ID (CR2SE bugs/0012); share and trust keys hash a domain string with the target. The distance between
//! two 32-byte values is their XOR read as an unsigned 256-bit big-endian integer, so comparing the XOR bytes lexicographically
//! compares distances. Distance is an ordering rule only, never evidence of honesty or reachability.
use super::codec::ShareId;
use crate::modules::{cryptography::primitives::hash, identity::api::IdentityId};

/// Domain string of share keys.
pub const SHARE_KEY_DOMAIN: &[u8] = b"CR2SE-DISCOVERY-SHARE-KEY-V1";
/// Domain string of trust keys.
pub const TRUST_KEY_DOMAIN: &[u8] = b"CR2SE-DISCOVERY-TRUST-KEY-V1";

/// A 32-byte value used to place and search for records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DiscoveryKey(pub [u8; 32]);

/// The key of an identity's address records: the identity ID itself.
pub fn identity_key(identity: IdentityId) -> DiscoveryKey {
    DiscoveryKey(identity.0)
}

/// The key of a share's availability records: `SHA-256("CR2SE-DISCOVERY-SHARE-KEY-V1" || shareId)`.
pub fn share_key(share: ShareId) -> DiscoveryKey {
    domain_hash(SHARE_KEY_DOMAIN, &share.0)
}

/// The key of trust records about a subject: `SHA-256("CR2SE-DISCOVERY-TRUST-KEY-V1" || subjectId)`.
pub fn trust_key(subject: IdentityId) -> DiscoveryKey {
    domain_hash(TRUST_KEY_DOMAIN, &subject.0)
}

/// The XOR distance of `node` from `key`, as big-endian bytes whose lexicographic order is the distance order.
pub fn distance(node: IdentityId, key: DiscoveryKey) -> [u8; 32] {
    std::array::from_fn(|i| node.0[i] ^ key.0[i])
}

// SHA-256 of a domain string followed by a 32-byte target; the input is a fixed 60 bytes, so hashing cannot exceed its bound.
fn domain_hash(domain: &[u8], target: &[u8; 32]) -> DiscoveryKey {
    let mut input = Vec::with_capacity(domain.len() + 32);
    input.extend_from_slice(domain);
    input.extend_from_slice(target);
    DiscoveryKey(hash::sha256(&input, input.len()).unwrap_or([0; 32]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::hosted_publications::signing::tests::Vectors;

    // DI-10: the identity key is the raw ID and the share and trust keys match independently computed hashes.
    #[test]
    fn keys_match_the_independent_vectors() {
        let v = Vectors::parse(include_str!("fixtures/vectors.md"));
        let id = IdentityId(v.bytes("keys", "distanceLeft").try_into().unwrap());
        assert_eq!(identity_key(id).0, id.0);
        let share = ShareId(v.bytes("keys", "shareId").try_into().unwrap());
        assert_eq!(share_key(share).0.to_vec(), v.bytes("keys", "shareKey"));
        let subject = IdentityId(v.bytes("keys", "subjectId").try_into().unwrap());
        assert_eq!(trust_key(subject).0.to_vec(), v.bytes("keys", "trustKey"));
        let right = DiscoveryKey(v.bytes("keys", "distanceRight").try_into().unwrap());
        assert_eq!(distance(id, right).to_vec(), v.bytes("keys", "distance"));
    }

    // DI-10: lexicographic order of XOR bytes is the unsigned big-endian order, decided by the most significant differing bit.
    #[test]
    fn distance_order_is_big_endian() {
        let key = DiscoveryKey([0; 32]);
        let mut near = [0xff; 32];
        near[0] = 0x00;
        let mut far = [0; 32];
        far[0] = 0x01;
        assert!(distance(IdentityId(near), key) < distance(IdentityId(far), key));
        assert_eq!(distance(IdentityId(key.0), key), [0; 32]);
    }
}
