//! The publisher-served feed service `cr2se.open-social-messaging` version 1: the offering terms, the typed `read`, the local check and the Services bindings.
//!
//! Callers: node composition, which registers the client (and, for a publisher, the provider) with the Services registry, and the reader. The publisher's own
//! identity is the provider; a reader retrieves one bounded page per paid `read` at a fixed price, and the check is local and included. See [the guide](mod.md).
pub mod check;
pub mod client;
pub mod codec;
pub mod provider;
pub mod recovery;
pub mod standard;
pub mod wire;

#[cfg(test)]
mod coordinator_tests;
#[cfg(test)]
mod crash_tests;
#[cfg(test)]
mod tests;
