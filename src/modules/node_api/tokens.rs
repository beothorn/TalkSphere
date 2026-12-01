//! Client capability tokens: creation, revocation and constant-time matching.
//!
//! Callers: the `node-api-token` command (create and revoke) and the session loop (match at `session.open`). Each named
//! client has an independent random 32-byte token (CR2SE Node API "Connection, authentication, and version"). The token
//! itself is written once, as padded Base64, to a new owner-only file the operator hands to the client; the node keeps
//! only its SHA-256 in `clients.json`, so reading the node root never reveals a token. Matching hashes the presented token
//! and compares it with every stored hash without stopping early. The file is read again at every session opening, so
//! creating or revoking a client takes effect without restarting the node.
use crate::modules::{
    cryptography::primitives::hash, messaging::file_io::write_atomic, peer_protocol::base64,
};
use serde_json::{Map, Value, json};
use std::{
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    time::{Duration, Instant},
};

/// Bytes in one token.
pub const TOKEN_BYTES: usize = 32;

/// Why a token operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    /// The client name is not 1 to 32 lowercase letters, digits, `-` or `_`.
    Name,
    /// A client with that name already exists, or does not exist for revocation.
    Exists,
    /// The token file could not be created new.
    File,
    /// The client list is unreadable or could not be written.
    Store,
    /// No randomness was available.
    Random,
}

/// The client name a presented token belongs to, if any. A missing or unreadable list matches nothing.
pub fn match_token(clients: &Path, presented: &str) -> Option<String> {
    let token = base64::decode(presented, TOKEN_BYTES)
        .ok()
        .filter(|t| t.len() == TOKEN_BYTES)?;
    let digest = hash::sha256(&token, TOKEN_BYTES).ok()?;
    let mut found = None;
    for (name, stored) in read(clients).ok()? {
        // Every entry is compared in full whatever matched before, so timing says nothing about which one did.
        if equal(&digest, &stored) {
            found = Some(name);
        }
    }
    found
}

/// Create client `name`: write a fresh token to the new owner-only file `token_file` and keep its hash in `clients`.
/// # Errors
/// `Name`, `Exists` for a known client, `File` when `token_file` exists or cannot be created, `Random` or `Store`.
pub fn create(clients: &Path, name: &str, token_file: &Path) -> Result<(), TokenError> {
    tracing::trace!("Creating a Node API client token");
    if !valid_name(name) {
        return Err(TokenError::Name);
    }
    let mut stored = read(clients)?;
    if stored.iter().any(|(known, _)| known == name) {
        return Err(TokenError::Exists);
    }
    let mut token = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut token).map_err(|_| TokenError::Random)?;
    let digest = hash::sha256(&token, TOKEN_BYTES).map_err(|_| TokenError::Random)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(token_file)
        .map_err(|_| TokenError::File)?;
    file.write_all(format!("{}\n", base64::encode(&token)).as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|_| TokenError::File)?;
    stored.push((name.to_string(), digest));
    write(clients, &stored)
}

/// Revoke client `name`; its token matches nothing afterwards.
/// # Errors
/// `Exists` when no such client exists, or `Store`.
pub fn revoke(clients: &Path, name: &str) -> Result<(), TokenError> {
    tracing::trace!("Revoking a Node API client token");
    let mut stored = read(clients)?;
    let before = stored.len();
    stored.retain(|(known, _)| known != name);
    if stored.len() == before {
        return Err(TokenError::Exists);
    }
    write(clients, &stored)
}

/// The names of every client.
/// # Errors
/// `Store` for an unreadable list.
pub fn names(clients: &Path) -> Result<Vec<String>, TokenError> {
    Ok(read(clients)?.into_iter().map(|(name, _)| name).collect())
}

/// Whether `name` is a valid client name: 1 to 32 lowercase letters, digits, `-` or `_`.
pub fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'))
}

/// Slows down repeated failed session openings on one listener: each failure doubles the wait before the next opening
/// is examined, up to five seconds, and a success resets it.
pub struct Attempts {
    failures: u32,
    next: Option<Instant>,
}

impl Default for Attempts {
    fn default() -> Self {
        Self::new()
    }
}

impl Attempts {
    /// No failures yet.
    pub fn new() -> Self {
        Self {
            failures: 0,
            next: None,
        }
    }

    /// How long the next opening must wait, from `now`.
    pub fn wait(&self, now: Instant) -> Duration {
        self.next
            .map_or(Duration::ZERO, |next| next.saturating_duration_since(now))
    }

