//! The CR2SE Node API: the standard local interface through which an application drives its own node.
//!
//! Callers: node composition, which runs the loopback listener and supplies the real [`ports::Ports`]. The module owns
//! sessions, framing, request correlation, blob handles, value translation and spending checks; it reaches Transport,
//! Peer Protocol, Services and the Ledger only through `Ports`. See [the module guide](mod.md).
pub mod blobs;
pub mod budgets;
pub mod envelope;
pub mod error;
pub mod framing;
pub mod limits;
pub mod operations;
pub mod ports;
pub mod session;
#[cfg(test)]
pub(crate) mod test_support;
pub mod tokens;
pub mod values;

pub use error::{ApiError, Code};
