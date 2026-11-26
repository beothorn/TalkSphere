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

/// Everything a family needs from the node identity: signing with the node key and agreement with its persistent X25519 key.
pub trait NodeAuthority: Signer + PersistentAgreement + Send + Sync {}
impl<T: Signer + PersistentAgreement + Send + Sync> NodeAuthority for T {}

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
        assert!(load(&store).is_err());
        drop(authority);
        assert!(load(&store).is_ok());
        assert!(load(&root.join("absent")).is_err());
    }
}
