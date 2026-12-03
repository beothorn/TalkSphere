//! The node's signing and agreement authority, shared by every family that signs or decrypts on the node's behalf.
//!
//! Callers: node initialization and the runtime build one [`NodeAuthority`] from the node's protected identity; owner opening
//! hands it to Messaging (receipts, messages), Hosted Publications (publications), feeds (messages) and recipient decryption.
//! The runtime shares the identity Transport already loaded and locked ([`from_credentials`]), so no second store is opened
//! while the node runs. Private keys stay inside Identity; this file only forwards bounded operations.
use crate::{
    composition::{
        messaging::NodeIdentity,
        server::{
            config::{Config, Options},
            credentials::{self, Credentials},
        },
    },
    modules::messaging::{encryption::PersistentAgreement, ports::Signer},
};
use std::{path::Path, sync::Arc};

/// The node's public encryption credential, as the Board `identityEncryption` member a sender looks up.
pub trait EncryptionCredential {
    /// The `identityEncryption` member (identity key, persistent X25519 key and binding signature), or `None` when the
    /// identity cannot provide one; the node then publishes no credential and only opaque messages reach it.
    fn encryption_credential(&self) -> Option<serde_json::Value>;
}

impl<S, E> EncryptionCredential for NodeIdentity<S, E>
where
    S: crate::modules::identity::ports::KeyStore<
            Record = crate::modules::identity::record::CredentialRecord,
        >,
    E: crate::modules::cryptography::ports::Entropy,
{
    // Read the public credential through the protected identity; private keys are never read.
    fn encryption_credential(&self) -> Option<serde_json::Value> {
        tracing::trace!("Reading the node's public encryption credential");
        let public = self.0.public().ok()?;
        Some(crate::modules::messaging::credential::field_value(
            &public.identity.signing_public_key(),
            &public.encryption_public_key,
            &public.binding_signature,
        ))
    }
}

