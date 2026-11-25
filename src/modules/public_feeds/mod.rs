//! Public Feeds: signed public messages with attachments, paid bounded reads and local merging (CR2SE `cr2se.open-social-messaging` version 1).
//!
//! Callers: node composition, the publisher's local administration and the reader application. Dependencies: Services, Identity and Cryptography
//! through the shared ports, and Hosted Publications for hosted feed posts. Messaging, Discovery, File Sharing and paid Storage are never required.
//! See [the module guide](mod.md).
pub mod error;
pub mod hosted;
pub mod hosted_reader;
pub mod merge;
pub mod message;
pub mod page;
pub mod publisher;
pub mod selector;
pub mod service;
pub mod signing;
pub mod store;
pub mod terms;

pub use error::Error;

#[cfg(test)]
pub(crate) mod vectors;
