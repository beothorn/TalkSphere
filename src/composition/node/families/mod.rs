//! Optional service families of a node: their configuration and, once composed, their providers and requester clients.
//!
//! Callers: node configuration and owner opening. Each family keeps its protocol behavior in its own module under
//! `src/modules/`; this folder only chooses, validates and wires them for one node.
pub mod computation;
pub mod config;
pub mod direct;
pub mod discovery;
pub mod files;
pub mod hosted;
pub mod messaging;
pub mod standards;
