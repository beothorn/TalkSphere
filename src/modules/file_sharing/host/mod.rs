//! The host side of Public File Sharing: the durable share store, retrieval operations and the signed catalog.
//!
//! Callers: the Services provider adapter and node composition.
pub mod store;

pub use store::Store;
