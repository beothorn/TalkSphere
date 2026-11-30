//! Share manifests: canonical paths, piece layout, version 2 piece trees, the canonical codec with its share ID, and
//! building from local files.
//!
//! Callers: the host, the requester's checks and downloader, and node composition.
#[cfg(target_os = "linux")]
pub mod build;
pub mod codec;
pub mod path;
pub mod piece;
pub mod tree;

pub use codec::{FileRecord, Limits, Manifest};
pub use path::FilePath;
pub use piece::PieceSize;
