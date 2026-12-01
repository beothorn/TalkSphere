//! The optional `nodeApi` section of `node.json`: where the Node API listens and what each client may spend.
//!
//! Callers: node configuration parsing, `node-show` and the listener. Without the section the node opens no Node API
//! listener at all. The listen address must be a loopback address (`127.0.0.1` or `::1`) with an explicit port: CR2SE
//! forbids enabling a non-loopback administrative endpoint by default, and this node never enables one. Clients are named
//! here with their spending allowances; their tokens are created separately with `talksphere node-api-token`.
use crate::modules::node_api::{
    budgets::Allowance,
    limits::{DEFAULT_MAXIMUM_BLOB_BYTES, MINIMUM_MAXIMUM_BLOB_BYTES},
    tokens,
};
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, net::SocketAddr};

/// Default number of sessions served at once.
pub const DEFAULT_SESSIONS: usize = 8;

/// The validated `nodeApi` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiConfig {
    /// The loopback address and port to listen on.
    pub listen: SocketAddr,
    /// Largest blob, reported to clients.
    pub maximum_blob_bytes: u64,
    /// Sessions served at once.
    pub sessions: usize,
    /// Whether clients may connect to private network addresses (10/8, 172.16/12, 192.168/16, fc00::/7 and link-local).
    pub allow_private_addresses: bool,
    /// Each client's spending allowance, by name.
    pub clients: BTreeMap<String, Allowance>,
}

/// Parse the section, naming the offending member on failure.
/// # Errors
/// The member name, for an unknown member, a non-loopback or portless address, a blob limit below 65536, a zero session
/// count, an invalid client name or an allowance that is not two unsigned integers.
pub fn parse(value: &Value) -> Result<ApiConfig, String> {
    tracing::trace!("Parsing the nodeApi section");
    let members = value.as_object().ok_or("nodeApi")?;
    for name in members.keys() {
        if ![
            "listen",
            "maximumBlobBytes",
            "sessions",
            "allowPrivateAddresses",
            "clients",
        ]
        .contains(&name.as_str())
        {
            return Err(format!("nodeApi.{name}"));
        }
    }
    let listen: SocketAddr = members
        .get("listen")
        .and_then(Value::as_str)
        .and_then(|text| text.parse().ok())
        .filter(|address: &SocketAddr| address.ip().is_loopback() && address.port() != 0)
        .ok_or("nodeApi.listen")?;
    let maximum_blob_bytes = match members.get("maximumBlobBytes") {
        None => DEFAULT_MAXIMUM_BLOB_BYTES,
        Some(v) => v
            .as_u64()
            .filter(|n| *n >= MINIMUM_MAXIMUM_BLOB_BYTES)
            .ok_or("nodeApi.maximumBlobBytes")?,
    };
    let sessions = match members.get("sessions") {
        None => DEFAULT_SESSIONS,
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=64).contains(n))
            .ok_or("nodeApi.sessions")? as usize,
    };
    let allow_private_addresses = match members.get("allowPrivateAddresses") {
        None => false,
        Some(v) => v.as_bool().ok_or("nodeApi.allowPrivateAddresses")?,
    };
    let mut clients = BTreeMap::new();
    if let Some(given) = members.get("clients") {
        for (name, allowance) in given.as_object().ok_or("nodeApi.clients")? {
            let refused = || format!("nodeApi.clients.{name}");
            if !tokens::valid_name(name) {
                return Err(refused());
            }
            let fields = allowance.as_object().ok_or_else(refused)?;
            if fields.keys().any(|k| k != "spending" && k != "perRequest") {
                return Err(refused());
            }
            let number = |key: &str| fields.get(key).and_then(Value::as_u64).ok_or_else(refused);
            clients.insert(
                name.clone(),
                Allowance {
                    spending: number("spending")?,
                    per_request: number("perRequest")?,
                },
            );
        }
    }
    Ok(ApiConfig {
        listen,
        maximum_blob_bytes,
        sessions,
        allow_private_addresses,
        clients,
    })
}

impl ApiConfig {
    /// The section as an operator document that parses back to the same configuration.
    pub fn to_json(&self) -> Value {
        let clients: Map<String, Value> = self
            .clients
            .iter()
            .map(|(name, a)| {
                (
                    name.clone(),
                    json!({"spending": a.spending, "perRequest": a.per_request}),
                )
            })
            .collect();
        json!({
            "listen": self.listen.to_string(), "maximumBlobBytes": self.maximum_blob_bytes, "sessions": self.sessions,
            "allowPrivateAddresses": self.allow_private_addresses, "clients": clients,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A minimal section takes the defaults and round-trips; a full one keeps every value; non-loopback or portless
    // addresses, small blob limits, bad session counts, unknown members, bad client names and malformed allowances fail
    // naming their member.
    #[test]
    fn sections_are_validated() {
        let minimal = parse(&json!({"listen": "127.0.0.1:7400"})).unwrap();
        assert_eq!(
            (
                minimal.maximum_blob_bytes,
                minimal.sessions,
                minimal.allow_private_addresses
            ),
            (67_108_864, 8, false)
        );
        assert!(minimal.clients.is_empty());
        let full = parse(
            &json!({"listen": "[::1]:7400", "maximumBlobBytes": 65536, "sessions": 2,
            "allowPrivateAddresses": true, "clients": {"ui": {"spending": 100, "perRequest": 10}}}),
        )
        .unwrap();
        assert_eq!(
            full.clients["ui"],
            Allowance {
                spending: 100,
                per_request: 10
            }
        );
        assert_eq!(parse(&full.to_json()), Ok(full));
        for (bad, member) in [
            (json!({"listen": "0.0.0.0:7400"}), "nodeApi.listen"),
            (json!({"listen": "192.168.1.2:7400"}), "nodeApi.listen"),
            (json!({"listen": "127.0.0.1:0"}), "nodeApi.listen"),
            (json!({"listen": "localhost:7400"}), "nodeApi.listen"),
            (
                json!({"listen": "127.0.0.1:7400", "maximumBlobBytes": 65535}),
                "nodeApi.maximumBlobBytes",
            ),
            (
                json!({"listen": "127.0.0.1:7400", "sessions": 0}),
                "nodeApi.sessions",
            ),
            (
                json!({"listen": "127.0.0.1:7400", "port": 1}),
                "nodeApi.port",
            ),
            (
                json!({"listen": "127.0.0.1:7400", "clients": {"Bad": {"spending": 1, "perRequest": 1}}}),
                "nodeApi.clients.Bad",
            ),
            (
                json!({"listen": "127.0.0.1:7400", "clients": {"ui": {"spending": -1, "perRequest": 1}}}),
                "nodeApi.clients.ui",
            ),
            (
                json!({"listen": "127.0.0.1:7400", "clients": {"ui": {"spending": 1}}}),
                "nodeApi.clients.ui",
            ),
            (json!([]), "nodeApi"),
        ] {
            assert_eq!(parse(&bad), Err(member.to_string()), "{bad}");
        }
    }
}
