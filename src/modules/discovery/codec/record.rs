//! Signed, expiring Discovery records: address, share and trust (CR2SE Discovery sections 2, 3 and 5 to 7).
//!
//! Callers: the indexer, the requester's local checks, node composition publishing its own address record and, later, Public
//! File Sharing catalogs, which need these codecs without an indexer. A record is its exact domain-separated signing bytes
//! followed by one 64-byte Ed25519 signature; integers are big-endian and IDs their exact 32 bytes. The record ID is SHA-256 of
//! the signing bytes, excluding the signature. A [`Record`] value exists only after its structure, its signer's identity
//! derivation and its signature were verified, so holders never need to re-check them. Verification proves only who made the
//! statement, never that it is true, current or reachable; currency is decided separately against a clock and terms.
use super::endpoint::{self, Endpoint};
use crate::modules::{
    cryptography::{
        credential,
        primitives::{hash, signature},
    },
    discovery::error::Error,
    identity::api::IdentityId,
    messaging::ports::Signer,
};
use std::sync::Arc;

/// Domain separator of address records.
pub const ADDRESS_DOMAIN: &[u8] = b"CR2SE-DISCOVERY-ADDRESS-V1";
/// Domain separator of share records.
pub const SHARE_DOMAIN: &[u8] = b"CR2SE-DISCOVERY-SHARE-V1";
/// Domain separator of trust records.
pub const TRUST_DOMAIN: &[u8] = b"CR2SE-DISCOVERY-TRUST-V1";
/// Trust score meaning 1.000000000 trust; scores are exact billionths in `0 ..= MAXIMUM_SCORE`.
pub const MAXIMUM_SCORE: u32 = 1_000_000_000;
/// Bytes of the trailing Ed25519 signature.
pub const SIGNATURE_BYTES: usize = 64;

/// The 32-byte SHA-256 of a record's signing bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecordId(pub [u8; 32]);

/// The 32-byte SHA-256 of a Public File Sharing share's canonical manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShareId(pub [u8; 32]);

/// The three record kinds of version one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Network endpoints of an identity.
    Address,
    /// A host's availability claim for one share.
    Share,
    /// An evaluator's published trust score for one subject.
    Trust,
}

/// The kind-specific statement of a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// One or more endpoints, in canonical order; the whole set is replaced by a newer record.
    Address(Vec<Endpoint>),
    /// Whether the host currently claims to serve the share; `false` withdraws an earlier claim.
    Share {
        /// The share the claim is about.
        share_id: ShareId,
        /// `true` claims availability, `false` withdraws it.
        available: bool,
    },
    /// A published local trust score.
    Trust {
        /// The evaluated identity.
        subject: IdentityId,
        /// Exact billionths of trust, `0 ..= 1000000000`; zero is a statement of distrust, unlike no record.
        score: u32,
    },
}

impl Body {
    /// The record kind of this statement.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Address(_) => Kind::Address,
            Self::Share { .. } => Kind::Share,
            Self::Trust { .. } => Kind::Trust,
        }
    }
}

/// What a signer chooses when it creates a record; its identity and key come from the signer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    /// Signer-controlled sequence that supersedes older records of the same key.
    pub sequence: u64,
    /// The signer's claimed creation time, Unix seconds.
    pub issued_at: u64,
    /// Unix seconds after which the record is never current; strictly after `issued_at`.
    pub expires_at: u64,
    /// The statement.
    pub body: Body,
}

/// The independently sequenced key a record supersedes within: its signer, plus the share or subject when it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RecordKey {
    /// Address records of one identity.
    Address(IdentityId),
    /// Share records of one host about one share.
    Share(IdentityId, ShareId),
    /// Trust records of one evaluator about one subject.
    Trust(IdentityId, IdentityId),
}

/// A structurally valid record whose signer derivation and signature have been verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    signer: IdentityId,
    public_key: [u8; 32],
    claim: Claim,
    id: RecordId,
    encoded: Arc<[u8]>,
}

