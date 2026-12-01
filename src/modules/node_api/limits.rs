//! The Node API's fixed wire limits and the node's configurable resource bounds.
//!
//! Callers: the session loop, the blob store and node configuration. The wire limits are fixed by CR2SE version 1; the
//! blob limit, quotas and concurrency bounds are local policy, validated here.

/// The only API version.
pub const VERSION: u64 = 1;
/// Largest message, in bytes, excluding its LF.
pub const MAXIMUM_MESSAGE_BYTES: usize = 1_048_576;
/// Deepest JSON nesting of a message.
pub const MAXIMUM_DEPTH: usize = 32;
/// Largest decoded chunk of one blob write or read.
pub const MAXIMUM_CHUNK_BYTES: usize = 65_536;
/// Longest request ID, in UTF-8 bytes.
pub const MAXIMUM_ID_BYTES: usize = 128;
/// The default largest blob.
pub const DEFAULT_MAXIMUM_BLOB_BYTES: u64 = 67_108_864;
/// The smallest blob limit a node may configure.
pub const MINIMUM_MAXIMUM_BLOB_BYTES: u64 = 65_536;

/// The node's resource bounds for API sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Largest single blob, reported to clients as `maximum_blob_bytes`.
    pub maximum_blob_bytes: u64,
    /// All blob bytes one session may hold at once: input, output and temporary.
    pub session_blob_bytes: u64,
    /// All blob bytes every session together may hold at once.
    pub node_blob_bytes: u64,
    /// Requests one session may have in flight.
    pub in_flight: usize,
    /// Blobs one session may hold.
    pub blobs: usize,
    /// Connections one session may hold open.
    pub connections: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            maximum_blob_bytes: DEFAULT_MAXIMUM_BLOB_BYTES,
            session_blob_bytes: 2 * DEFAULT_MAXIMUM_BLOB_BYTES,
            node_blob_bytes: 8 * DEFAULT_MAXIMUM_BLOB_BYTES,
            in_flight: 16,
            blobs: 64,
            connections: 16,
        }
    }
}

impl Limits {
    /// Whether the bounds are usable: the blob limit at least 65536, each quota able to hold one largest blob and every
    /// count positive.
    pub fn valid(&self) -> bool {
        self.maximum_blob_bytes >= MINIMUM_MAXIMUM_BLOB_BYTES
            && self.session_blob_bytes >= self.maximum_blob_bytes
            && self.node_blob_bytes >= self.session_blob_bytes
            && self.in_flight > 0
            && self.blobs > 0
            && self.connections > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The defaults are valid; a blob limit below 65536, a quota below one blob and a zero count are not.
    #[test]
    fn limits_are_validated() {
        assert!(Limits::default().valid());
        let low = Limits {
            maximum_blob_bytes: 65_535,
            ..Limits::default()
        };
        assert!(!low.valid());
        let small = Limits {
            session_blob_bytes: 1,
            ..Limits::default()
        };
        assert!(!small.valid());
        assert!(
            !Limits {
                in_flight: 0,
                ..Limits::default()
            }
            .valid()
        );
        assert!(
            Limits {
                maximum_blob_bytes: 65_536,
                ..Limits::default()
            }
            .valid()
        );
    }
}
