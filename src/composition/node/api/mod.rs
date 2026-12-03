//! The Node API in a running node: its `node.json` section, the loopback listener and the real ports.
//!
//! Callers: `serve --node-root`, which starts it beside local control once the node is ready, and the `node-api-token`
//! command, which manages client tokens. Without a `nodeApi` section nothing is started. Its files live under `api/` in
//! the owner-only node root: `clients.json` (token hashes), `spent.json` (what each client spent) and `blobs/` (session
//! blobs, deleted when sessions end and at every start).
pub mod config;
pub mod expectations;
pub mod listener;
pub mod ports;

use super::{layout::Layout, runtime::Started};
use crate::modules::node_api::{budgets::Budgets, limits::Limits, session::Server};
use std::{path::PathBuf, sync::Arc, time::Duration};

/// The client list of a node root.
pub fn clients_path(root: &std::path::Path) -> PathBuf {
    root.join("api").join("clients.json")
}

/// Start the Node API when the node's configuration has a `nodeApi` section.
/// # Errors
/// A message when the spending record is unreadable, the blob or expectation directory cannot be prepared or the address cannot be
/// bound; the node then does not start.
pub fn start(layout: &Layout, started: &Started) -> Result<Option<listener::Listener>, String> {
    let Some(config) = &started.owners.config.node_api else {
        return Ok(None);
    };
    tracing::trace!("Starting the Node API");
    let api = layout.root().join("api");
    let blobs = api.join("blobs");
    // Blobs never outlive their session, so anything left by a crash is deleted before sessions start.
    if blobs.exists() {
        std::fs::remove_dir_all(&blobs)
            .map_err(|_| "old Node API blobs could not be deleted".to_string())?;
    }
    let budgets = Budgets::open(&api.join("spent.json"), config.clients.clone())
        .map_err(|_| "the Node API spending record is unreadable".to_string())?;
    let maximum = config.maximum_blob_bytes;
    let limits = Limits {
        maximum_blob_bytes: maximum,
        session_blob_bytes: maximum.saturating_mul(2),
        node_blob_bytes: maximum
            .saturating_mul(2)
            .saturating_mul(config.sessions as u64),
        ..Limits::default()
    };
    let expectations = expectations::Expectations::open(&api.join("expectations"))?;
    let ports = ports::NodePorts::new(
        started.owners.clone(),
        started.link.clone(),
        config.allow_private_addresses,
    )
    .with_expectations(expectations);
    let server = Arc::new(Server::new(
        Arc::new(ports),
        limits,
        clients_path(layout.root()),
        Arc::new(budgets),
        blobs,
        Duration::from_secs(started.owners.config.control.request_seconds),
    ));
    listener::Listener::start(config.listen, server, config.sessions).map(Some)
}
