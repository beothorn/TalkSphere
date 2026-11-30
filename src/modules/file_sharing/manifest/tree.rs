//! Piece trees and range proofs of File Sharing version 2 (CR2SE Public File Sharing section 23).
//!
//! Callers: the version 2 manifest codec and builder, the host (which serves proofs) and the requester (which checks them).
//! A file's piece tree is the RFC 9162 Merkle tree over its piece hashes: a leaf is `SHA-256(0x00 || pieceHash)` and a node
//! `SHA-256(0x01 || left || right)`, splitting a range at the largest power of two below its length. Its root, the *piece
//! root*, is what a version 2 manifest records instead of the piece hashes. A [`Tree`] keeps every level of aligned,
//! perfectly balanced subtrees, about two hashes per piece, so any subtree hash and therefore any range proof needs at most
//! 64 lookups. A range proof for pieces `[first, first + count)` lists, left to right, the hashes of the largest subtrees
//! that hold none of those pieces; [`verify`] rebuilds the root from the returned pieces' hashes and that proof.
use crate::modules::{cryptography::primitives::hash, file_sharing::error::Error};

/// The prefix of a leaf hash input.
const LEAF: u8 = 0;
/// The prefix of an interior node hash input.
const NODE: u8 = 1;
/// Bytes of one hash.
pub const HASH_BYTES: usize = 32;

/// The piece root of a file without pieces: SHA-256 of the empty string.
pub fn empty_root() -> [u8; 32] {
    sha256(&[])
}

/// The leaf hash of one piece hash.
pub fn leaf(piece_hash: &[u8; 32]) -> [u8; 32] {
    let mut input = [0u8; 33];
    input[0] = LEAF;
    input[1..].copy_from_slice(piece_hash);
    sha256(&input)
}

/// The hash of an interior node over two subtree hashes.
pub fn node(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut input = [0u8; 65];
    input[0] = NODE;
    input[1..33].copy_from_slice(left);
    input[33..].copy_from_slice(right);
    sha256(&input)
}

/// Stored hashes of a piece tree: level `j` holds the hashes of the aligned perfect subtrees of `2^j` pieces, so level 0
/// holds the leaves. A [`Tree`] keeps them in memory; a host reads them from a file.
pub trait Levels {
    /// How many pieces the tree covers.
    fn pieces(&self) -> u64;
    /// The hash at `index` of `level`.
    /// # Errors
    /// `Invalid` outside the tree; `Storage` when stored hashes cannot be read.
    fn hash(&self, level: usize, index: usize) -> Result<[u8; 32], Error>;
}

/// The piece root of stored levels.
/// # Errors
/// As [`Levels::hash`].
pub fn root_of(levels: &impl Levels) -> Result<[u8; 32], Error> {
    subtree(
        levels,
        0,
        usize::try_from(levels.pieces()).map_err(|_| Error::Invalid)?,
    )
}

/// The range proof of pieces `[first, first + count)` from stored levels.
/// # Errors
/// `Invalid` for an empty range or one past the last piece; as [`Levels::hash`].
pub fn proof_of(levels: &impl Levels, first: u32, count: u32) -> Result<Vec<[u8; 32]>, Error> {
    tracing::trace!("Building a File Sharing range proof");
    let pieces = levels.pieces();
    let (a, b) = (u64::from(first), u64::from(first) + u64::from(count));
    if count == 0 || b > pieces {
        return Err(Error::Invalid);
    }
    let mut out = Vec::new();
    collect(levels, 0, pieces as usize, a as usize, b as usize, &mut out)?;
    Ok(out)
}

/// The byte offset of each level in a tree's durable form, and its total length, for a file of `pieces` pieces.
pub fn layout(pieces: u64) -> (Vec<(u64, usize)>, u64) {
    let mut levels = Vec::new();
    let (mut size, mut offset) = (pieces, 0u64);
    loop {
        levels.push((offset, size as usize));
        offset += size * HASH_BYTES as u64;
        if size <= 1 {
            break;
        }
        size /= 2;
    }
    (levels, offset)
}

// RFC 9162 MTH over pieces [lo, hi): a stored perfect aligned subtree, or the split at the largest power of two below.
fn subtree(levels: &impl Levels, lo: usize, hi: usize) -> Result<[u8; 32], Error> {
    let n = hi - lo;
    if n == 0 {
        return Ok(empty_root());
    }
    if n.is_power_of_two() && lo.is_multiple_of(n) {
        return levels.hash(n.trailing_zeros() as usize, lo / n);
    }
    let k = largest_power_below(n);
    Ok(node(
        &subtree(levels, lo, lo + k)?,
        &subtree(levels, lo + k, hi)?,
    ))
}

// Append the proof hashes of [lo, hi) for the returned range [a, b), left to right.
fn collect(
    levels: &impl Levels,
    lo: usize,
    hi: usize,
    a: usize,
    b: usize,
    out: &mut Vec<[u8; 32]>,
) -> Result<(), Error> {
    if b <= lo || hi <= a {
        out.push(subtree(levels, lo, hi)?);
        return Ok(());
    }
    if a <= lo && hi <= b {
        return Ok(());
    }
    let k = largest_power_below(hi - lo);
    collect(levels, lo, lo + k, a, b, out)?;
    collect(levels, lo + k, hi, a, b, out)
}

/// Every level of a file's piece tree, in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    levels: Vec<Vec<[u8; 32]>>,
}

impl Levels for Tree {
    fn pieces(&self) -> u64 {
        self.levels.first().map_or(0, |l| l.len() as u64)
    }
    fn hash(&self, level: usize, index: usize) -> Result<[u8; 32], Error> {
        self.levels
            .get(level)
            .and_then(|l| l.get(index))
            .copied()
            .ok_or(Error::Invalid)
    }
}

