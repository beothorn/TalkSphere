//! The client side of a node: the durable catalogs of what this identity bought, received and follows elsewhere.
//!
//! Callers: owner opening (the placement catalog is every family client's size port) and the message, page and feed
//! commands. Application conventions (chat history, subscriptions, a merged feed view) live here and never at a server.
pub mod computations;
pub mod discovery;
pub mod durable;
pub mod follows;
pub mod inbox;
pub mod placements;