    /// Record a failed opening at `now`.
    pub fn failed(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        let delay = Duration::from_millis(50u64.saturating_mul(1 << self.failures.min(7)))
            .min(Duration::from_secs(5));
        self.next = Some(now + delay);
    }

    /// Record a successful opening.
    pub fn succeeded(&mut self) {
        *self = Self::new();
    }
}

// Constant-time equality of two digests.
fn equal(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

// The stored clients; an absent file is an empty list.
fn read(clients: &Path) -> Result<Vec<(String, [u8; 32])>, TokenError> {
    let bytes = match std::fs::read(clients) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(TokenError::Store),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| TokenError::Store)?;
    if value["version"] != 1 {
        return Err(TokenError::Store);
    }
    let entries = value["clients"].as_object().ok_or(TokenError::Store)?;
    entries
        .iter()
        .map(|(name, digest)| {
            let digest = digest
                .as_str()
                .and_then(crate::modules::messaging::file_io::unhex::<32>)
                .filter(|_| valid_name(name))
                .ok_or(TokenError::Store)?;
            Ok((name.clone(), digest))
        })
        .collect()
}

// Write the client list atomically, owner-only.
fn write(clients: &Path, stored: &[(String, [u8; 32])]) -> Result<(), TokenError> {
    if let Some(parent) = clients.parent() {
        crate::modules::messaging::file_io::create_dir(parent).map_err(|_| TokenError::Store)?;
    }
    let entries: Map<String, Value> = stored
        .iter()
        .map(|(name, digest)| {
            (
                name.clone(),
                crate::modules::messaging::file_io::hex(digest).into(),
            )
        })
        .collect();
    let document = json!({"version": 1, "clients": entries});
    write_atomic(clients, document.to_string().as_bytes()).map_err(|_| TokenError::Store)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    // A fresh owner-only directory for one case.
    fn dir(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "talksphere-api-tokens-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    // A created token matches its client, its file is owner-only and the node keeps no token; a second client has its own;
    // revocation stops matching; existing files and names and bad names are refused.
    #[test]
    fn tokens_are_created_matched_and_revoked() {
        let d = dir("life");
        let clients = d.join("api").join("clients.json");
        create(&clients, "ui", &d.join("ui.token")).unwrap();
        create(&clients, "agent-1", &d.join("agent.token")).unwrap();
        let token = std::fs::read_to_string(d.join("ui.token")).unwrap();
        let token = token.trim_end();
        assert_eq!(token.len(), 44);
        assert_eq!(
            std::fs::metadata(d.join("ui.token"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert!(!std::fs::read_to_string(&clients).unwrap().contains(token));
        assert_eq!(match_token(&clients, token), Some("ui".into()));
        let agent = std::fs::read_to_string(d.join("agent.token")).unwrap();
        assert_eq!(
            match_token(&clients, agent.trim_end()),
            Some("agent-1".into())
        );
        assert_eq!(names(&clients).unwrap().len(), 2);
        assert_eq!(
            create(&clients, "ui", &d.join("other.token")),
            Err(TokenError::Exists)
        );
        assert_eq!(
            create(&clients, "new", &d.join("ui.token")),
            Err(TokenError::File)
        );
        assert_eq!(
            create(&clients, "Bad Name", &d.join("x.token")),
            Err(TokenError::Name)
        );
        for bad in ["", "AAAA", &format!("{token}A"), &"A".repeat(44)] {
            assert_eq!(match_token(&clients, bad), None, "{bad}");
        }
        revoke(&clients, "ui").unwrap();
        assert_eq!(match_token(&clients, token), None);
        assert_eq!(revoke(&clients, "ui"), Err(TokenError::Exists));
        std::fs::write(&clients, b"{\"version\":2}").unwrap();
        assert_eq!(match_token(&clients, agent.trim_end()), None);
        assert_eq!(names(&clients), Err(TokenError::Store));
        let _ = std::fs::remove_dir_all(&d);
    }

    // Failures double the wait up to five seconds; a success clears it.
    #[test]
    fn failed_openings_slow_down() {
        let now = Instant::now();
        let mut attempts = Attempts::new();
        assert_eq!(attempts.wait(now), Duration::ZERO);
        attempts.failed(now);
        assert_eq!(attempts.wait(now), Duration::from_millis(100));
        for _ in 0..20 {
            attempts.failed(now);
        }
        assert_eq!(attempts.wait(now), Duration::from_secs(5));
        attempts.succeeded();
        assert_eq!(attempts.wait(now), Duration::ZERO);
        assert!(valid_name("a_b-1") && !valid_name(&"a".repeat(33)));
    }
}