/// Encryption of the node's own data to its persistent key, with the generic CR2SE identity envelope.
pub trait SelfEnvelope {
    /// Encrypt `plaintext` to this node's own encryption credential.
    /// # Errors
    /// A message when the credential is unavailable, randomness is missing or the plaintext is too large.
    fn seal_to_self(&self, plaintext: &[u8]) -> Result<Vec<u8>, String>;
    /// Authenticate and decrypt an envelope sealed to this node; nothing is returned unless it authenticates.
    /// # Errors
    /// A message when the object is not for this node, was changed, or decryption is not authorized.
    fn open_from_self(&self, object: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String>;
}

/// Everything a family needs from the node identity: signing with the node key, agreement with its persistent X25519 key,
/// the public credential binding the two, and envelopes sealed to itself.
pub trait NodeAuthority:
    Signer + PersistentAgreement + EncryptionCredential + SelfEnvelope + Send + Sync
{
}
impl<T: Signer + PersistentAgreement + EncryptionCredential + SelfEnvelope + Send + Sync>
    NodeAuthority for T
{
}

/// Largest object sealed to the node's own key: the profile's largest stored object.
pub const MAXIMUM_SELF_SEALED_BYTES: usize = 1 << 20;

impl<S, E> SelfEnvelope for NodeIdentity<S, E>
where
    S: crate::modules::identity::ports::KeyStore<
            Record = crate::modules::identity::record::CredentialRecord,
        >,
    E: crate::modules::cryptography::ports::Entropy,
{
    // Seal with the node's own public credential as the recipient; the private key is never read.
    fn seal_to_self(&self, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        use crate::modules::cryptography::{
            api::{EncryptRequest, RecipientCredential},
            config::ResourceLimits,
            envelope::encrypt,
            random::SystemEntropy,
        };
        tracing::trace!("Sealing local data to the node's own encryption key");
        let public = self
            .0
            .public()
            .map_err(|_| "the node's credential is unavailable".to_string())?;
        let recipient = RecipientCredential {
            identity_id: public.identity.id().0,
            signing_public_key: public.identity.signing_public_key(),
            encryption_public_key: public.encryption_public_key,
            binding_signature: public.binding_signature,
        };
        let limits =
            ResourceLimits::new(MAXIMUM_SELF_SEALED_BYTES, MAXIMUM_SELF_SEALED_BYTES + 4096)
                .map_err(|_| "the envelope limits are invalid".to_string())?;
        encrypt::encrypt(
            EncryptRequest {
                plaintext,
                recipient: &recipient,
                limits,
            },
            &mut SystemEntropy,
        )
        .map_err(|_| "the object could not be sealed to the node's key".to_string())
    }

    // Open through Identity's decrypt authority, which authenticates the whole envelope first.
    fn open_from_self(&self, object: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
        tracing::trace!("Opening local data sealed to the node's own key");
        self.0
            .decrypt_generic(object)
            .map_err(|_| "the object is not sealed to this node or was changed".to_string())
    }
}

/// The authority of a node whose credentials are already loaded, sharing their protected identity and lock.
pub fn from_credentials(credentials: &Credentials) -> Arc<dyn NodeAuthority> {
    tracing::trace!("Sharing the loaded node identity with the service families");
    Arc::new(NodeIdentity(credentials.identity.protected()))
}

/// Load the authority of the protected identity store at `identity_store`, for a caller that has not loaded credentials
/// (node initialization). The store stays locked while the returned authority lives.
/// # Errors
/// A missing, locked or inconsistent identity store; no key is created.
pub fn load(identity_store: &Path) -> Result<Arc<dyn NodeAuthority>, String> {
    tracing::trace!("Loading the node identity authority");
    let failed = |_| "the node identity could not be loaded".to_string();
    let options = Options::local(identity_store.to_path_buf())
        .map_err(|_| "the node identity path is invalid".to_string())?;
    let config =
        Config::new(options).map_err(|_| "the node identity path is invalid".to_string())?;
    let loaded = credentials::load(&config, false).map_err(failed)?;
    Ok(from_credentials(&loaded))
}

/// A fresh protected identity created at `store` and loaded as an authority, for tests that sign.
#[cfg(test)]
pub(crate) fn fresh(store: &Path) -> Arc<dyn NodeAuthority> {
    crate::composition::node::init::create_identity(store).unwrap();
    load(store).unwrap()
}

/// A test authority with a fixed identity that refuses every signature and agreement, for owners whose tests never sign.
#[cfg(test)]
pub(crate) struct Unsigned(pub crate::modules::identity::api::IdentityId);
#[cfg(test)]
impl Signer for Unsigned {
    // The fixed identity under test.
    fn identity(&self) -> crate::modules::identity::api::IdentityId {
        self.0
    }
    // No key: an all-zero public key that no signature verifies against.
    fn public_key(&self) -> [u8; 32] {
        [0; 32]
    }
    // Every signature is refused.
    fn sign(
        &self,
        _: &[u8],
    ) -> Result<crate::modules::messaging::ids::Signature, crate::modules::messaging::error::Error>
    {
        Err(crate::modules::messaging::error::Error::Unavailable)
    }
}
#[cfg(test)]
impl EncryptionCredential for Unsigned {
    // No key, so no credential.
    fn encryption_credential(&self) -> Option<serde_json::Value> {
        None
    }
}
#[cfg(test)]
impl SelfEnvelope for Unsigned {
    // No key, so nothing is sealed or opened.
    fn seal_to_self(&self, _: &[u8]) -> Result<Vec<u8>, String> {
        Err("no key".into())
    }
    fn open_from_self(&self, _: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
        Err("no key".into())
    }
}
#[cfg(test)]
impl PersistentAgreement for Unsigned {
    // Every agreement is refused.
    fn agree(
        &self,
        _: &[u8; 32],
    ) -> Result<
        crate::modules::cryptography::secrets::Secret<
            crate::modules::cryptography::secrets::Shared,
        >,
        crate::modules::messaging::error::Error,
    > {
        Err(crate::modules::messaging::error::Error::Invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A loaded authority signs as the node identity with a verifiable signature, agrees with a remote key, and holds the
    // store lock so a second load is refused until it is dropped.
    #[test]
    fn a_loaded_authority_signs_agrees_and_holds_the_lock() {
        let root = std::env::temp_dir().join(format!("node-authority-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let id = crate::composition::node::init::initialize(&root, None).unwrap();
        let store = crate::composition::node::layout::Layout::new(&root).identity();
        let authority = load(&store).unwrap();
        assert_eq!(authority.identity(), id);
        let signature = authority.sign(b"journey").unwrap();
        crate::modules::cryptography::primitives::signature::verify(
            &authority.public_key(),
            b"journey",
            &signature.0,
            64,
        )
        .unwrap();
        let remote = x25519_dalek::PublicKey::from(&x25519_dalek::StaticSecret::from([5u8; 32]));
        assert!(authority.agree(remote.as_bytes()).is_ok());
        // Data sealed to the node opens only unchanged; the envelope is 148 bytes larger than the plaintext.
        let sealed = authority.seal_to_self(b"private object").unwrap();
        assert_eq!(sealed.len(), 14 + 148);
        let opened = authority.open_from_self(&sealed).map(|p| p.to_vec());
        assert_eq!(opened, Ok(b"private object".to_vec()));
        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(authority.open_from_self(&tampered).is_err());
        // The published credential verifies for this identity and names the key agreement uses.
        let board =
            serde_json::json!({"identityEncryption": authority.encryption_credential().unwrap()});
        let key = crate::modules::messaging::credential::find_recipient_key(&board, id)
            .unwrap()
            .unwrap();
        assert_eq!(key.identity_public_key, authority.public_key());
        assert!(
            crate::modules::messaging::credential::find_recipient_key(
                &board,
                crate::modules::identity::api::IdentityId([9; 32])
            )
            .is_err()
        );
        assert!(load(&store).is_err());
        drop(authority);
        assert!(load(&store).is_ok());
        assert!(load(&root.join("absent")).is_err());
    }
}