impl Record {
    /// Decode and verify one complete encoded record.
    ///
    /// `maximum_endpoints` is the caller's bound on endpoints of an address record: the selected offering's
    /// `maximumEndpointsPerRecord`, or the requester's own stricter limit.
    /// # Errors
    /// `Invalid` for an unknown domain, truncated or trailing bytes, a non-canonical, duplicate or excessive endpoint set, a share
    /// availability byte other than 0 or 1, a score above 1000000000, `issuedAt >= expiresAt`, a signer ID that does not derive
    /// from the public key, or a signature that does not verify.
    pub fn decode(bytes: &[u8], maximum_endpoints: u16) -> Result<Self, Error> {
        tracing::trace!("Decoding and verifying a signed Discovery record");
        let signed_length = bytes
            .len()
            .checked_sub(SIGNATURE_BYTES)
            .ok_or(Error::Invalid)?;
        let (signing, signature_bytes) = bytes.split_at(signed_length);
        let mut reader = Reader(signing);
        let kind = if reader.prefix(ADDRESS_DOMAIN) {
            Kind::Address
        } else if reader.prefix(SHARE_DOMAIN) {
            Kind::Share
        } else if reader.prefix(TRUST_DOMAIN) {
            Kind::Trust
        } else {
            return Err(Error::Invalid);
        };
        let signer = IdentityId(reader.array()?);
        let public_key: [u8; 32] = reader.array()?;
        let target: Option<[u8; 32]> = match kind {
            Kind::Address => None,
            Kind::Share | Kind::Trust => Some(reader.array()?),
        };
        let sequence = reader.u64()?;
        let issued_at = reader.u64()?;
        let expires_at = reader.u64()?;
        let body = match (kind, target) {
            (Kind::Address, _) => Body::Address(reader.endpoints(maximum_endpoints)?),
            (Kind::Share, Some(share)) => Body::Share {
                share_id: ShareId(share),
                available: match reader.array::<1>()? {
                    [0] => false,
                    [1] => true,
                    _ => return Err(Error::Invalid),
                },
            },
            (_, Some(subject)) => Body::Trust {
                subject: IdentityId(subject),
                score: u32::from_be_bytes(reader.array()?),
            },
            (_, None) => return Err(Error::Invalid),
        };
        if !reader.0.is_empty() {
            return Err(Error::Invalid);
        }
        if let Body::Trust { score, .. } = &body
            && *score > MAXIMUM_SCORE
        {
            return Err(Error::Invalid);
        }
        if issued_at >= expires_at {
            return Err(Error::Invalid);
        }
        let derived = credential::identity_id(&public_key).map_err(|_| Error::Invalid)?;
        if derived != signer.0 {
            return Err(Error::Invalid);
        }
        signature::verify(&public_key, signing, signature_bytes, signing.len())
            .map_err(|_| Error::Invalid)?;
        let id = RecordId(hash::sha256(signing, signing.len()).map_err(|_| Error::Invalid)?);
        Ok(Self {
            signer,
            public_key,
            claim: Claim {
                sequence,
                issued_at,
                expires_at,
                body,
            },
            id,
            encoded: Arc::from(bytes),
        })
    }

    /// Sign a claim with the signer's identity key and return the verified record.
    /// # Errors
    /// `Invalid` when the claim breaks a record rule (empty or duplicate endpoints, `issued_at >= expires_at`, a score above
    /// 1000000000); `Unavailable` when the signer cannot sign.
    pub fn sign(signer: &dyn Signer, claim: Claim) -> Result<Self, Error> {
        tracing::trace!("Signing a Discovery record");
        let signer_id = signer.identity();
        let public_key = signer.public_key();
        let mut bytes = signing_bytes(signer_id, &public_key, &claim)?;
        let signature = signer.sign(&bytes).map_err(|_| Error::Unavailable)?;
        bytes.extend_from_slice(&signature.0);
        // Decoding what was just built applies every record rule once, in one place.
        Self::decode(&bytes, u16::MAX)
    }

    /// The identity whose key verifies the signature (the address identity, host or evaluator).
    pub fn signer(&self) -> IdentityId {
        self.signer
    }

    /// The signer's Ed25519 public key.
    pub fn public_key(&self) -> [u8; 32] {
        self.public_key
    }

    /// The signed statement and its times.
    pub fn claim(&self) -> &Claim {
        &self.claim
    }

    /// The record kind.
    pub fn kind(&self) -> Kind {
        self.claim.body.kind()
    }

    /// The record ID: SHA-256 of the signing bytes.
    pub fn id(&self) -> RecordId {
        self.id
    }