impl Tree {
    /// The tree over a file's piece hashes, in piece order.
    pub fn build(piece_hashes: &[[u8; 32]]) -> Self {
        tracing::trace!("Building a File Sharing piece tree");
        let mut levels = vec![piece_hashes.iter().map(leaf).collect::<Vec<_>>()];
        while levels.last().is_some_and(|l| l.len() > 1) {
            let below = levels.last().map_or(&[][..], Vec::as_slice);
            let above = below
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[l, r]| node(l, r))
                .collect();
            levels.push(above);
        }
        Self { levels }
    }

    /// The piece root.
    pub fn root(&self) -> [u8; 32] {
        root_of(self).unwrap_or_else(|_| empty_root())
    }

    /// The range proof of pieces `[first, first + count)`.
    /// # Errors
    /// `Invalid` for an empty range or one past the last piece.
    pub fn proof(&self, first: u32, count: u32) -> Result<Vec<[u8; 32]>, Error> {
        proof_of(self, first, count)
    }

    /// The hash of the leaf at `index`, the input a requester rebuilds from piece bytes.
    pub fn leaf_at(&self, index: usize) -> Option<[u8; 32]> {
        self.levels.first().and_then(|l| l.get(index)).copied()
    }

    /// Every level concatenated from the leaves up, the durable form of the tree.
    pub fn encode(&self) -> Vec<u8> {
        self.levels
            .iter()
            .flatten()
            .flat_map(|h| h.iter().copied())
            .collect()
    }

    /// The tree a durable form describes for a file of `pieces` pieces.
    /// # Errors
    /// `Invalid` when the length is not exactly that of such a tree.
    pub fn decode(bytes: &[u8], pieces: u64) -> Result<Self, Error> {
        let (sizes, total) = layout(pieces);
        if bytes.len() as u64 != total {
            return Err(Error::Invalid);
        }
        let hashes = bytes.as_chunks::<32>().0;
        let mut levels = Vec::with_capacity(sizes.len());
        let mut start = 0;
        for (_, size) in sizes {
            levels.push(hashes[start..start + size].to_vec());
            start += size;
        }
        Ok(Self { levels })
    }
}

/// The piece root of piece hashes given one at a time, keeping one pending subtree per level.
#[derive(Debug, Default)]
pub struct Root {
    // Perfect subtrees (size, hash) from the left, sizes strictly decreasing.
    stack: Vec<(u64, [u8; 32])>,
}

impl Root {
    /// Add the next piece hash.
    pub fn push(&mut self, piece_hash: &[u8; 32]) {
        let mut current = (1u64, leaf(piece_hash));
        while let Some(&(size, hash)) = self.stack.last() {
            if size != current.0 {
                break;
            }
            self.stack.pop();
            current = (size * 2, node(&hash, &current.1));
        }
        self.stack.push(current);
    }

    /// The root of every hash pushed; the empty root when none was.
    pub fn finish(self) -> [u8; 32] {
        let mut stack = self.stack;
        let Some((_, mut accumulated)) = stack.pop() else {
            return empty_root();
        };
        while let Some((_, left)) = stack.pop() {
            accumulated = node(&left, &accumulated);
        }
        accumulated
    }
}

/// Whether `proof` (concatenated hashes) proves the pieces whose hashes are `piece_hashes`, starting at `first`, against
/// `root` for a file of `pieces` pieces. The proof must be consumed exactly.
pub fn verify(
    root: &[u8; 32],
    pieces: u32,
    first: u32,
    piece_hashes: &[[u8; 32]],
    proof: &[u8],
) -> bool {
    tracing::trace!("Verifying a File Sharing range proof");
    let (a, b) = (first as usize, first as usize + piece_hashes.len());
    if piece_hashes.is_empty() || b > pieces as usize || !proof.len().is_multiple_of(HASH_BYTES) {
        return false;
    }
    let leaves: Vec<[u8; 32]> = piece_hashes.iter().map(leaf).collect();
    let mut hashes = proof.as_chunks::<32>().0.iter();
    let computed = rebuild(0, pieces as usize, a, b, &leaves, &mut hashes);
    computed.is_some_and(|c| c == *root) && hashes.next().is_none()
}

// The root of [lo, hi) from the returned leaves for [a, b) and the proof hashes, in proof order.
fn rebuild<'a>(
    lo: usize,
    hi: usize,
    a: usize,
    b: usize,
    leaves: &[[u8; 32]],
    proof: &mut impl Iterator<Item = &'a [u8; 32]>,
) -> Option<[u8; 32]> {
    if b <= lo || hi <= a {
        return proof.next().copied();
    }
    if a <= lo && hi <= b {
        return Some(local_root(&leaves[lo - a..hi - a]));
    }
    let k = largest_power_below(hi - lo);
    let left = rebuild(lo, lo + k, a, b, leaves, proof)?;
    let right = rebuild(lo + k, hi, a, b, leaves, proof)?;
    Some(node(&left, &right))
}

// MTH over leaf hashes already computed.
fn local_root(leaves: &[[u8; 32]]) -> [u8; 32] {
    match leaves.len() {
        0 => empty_root(),
        1 => leaves[0],
        n => {
            let k = largest_power_below(n);
            node(&local_root(&leaves[..k]), &local_root(&leaves[k..]))
        }
    }
}

// The largest power of two strictly below `n` (n >= 2).
fn largest_power_below(n: usize) -> usize {
    let mut k = 1;
    while k * 2 < n {
        k *= 2;
    }
    k
}

// SHA-256 of a short input.
fn sha256(bytes: &[u8]) -> [u8; 32] {
    hash::sha256(bytes, bytes.len()).unwrap_or([0; 32])
}

#[cfg(test)]
#[path = "tree_tests.rs"]
pub(crate) mod tests;
