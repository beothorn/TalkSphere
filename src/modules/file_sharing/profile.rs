//! The finite limits this node applies to Public File Sharing.
//!
//! Callers: offering validation, the node's `files` configuration, the host store and the downloader. The specification allows
//! pieces up to 4 MiB, but every Services value of a node is bounded by [`VALUE_BYTES`] (65536 bytes), which also bounds the
//! coordinator's retained results, so this profile uses the specification's smallest piece, one piece per download, and a
//! manifest bound that fits the same budget. Offerings of other hosts may advertise more; this node only requests what fits.
//! A piece cannot be split: a share whose pieces exceed [`MAXIMUM_DOWNLOAD_BYTES`] cannot be downloaded by this node.

/// The Services value budget every File Sharing operation must fit, in bytes.
pub const VALUE_BYTES: usize = 65_536;
/// The piece size this node uses for the shares it builds: the specification's minimum, in bytes.
pub const PIECE_SIZE: u32 = 16_384;
/// Most piece data one download of this profile returns, in bytes: exactly one profile piece.
pub const MAXIMUM_DOWNLOAD_BYTES: u64 = 16_384;
/// Largest manifest this node serves or accepts, in bytes. It bounds a share to roughly 1000 pieces (about 16 MiB).
pub const MAXIMUM_MANIFEST_BYTES: u64 = 32_768;
/// Most files of one share.
pub const MAXIMUM_FILES: u32 = 256;
/// Most share records of one catalog page; each record is about 220 bytes.
pub const MAXIMUM_CATALOG_RESULTS: u32 = 64;

#[cfg(test)]
mod tests {
    use super::*;

    // The profile stays inside the value budget and within the specification's piece and offering ranges; each bound is a
    // constant, so a bad value fails to compile.
    #[test]
    fn the_profile_fits_the_value_budget() {
        const {
            assert!(
                PIECE_SIZE.is_power_of_two() && PIECE_SIZE >= 16_384 && PIECE_SIZE <= 4_194_304
            );
            assert!(MAXIMUM_DOWNLOAD_BYTES >= 16_384);
            assert!(PIECE_SIZE as u64 <= MAXIMUM_DOWNLOAD_BYTES);
            assert!(MAXIMUM_DOWNLOAD_BYTES + 512 < VALUE_BYTES as u64);
            assert!(MAXIMUM_MANIFEST_BYTES + 512 < VALUE_BYTES as u64);
            assert!((MAXIMUM_CATALOG_RESULTS as u64) * 256 < VALUE_BYTES as u64);
        }
    }
}
