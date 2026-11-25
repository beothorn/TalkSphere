//! Signing a message as its publisher and verifying provenance as a reader (specification sections 5 and 6).
//!
//! Callers: local publication, the feed store, the read service's local check and the reader. The signature covers
//! `ASCII("CR2SE-OPEN-SOCIAL-SIGNATURE-V1") || SHA-256(canonical message bytes)`. A reader never trusts a supplied `messageHash`: it recalculates the
//! hash, derives the CR2SE ID from the public key and requires it to equal both the message's `publisherId` and the feed's authenticated provider.
use super::{
    error::Error,
    message::{Content, Message},
    terms::Limits,
};
use crate::modules::{
    cryptography::{
        credential,
        primitives::{hash, signature},
    },
    identity::api::IdentityId,
    messaging::ports::Signer,
};

/// The exact ASCII prefix of the signing bytes.
pub const SIGNATURE_PREFIX: &[u8] = b"CR2SE-OPEN-SOCIAL-SIGNATURE-V1";

/// The exact message signing bytes for a message hash.
pub fn signing_bytes(message_hash: &[u8; 32]) -> Vec<u8> {
    tracing::trace!("Building feed message signing bytes");
    let mut bytes = SIGNATURE_PREFIX.to_vec();
    bytes.extend_from_slice(message_hash);
    bytes
}

/// The SHA-256 of the canonical message bytes of `content`.
/// # Errors
/// As [`Content::canonical_bytes`].
pub fn message_hash(content: &Content, limits: &Limits) -> Result<[u8; 32], Error> {
    tracing::trace!("Hashing canonical feed message bytes");
    let bytes = content.canonical_bytes(limits)?;
    hash::sha256(&bytes, bytes.len()).map_err(|_| Error::Limit)
}

/// Sign `content` with the publisher's identity key.
/// # Errors
/// `Invalid` when `content.publisher_id` is not the signer's identity or the content breaks a rule; `Limit` above `limits`; `Unavailable` when the key cannot sign.
pub fn sign(signer: &dyn Signer, content: Content, limits: &Limits) -> Result<Message, Error> {
    tracing::trace!("Signing a feed message");
    if content.publisher_id != signer.identity() {
        return Err(Error::Invalid);
    }
    let message_hash = message_hash(&content, limits)?;
    let publisher_signature = signer.sign(&signing_bytes(&message_hash))?.0;
    Ok(Message {
        content,
        publisher_public_key: signer.public_key(),
        publisher_signature,
        message_hash,
    })
}

