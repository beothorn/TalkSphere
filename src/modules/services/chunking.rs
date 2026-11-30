//! Content-defined chunking of durable images, so an image rewrite stores only the parts that changed.
//!
//! Callers: the Linux Services store. A boundary is placed where a rolling "gear" hash of the preceding bytes has its low
//! 16 bits clear, at least [`MINIMUM_BYTES`] after the previous boundary and at most [`MAXIMUM_BYTES`] after it, so chunks
//! average about 64 KiB. Because boundaries depend only on nearby content, changing a few fields of an image moves only the
//! chunks around them: a coordinator image holding a 4 MiB result keeps every chunk of that result when its phase changes.
//! The split is deterministic, and chunks concatenate back to exactly the input.

/// Smallest chunk except the last, in bytes.
pub(crate) const MINIMUM_BYTES: usize = 16_384;
/// Largest chunk, in bytes.
pub(crate) const MAXIMUM_BYTES: usize = 262_144;
/// Boundary condition: low bits of the rolling hash that must be zero (an average of 64 KiB past the minimum).
const MASK: u64 = (1 << 16) - 1;

/// Split `bytes` into consecutive chunk lengths that sum to `bytes.len()`; empty input has no chunks.
pub(crate) fn split(bytes: &[u8]) -> Vec<usize> {
    let table = gear();
    let mut lengths = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let rest = &bytes[start..];
        let mut length = rest.len().min(MAXIMUM_BYTES);
        let mut hash = 0u64;
        for (i, byte) in rest.iter().take(MAXIMUM_BYTES).enumerate() {
            hash = (hash << 1).wrapping_add(table[usize::from(*byte)]);
            if i + 1 >= MINIMUM_BYTES && hash & MASK == 0 {
                length = i + 1;
                break;
            }
        }
        lengths.push(length);
        start += length;
    }
    lengths
}

// The fixed table of 256 pseudo-random 64-bit values the rolling hash adds per byte, from a constant seed (SplitMix64), so
// every process and version splits identically.
fn gear() -> [u64; 256] {
    let mut table = [0u64; 256];
    let mut state = 0x5441_4c4b_5350_4845u64;
    for entry in &mut table {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        *entry = z ^ (z >> 31);
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    // Pseudo-random bytes from a seed, for content that has natural boundaries.
    fn noise(seed: u64, length: usize) -> Vec<u8> {
        let mut state = seed;
        (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect()
    }

    // Chunks cover the input exactly, respect the bounds and are deterministic; empty input has none, and input without
    // natural boundaries is cut at the maximum.
    #[test]
    fn chunks_cover_the_input_within_bounds() {
        assert!(split(&[]).is_empty());
        let bytes = noise(1, 3_000_000);
        let lengths = split(&bytes);
        assert_eq!(lengths.iter().sum::<usize>(), bytes.len());
        assert!(
            lengths[..lengths.len() - 1]
                .iter()
                .all(|l| (MINIMUM_BYTES..=MAXIMUM_BYTES).contains(l))
        );
        assert_eq!(split(&bytes), lengths);
        let average = bytes.len() / lengths.len();
        assert!((32_768..=160_000).contains(&average), "average {average}");
        let flat = vec![0u8; 600_000];
        assert_eq!(
            split(&flat),
            vec![MAXIMUM_BYTES, MAXIMUM_BYTES, 600_000 - 2 * MAXIMUM_BYTES]
        );
        assert_eq!(split(&[1, 2, 3]), vec![3]);
    }

    // A realistic image change: a few bytes before and after a large unchanged body. Only the chunks next to the changes
    // differ; every chunk inside the body is shared.
    #[test]
    fn small_changes_keep_most_chunks() {
        let body = noise(2, 4_194_304);
        let image = |phase: u8| [&[phase; 40][..], &body, &[phase; 40]].concat();
        let pieces = |bytes: &[u8]| {
            let mut start = 0;
            split(bytes)
                .into_iter()
                .map(|l| {
                    let chunk = bytes[start..start + l].to_vec();
                    start += l;
                    chunk
                })
                .collect::<Vec<_>>()
        };
        let before = pieces(&image(1));
        let after = pieces(&image(2));
        let changed = after.iter().filter(|c| !before.contains(c)).count();
        assert!(changed <= 3, "{changed} of {} chunks changed", after.len());
        assert!(after.len() > 20);
    }
}
