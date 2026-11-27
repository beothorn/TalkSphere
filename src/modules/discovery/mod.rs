//! Discovery: signed, expiring address, share and trust records, paid index placements, exact lookups, listings and bounded
//! iterative lookup (CR2SE Discovery service version 1).
//!
//! Callers: node composition, Services registration, the requester's `node-ctl` commands and, later, Public File Sharing,
//! which reuses the record codecs. See [the module guide](mod.md).
pub mod error;

pub use error::Error;

pub mod terms;

pub mod standard;

pub mod codec;

pub mod currency;

pub mod keys;

mod fields;

pub mod request;

pub mod response;

pub mod check;
pub mod index;

pub mod service;

pub mod wire;

pub mod lookup;