/// Verify a complete message as a reader (and as an importing publisher): identity derivation, feed ownership, field rules, hash and signature, in that order.
/// # Errors
/// `Invalid` for the first check that fails (the error names no field, so a caller cannot probe which rule rejected a value); `Limit` for a value above `limits`.
pub fn verify(
    message: &Message,
    expected_publisher: IdentityId,
    limits: &Limits,
) -> Result<(), Error> {
    tracing::trace!("Verifying a feed message");
    let derived =
        credential::identity_id(&message.publisher_public_key).map_err(|_| Error::Invalid)?;
    if derived != message.content.publisher_id.0
        || message.content.publisher_id != expected_publisher
    {
        return Err(Error::Invalid);
    }
    let calculated = message_hash(&message.content, limits)?;
    if calculated != message.message_hash {
        return Err(Error::Invalid);
    }
    signature::verify(
        &message.publisher_public_key,
        &signing_bytes(&calculated),
        &message.publisher_signature,
        SIGNATURE_PREFIX.len() + 32,
    )
    .map_err(|_| Error::Invalid)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::{
        cryptography::secrets::{Secret, Signing},
        messaging::{error::Error as MessagingError, ids::Signature},
        public_feeds::{
            message::tests::{content_of, wide},
            vectors::vectors,
        },
    };
    use zeroize::Zeroizing;

    /// The vector publisher: the specification's RFC 8032 seed with a real Ed25519 key.
    pub(crate) struct VectorPublisher {
        secret: Secret<Signing>,
        key: [u8; 32],
    }

    impl VectorPublisher {
        /// The publisher built from the specification seed.
        pub(crate) fn new() -> Self {
            Self::from_seed(vectors().seed)
        }
        /// A publisher for an explicit seed.
        pub(crate) fn from_seed(seed: [u8; 32]) -> Self {
            let key = ed25519_dalek::SigningKey::from_bytes(&seed)
                .verifying_key()
                .to_bytes();
            Self {
                secret: Secret::new(Zeroizing::new(seed)),
                key,
            }
        }
    }

    impl Signer for VectorPublisher {
        // The identity derived from the public key.
        fn identity(&self) -> IdentityId {
            IdentityId(credential::identity_id(&self.key).unwrap())
        }
        // The public key.
        fn public_key(&self) -> [u8; 32] {
            self.key
        }
        // A real Ed25519 signature.
        fn sign(&self, message: &[u8]) -> Result<Signature, MessagingError> {
            signature::sign(
                &self.secret,
                message,
                crate::modules::hosted_publications::signing::MAXIMUM_SIGNING_BYTES,
            )
            .map(Signature)
            .map_err(|_| MessagingError::Invalid)
        }
    }

    // The signed vector message of `v`.
    fn signed(v: &crate::modules::public_feeds::vectors::Vector) -> Message {
        let all = vectors();
        sign(
            &VectorPublisher::new(),
            content_of(v, all.publisher_id, all.message_id),
            &wide(),
        )
        .unwrap()
    }

    // PF-01: the vector publisher's identity is SHA-256(0x01 0x01 || key); hashing and signing the specification vector reproduces the pinned hash and
    // signature, the signing input is the domain-separated hash, and the independent PyNaCl signatures verify.
    #[test]
    fn signing_reproduces_the_independent_vectors() {
        let all = vectors();
        let publisher = VectorPublisher::new();
        assert_eq!(publisher.public_key(), all.public_key);
        assert_eq!(publisher.identity().0, all.publisher_id);
        for (name, v) in all.messages() {
            let message = signed(v);
            assert_eq!(message.message_hash, v.message_hash, "{name}");
            assert_eq!(message.publisher_signature, v.signature, "{name}");
            assert_eq!(
                verify(&message, publisher.identity(), &wide()),
                Ok(()),
                "{name}"
            );
        }
        let expected = {
            let mut bytes = b"CR2SE-OPEN-SOCIAL-SIGNATURE-V1".to_vec();
            bytes.extend_from_slice(&all.pf01.message_hash);
            bytes
        };
        assert_eq!(signing_bytes(&all.pf01.message_hash), expected);
        assert_eq!(expected.len(), 62);
    }

    // PF-01: the legacy fixture (ID = SHA-256(key) alone) has a signature valid for its own bytes, yet a reader rejects it because the CR2SE identity differs.
    #[test]
    fn the_legacy_identity_vector_is_rejected() {
        let all = vectors();
        let legacy_id = IdentityId(all.legacy_id);
        let message = Message {
            content: content_of(&all.legacy, all.legacy_id, all.message_id),
            publisher_public_key: all.public_key,
            publisher_signature: all.legacy.signature,
            message_hash: all.legacy.message_hash,
        };
        // The independent signature is genuine for the legacy bytes.
        assert!(
            signature::verify(
                &all.public_key,
                &signing_bytes(&message.message_hash),
                &message.publisher_signature,
                62
            )
            .is_ok()
        );
        assert_eq!(verify(&message, legacy_id, &wide()), Err(Error::Invalid));
        assert_eq!(
            verify(&message, IdentityId(all.publisher_id), &wide()),
            Err(Error::Invalid)
        );
    }

    // PF-04: a key deriving another ID, a feed owned by someone else, a mutated signature, a false supplied hash, tampered text and attachments, and an
    // altered optional presence are each rejected.
    #[test]
    fn provenance_failures_are_rejected() {
        let all = vectors();
        let owner = IdentityId(all.publisher_id);
        let base = signed(&all.pf02);
        assert_eq!(verify(&base, owner, &wide()), Ok(()));
        assert_eq!(
            verify(&base, IdentityId([9; 32]), &wide()),
            Err(Error::Invalid)
        );
        type Edit = (&'static str, fn(&mut Message));
        let cases: Vec<Edit> = vec![
            ("other key", |m| m.publisher_public_key[0] ^= 1),
            ("signature", |m| m.publisher_signature[10] ^= 1),
            ("false hash", |m| m.message_hash[0] ^= 1),
            ("body", |m| m.content.body.push('!')),
            ("time", |m| m.content.published_at += 1),
            ("id", |m| m.content.message_id[0] ^= 1),
            ("alt", |m| {
                m.content.attachments[1].alt_text = Some("changed".into())
            }),
            ("order", |m| m.content.attachments.reverse()),
            ("name presence", |m| {
                m.content.attachments[0].file_name = Some(String::new())
            }),
            ("data", |m| m.content.attachments[0].data[0] ^= 1),
            ("size", |m| m.content.attachments[0].data_size += 1),
        ];
        for (name, edit) in cases {
            let mut m = base.clone();
            edit(&mut m);
            assert!(verify(&m, owner, &wide()).is_err(), "{name}");
        }
        // A limit below the message is a limit failure, not an authentic message.
        let mut tight = wide();
        tight.maximum_message_bytes = 10;
        assert_eq!(verify(&base, owner, &tight), Err(Error::Limit));
    }

    // Signing refuses content owned by another identity, content that breaks a rule and a signer that cannot sign.
    #[test]
    fn signing_refuses_bad_inputs() {
        let all = vectors();
        let publisher = VectorPublisher::new();
        let mut content = content_of(&all.pf01, all.publisher_id, all.message_id);
        content.publisher_id = IdentityId([1; 32]);
        assert_eq!(
            sign(&publisher, content, &wide()).err(),
            Some(Error::Invalid)
        );
        let mut empty = content_of(&all.pf01, all.publisher_id, all.message_id);
        empty.body.clear();
        assert_eq!(sign(&publisher, empty, &wide()).err(), Some(Error::Invalid));
        struct Broken(IdentityId);
        impl Signer for Broken {
            fn identity(&self) -> IdentityId {
                self.0
            }
            fn public_key(&self) -> [u8; 32] {
                [0; 32]
            }
            fn sign(&self, _: &[u8]) -> Result<Signature, MessagingError> {
                Err(MessagingError::Unavailable)
            }
        }
        let content = content_of(&all.pf01, all.publisher_id, all.message_id);
        assert_eq!(
            sign(&Broken(IdentityId(all.publisher_id)), content, &wide()).err(),
            Some(Error::Unavailable)
        );
    }
}
