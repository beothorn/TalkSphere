//! Piece layout arithmetic (CR2SE Public File Sharing section 4).
//!
//! Callers: manifest validation and building, range validation, the host reading pieces and the downloader. A piece size is a
//! power of two from 16384 to 4194304 bytes; a non-empty file is cut from offset zero into consecutive pieces of that size,
//! only the last possibly shorter, and an empty file has none. All arithmetic is checked.
use crate::modules::file_sharing::error::Error;

/// Smallest piece size in bytes.
pub const MINIMUM_PIECE_SIZE: u32 = 16_384;
/// Largest piece size in bytes.
pub const MAXIMUM_PIECE_SIZE: u32 = 4_194_304;

/// A validated piece size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PieceSize(u32);

impl PieceSize {
    /// Validate a piece size.
    /// # Errors
    /// `Invalid` unless it is a power of two in range.
    pub fn new(bytes: u32) -> Result<Self, Error> {
        if !bytes.is_power_of_two() || !(MINIMUM_PIECE_SIZE..=MAXIMUM_PIECE_SIZE).contains(&bytes) {
            return Err(Error::Invalid);
        }
        Ok(Self(bytes))
    }

    /// The size in bytes.
    pub fn bytes(self) -> u32 {
        self.0
    }

    /// The number of pieces of a file of `size` bytes: zero when empty, otherwise `1 + (size - 1) div P`.
    /// # Errors
    /// `Invalid` when the count exceeds `2^32 - 1`.
    pub fn count(self, size: u64) -> Result<u32, Error> {
        if size == 0 {
            return Ok(0);
        }
        u32::try_from(1 + (size - 1) / u64::from(self.0)).map_err(|_| Error::Invalid)
    }

    /// The offset and length of piece `index` of a file of `size` bytes.
    /// # Errors
    /// `Invalid` when the index is not below the piece count.
    pub fn bounds(self, size: u64, index: u32) -> Result<(u64, u64), Error> {
        if index >= self.count(size)? {
            return Err(Error::Invalid);
        }
        let offset = u64::from(index)
            .checked_mul(u64::from(self.0))
            .ok_or(Error::Invalid)?;
        let remaining = size.checked_sub(offset).ok_or(Error::Invalid)?;
        Ok((offset, remaining.min(u64::from(self.0))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // FS-02's accepted and refused piece sizes.
    #[test]
    fn piece_sizes_are_powers_of_two_in_range() {
        for ok in [16_384, 32_768, 4_194_304] {
            assert_eq!(PieceSize::new(ok).map(PieceSize::bytes), Ok(ok));
        }
        for bad in [0, 16_383, 16_385, 8192, 4_194_305, 8_388_608] {
            assert_eq!(PieceSize::new(bad), Err(Error::Invalid), "{bad}");
        }
    }

    // Section 17's 40000-byte example, the 16385-byte fixture file, empty files and the count limit.
    #[test]
    fn layouts_are_exact() {
        let p = PieceSize::new(16_384).unwrap();
        assert_eq!(p.count(40_000), Ok(3));
        assert_eq!(p.bounds(40_000, 0), Ok((0, 16_384)));
        assert_eq!(p.bounds(40_000, 2), Ok((32_768, 7232)));
        assert_eq!(p.bounds(40_000, 3), Err(Error::Invalid));
        assert_eq!(
            (p.count(16_385), p.bounds(16_385, 1)),
            (Ok(2), Ok((16_384, 1)))
        );
        assert_eq!(p.count(16_384), Ok(1));
        assert_eq!(p.count(0), Ok(0));
        assert_eq!(p.bounds(0, 0), Err(Error::Invalid));
        let most = u64::from(u32::MAX) * 16_384;
        assert_eq!(p.count(most), Ok(u32::MAX));
        assert_eq!(p.count(most + 1), Err(Error::Invalid));
        assert_eq!(p.count(u64::MAX), Err(Error::Invalid));
    }
}
