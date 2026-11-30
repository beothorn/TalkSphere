//! The finite limits this node applies to Public File Sharing.
//!
//! Callers: offering validation, the node's `files` configuration, the host store and the downloader. File Sharing values
//! have their own budget, [`VALUE_BYTES`], so one download can return up to 4 MiB: 256 pieces of the specification's
//! smallest size in one paid invocation, or one piece of its largest. Every valid piece size is therefore downloadable. The
//! same bound applies to manifests, which allows version 1 shares of about 512 GiB with 4 MiB pieces. Offerings of other
//! hosts may advertise more; this node only requests what fits.

/// The value budget every File Sharing operation must fit, in bytes: a 4 MiB body plus 64 KiB for its other fields.
pub const VALUE_BYTES: usize = 4_194_304 + 65_536;
/// The piece size this node uses for the shares it builds: the specification's minimum, in bytes.
pub const PIECE_SIZE: u32 = 16_384;
/// Most piece data one download of this profile returns, in bytes: the specification's largest piece.
pub const MAXIMUM_DOWNLOAD_BYTES: u64 = 4_194_304;
/// Largest manifest this node serves or accepts, in bytes.
pub const MAXIMUM_MANIFEST_BYTES: u64 = 4_194_304;
/// Most files of one share: a version 2 record is about 100 bytes plus its path, so 16384 files fit the manifest bound.
pub const MAXIMUM_FILES: u32 = 16_384;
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
            assert!(MAXIMUM_DOWNLOAD_BYTES >= 4_194_304);
            assert!(PIECE_SIZE as u64 <= MAXIMUM_DOWNLOAD_BYTES);
            assert!(MAXIMUM_DOWNLOAD_BYTES + 512 < VALUE_BYTES as u64);
            assert!(MAXIMUM_MANIFEST_BYTES + 512 < VALUE_BYTES as u64);
            assert!((MAXIMUM_CATALOG_RESULTS as u64) * 256 < VALUE_BYTES as u64);
        }
    }
}
