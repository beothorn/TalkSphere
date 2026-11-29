//! The requester side of Public File Sharing: the verified piece store, multi-host download and safe extraction.
//!
//! Callers: the requester contract (manifests), `node-ctl` and node composition.
pub mod extract;
pub mod fetch;
pub mod pieces;

pub use pieces::Pieces;
