//! Computation bindings to Services: the requester client, the provider adapter with its journal and admission, and
//! startup recovery through the coordinator.
//!
//! Callers: node composition, which registers the client (and, for a provider, the adapter) with the Services registry,
//! and tests.
pub mod client;
pub mod journal;
pub mod provider;
pub mod recovery;

pub use client::Client;
pub use provider::{Admission, ComputationProvider};

#[cfg(test)]
mod tests;