    /// The exact complete encoded bytes, signature included.
    pub fn bytes(&self) -> &[u8] {
        &self.encoded
    }

    /// The exact signing bytes: the encoded record without its signature.
    pub fn signing_bytes(&self) -> &[u8] {
        &self.encoded[..self.encoded.len() - SIGNATURE_BYTES]
    }

    /// The key within which sequences supersede each other.
    pub fn key(&self) -> RecordKey {
        match &self.claim.body {
            Body::Address(_) => RecordKey::Address(self.signer),
            Body::Share { share_id, .. } => RecordKey::Share(self.signer, *share_id),
            Body::Trust { subject, .. } => RecordKey::Trust(self.signer, *subject),
        }
    }

    /// The supersession order of section 5: sequence, then issue time.
    pub fn version(&self) -> (u64, u64) {
        (self.claim.sequence, self.claim.issued_at)
    }
}

/// The exact signing bytes of a claim by `signer` with `public_key`.
/// # Errors
/// `Invalid` for an empty, duplicate or oversized endpoint set.
pub fn signing_bytes(
    signer: IdentityId,
    public_key: &[u8; 32],
    claim: &Claim,
) -> Result<Vec<u8>, Error> {
    tracing::trace!("Building Discovery record signing bytes");
    let mut bytes = Vec::with_capacity(160);
    let domain = match claim.body.kind() {
        Kind::Address => ADDRESS_DOMAIN,
        Kind::Share => SHARE_DOMAIN,
        Kind::Trust => TRUST_DOMAIN,
    };
    bytes.extend_from_slice(domain);
    bytes.extend_from_slice(&signer.0);
    bytes.extend_from_slice(public_key);
    match &claim.body {
        Body::Address(_) => {}
        Body::Share { share_id, .. } => bytes.extend_from_slice(&share_id.0),
        Body::Trust { subject, .. } => bytes.extend_from_slice(&subject.0),
    }
    bytes.extend_from_slice(&claim.sequence.to_be_bytes());
    bytes.extend_from_slice(&claim.issued_at.to_be_bytes());
    bytes.extend_from_slice(&claim.expires_at.to_be_bytes());
    match &claim.body {
        Body::Address(endpoints) => {
            let set = endpoint::canonical_set(endpoints)?;
            bytes.extend_from_slice(&(set.len() as u16).to_be_bytes());
            set.iter().for_each(|e| bytes.extend_from_slice(e));
        }
        Body::Share { available, .. } => bytes.push(u8::from(*available)),
        Body::Trust { score, .. } => bytes.extend_from_slice(&score.to_be_bytes()),
    }
    Ok(bytes)
}

// A cursor over untrusted bytes that never reads past the end and never allocates from a declared count.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    // Consume `prefix` when the bytes start with it.
    fn prefix(&mut self, prefix: &[u8]) -> bool {
        match self.0.strip_prefix(prefix) {
            Some(rest) => {
                self.0 = rest;
                true
            }
            None => false,
        }
    }

    // Consume exactly N bytes.
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (head, rest) = self.0.split_first_chunk::<N>().ok_or(Error::Invalid)?;
        self.0 = rest;
        Ok(*head)
    }

    // Consume a big-endian u64.
    fn u64(&mut self) -> Result<u64, Error> {
        self.array().map(u64::from_be_bytes)
    }

    // Consume an endpoint count in `1 ..= maximum` and that many endpoints in strictly ascending canonical order.
    fn endpoints(&mut self, maximum: u16) -> Result<Vec<Endpoint>, Error> {
        let count = u16::from_be_bytes(self.array()?);
        if count == 0 || count > maximum {
            return Err(Error::Invalid);
        }
        let mut endpoints: Vec<Endpoint> = Vec::new();
        let mut previous: Option<&[u8]> = None;
        for _ in 0..count {
            let (endpoint, used) = Endpoint::decode_prefix(self.0)?;
            let (current, rest) = self.0.split_at(used);
            if previous.is_some_and(|p| p >= current) {
                return Err(Error::Invalid);
            }
            previous = Some(current);
            self.0 = rest;
            endpoints.push(endpoint);
        }
        Ok(endpoints)
    }
}

#[cfg(test)]
#[path = "record_tests.rs"]
pub(crate) mod tests;
