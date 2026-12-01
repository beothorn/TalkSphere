//! Node administration commands; private keys and object content never become CLI output.
use std::path::Path;

// Create a fresh node only on an explicit request and print its public identity.
#[cfg(target_os = "linux")]
pub(super) fn init(root: &Path, config: Option<&Path>) -> Result<String, String> {
    use crate::composition::node::init;
    use crate::modules::identity::text;
    tracing::trace!("Executing explicit node initialization");
    let document = config.map(init::read_document).transpose()?;
    init::initialize(root, document.as_deref()).map(text::format)
}
// Inspect an existing node root without starting it.
#[cfg(target_os = "linux")]
pub(super) fn show(root: &Path) -> Result<String, String> {
    tracing::trace!("Executing node inspection");
    crate::composition::node::init::describe(root)
}
// Unsupported platforms must not fall back to unprotected storage.
#[cfg(not(target_os = "linux"))]
pub(super) fn init(_root: &Path, _config: Option<&Path>) -> Result<String, String> {
    tracing::trace!("Rejecting unsupported node platform");
    Err("the node is unsupported on this platform".into())
}
// Unsupported platforms must not fall back to unprotected storage.
#[cfg(not(target_os = "linux"))]
pub(super) fn show(_root: &Path) -> Result<String, String> {
    tracing::trace!("Rejecting unsupported node platform");
    Err("the node is unsupported on this platform".into())
}

/// What `node-api-token` does for one client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TokenAction {
    /// Create the client and write its token to a new file.
    Create(std::path::PathBuf),
    /// Revoke the client.
    Revoke,
}

// Create or revoke a Node API client token in an existing node root; the token itself is printed nowhere.
#[cfg(target_os = "linux")]
pub(super) fn api_token(root: &Path, client: &str, action: &TokenAction) -> Result<String, String> {
    use crate::{
        composition::node::api::clients_path,
        modules::node_api::tokens::{self, TokenError},
    };
    tracing::trace!("Managing a Node API client token");
    if !root.join("public-id").exists() {
        return Err("the node root does not exist; run node-init first".into());
    }
    let clients = clients_path(root);
    let message = |error| match error {
        TokenError::Name => "the client name must be 1 to 32 lowercase letters, digits, - or _",
        TokenError::Exists => match action {
            TokenAction::Create(_) => "a client with that name already exists; revoke it first",
            TokenAction::Revoke => "no client has that name",
        },
        TokenError::File => "the token file must be new and creatable",
        TokenError::Store => "the client list could not be read or written",
        TokenError::Random => "no randomness is available",
    };
    match action {
        TokenAction::Create(file) => tokens::create(&clients, client, file)
            .map(|()| {
                format!(
                    "created client {client}; its token is in {}\n",
                    file.display()
                )
            })
            .map_err(|e| message(e).to_string()),
        TokenAction::Revoke => tokens::revoke(&clients, client)
            .map(|()| format!("revoked client {client}\n"))
            .map_err(|e| message(e).to_string()),
    }
}
// Unsupported platforms have no node.
#[cfg(not(target_os = "linux"))]
pub(super) fn api_token(
    _root: &Path,
    _client: &str,
    _action: &TokenAction,
) -> Result<String, String> {
    Err("the node is unsupported on this platform".into())
}
