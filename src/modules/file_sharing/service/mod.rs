//! File Sharing bindings to Services: the requester client, the provider adapter, its participant and journal, and startup
//! recovery through the coordinator.
//!
//! Callers: node composition, which registers the adapter and client with the Services registry, and tests.
pub mod client;
pub mod journal;
pub mod participant;
pub mod provider;
pub mod recovery;

pub use client::{Client, Manifests};
pub use provider::ServiceProvider;

#[cfg(test)]
mod tests;
