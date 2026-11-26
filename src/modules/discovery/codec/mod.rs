//! Canonical Discovery encodings: network endpoints and the three signed record kinds.
//!
//! Callers: the indexer, requester checks, node composition and Public File Sharing. These codecs need no running indexer, so
//! they can be used by any module that reads or writes Discovery records (DI-16).
pub mod endpoint;
pub mod record;

pub use endpoint::{Address, Endpoint};
pub use record::{Body, Claim, Kind, Record, RecordId, RecordKey, ShareId};
