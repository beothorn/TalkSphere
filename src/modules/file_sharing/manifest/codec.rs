//! The canonical version 1 and version 2 manifests and their share ID (CR2SE Public File Sharing sections 6, 7 and 23).
//!
//! Callers: the host import and operations, the requester's checks and downloader, and the manifest builder. The encoding is
//! `"CR2SEPFS" || u8(version) || u32be(pieceSize) || u32be(fileCount) || records`. A version 1 record is
//! `u32be(componentCount) || text(component)... || u64be(fileSize) || u32be(pieceCount) || pieceHash... || fileHash`; a
//! version 2 record carries one piece root (see [`super::tree`]) in place of the piece hashes, so its size does not depend
//! on the file's size. There is no padding, optional field or trailing byte. A [`Manifest`] exists only after every rule holds and its canonical bytes are
//! reproduced; its share ID (the Discovery share-record type) is SHA-256 of exactly those bytes. Decoding checks every declared count against the bytes
//! present before allocating, under the caller's byte and file limits.
use super::{path, path::FilePath, piece::PieceSize};
use crate::modules::{
    cryptography::primitives::hash, discovery::codec::ShareId, file_sharing::error::Error,
};
use std::sync::Arc;

/// The magic bytes that start every manifest.
pub const MAGIC: &[u8; 8] = b"CR2SEPFS";
/// The version 1 manifest format, which lists every piece hash.
pub const FORMAT_VERSION: u8 = 1;
/// The version 2 manifest format, which records one piece root per file.
pub const TREE_VERSION: u8 = 2;

/// One file of a share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    /// Path from the share root.
    pub path: FilePath,
    /// File length in bytes.
    pub size: u64,
    /// SHA-256 of each piece, in piece order, for a version 1 manifest; empty for an empty file and for version 2.
    pub pieces: Vec<[u8; 32]>,
    /// The piece root of a version 2 manifest; `None` in version 1.
    pub root: Option<[u8; 32]>,
    /// SHA-256 of the complete file.
    pub hash: [u8; 32],
}

impl FileRecord {
    /// How many pieces the file has with piece size `piece`.
    /// # Errors
    /// `Invalid` when the count does not fit the format.
    pub fn piece_count(&self, piece: PieceSize) -> Result<u32, Error> {
        piece.count(self.size)
    }
}

/// Limits a decoder applies before parsing nested records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Largest manifest accepted, in bytes.
    pub bytes: u64,
    /// Most files accepted.
    pub files: u32,
}

/// A validated manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    version: u8,
    piece: PieceSize,
    files: Vec<FileRecord>,
    encoded: Arc<[u8]>,
    id: ShareId,
}

impl Manifest {
    /// Build a manifest from records already in canonical order, encoding it.
    /// # Errors
    /// `Invalid` for no files, an order or prefix violation, a piece count that does not match a file's size, or more files
    /// than `uint32` counts.
    pub fn new(piece: PieceSize, files: Vec<FileRecord>) -> Result<Self, Error> {
        Self::with_version(FORMAT_VERSION, piece, files)
    }

    /// Build a version 2 manifest from records in canonical order, each carrying its piece root and no piece hashes.
    /// # Errors
    /// As for [`Manifest::new`], and `Invalid` for a missing root, listed piece hashes, or an empty file whose root is not
    /// the empty root.
    pub fn new_v2(piece: PieceSize, files: Vec<FileRecord>) -> Result<Self, Error> {
        Self::with_version(TREE_VERSION, piece, files)
    }

    // Validate records for one format version and encode them.
    fn with_version(version: u8, piece: PieceSize, files: Vec<FileRecord>) -> Result<Self, Error> {
        tracing::trace!("Building a canonical manifest");
        if files.is_empty() || u32::try_from(files.len()).is_err() {
            return Err(Error::Invalid);
        }
        path::check_order(files.iter().map(|f| &f.path))?;
        for file in &files {
            let count = piece.count(file.size)?;
            let valid = match (version, file.root) {
                (FORMAT_VERSION, None) => usize::try_from(count).ok() == Some(file.pieces.len()),
                (TREE_VERSION, Some(root)) => {
                    file.pieces.is_empty() && (count > 0 || root == super::tree::empty_root())
                }
                _ => false,
            };
            if !valid {
                return Err(Error::Invalid);
            }
        }
        let encoded = encode(version, piece, &files)?;
        let id = ShareId(hash::sha256(&encoded, encoded.len()).map_err(|_| Error::Invalid)?);
        Ok(Self {
            version,
            piece,
            files,
            encoded: encoded.into(),
            id,
        })
    }

    /// Decode exactly one canonical manifest under `limits`.
    /// # Errors
    /// `Limit` for more bytes or files than the limits allow; `Invalid` for a wrong magic or version, truncation, trailing
    /// bytes, or any broken path, order, size or count rule.
    pub fn decode(bytes: &[u8], limits: Limits) -> Result<Self, Error> {
        tracing::trace!("Decoding a canonical manifest");
        if u64::try_from(bytes.len()).map_or(true, |n| n > limits.bytes) {
            return Err(Error::Limit);
        }
        let mut reader = Reader(bytes);
        if reader.take(8)? != MAGIC {
            return Err(Error::Invalid);
        }
        let [version] = reader.array::<1>()?;
        if version != FORMAT_VERSION && version != TREE_VERSION {
            return Err(Error::Invalid);
        }
        let piece = PieceSize::new(reader.u32()?)?;
        let count = reader.u32()?;
        if count == 0 {
            return Err(Error::Invalid);
        }
        if count > limits.files {
            return Err(Error::Limit);
        }
        let mut files = Vec::new();
        for _ in 0..count {
            files.push(record(&mut reader, piece, version)?);
        }
        if !reader.0.is_empty() {
            return Err(Error::Invalid);
        }
        let manifest = Self::with_version(version, piece, files)?;
        // A canonical manifest reproduces its own bytes; anything else is refused rather than normalized.
        if *manifest.encoded != *bytes {
            return Err(Error::Invalid);
        }
        Ok(manifest)
    }

    /// The manifest format version: [`FORMAT_VERSION`] or [`TREE_VERSION`].
    pub fn version(&self) -> u8 {
        self.version
    }

    /// The share's piece size.
    pub fn piece_size(&self) -> PieceSize {
        self.piece
    }

    /// The files in canonical order; a file's position is its file index.
    pub fn files(&self) -> &[FileRecord] {
        &self.files
    }

    /// The exact canonical bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.encoded
    }

    /// The share ID.
    pub fn id(&self) -> ShareId {
        self.id
    }
}

// The canonical bytes of validated records.
fn encode(version: u8, piece: PieceSize, files: &[FileRecord]) -> Result<Vec<u8>, Error> {
    let length = |n: usize| u32::try_from(n).map_err(|_| Error::Invalid);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(MAGIC);
    bytes.push(version);
    bytes.extend_from_slice(&piece.bytes().to_be_bytes());
    bytes.extend_from_slice(&length(files.len())?.to_be_bytes());
    for file in files {
        bytes.extend_from_slice(&length(file.path.components().len())?.to_be_bytes());
        for component in file.path.components() {
            bytes.extend_from_slice(&length(component.len())?.to_be_bytes());
            bytes.extend_from_slice(component.as_bytes());
        }
        bytes.extend_from_slice(&file.size.to_be_bytes());
        bytes.extend_from_slice(&piece.count(file.size)?.to_be_bytes());
        match file.root {
            Some(root) => bytes.extend_from_slice(&root),
            None => file.pieces.iter().for_each(|h| bytes.extend_from_slice(h)),
        }
        bytes.extend_from_slice(&file.hash);
    }
    Ok(bytes)
}

// One file record, with every count checked against the remaining bytes before anything is collected.
fn record(reader: &mut Reader, piece: PieceSize, version: u8) -> Result<FileRecord, Error> {
    let components = reader.u32()?;
    // Every component needs at least five bytes, so a larger count cannot be real.
    if components == 0 || u64::from(components) > (reader.0.len() as u64) / 5 {
        return Err(Error::Invalid);
    }
    let mut names = Vec::new();
    for _ in 0..components {
        let length = usize::try_from(reader.u32()?).map_err(|_| Error::Invalid)?;
        names.push(path::component(reader.take(length)?)?.to_string());
    }
    let path = FilePath::new(names)?;
    let size = u64::from_be_bytes(reader.array()?);
    let count = reader.u32()?;
    if count != piece.count(size)? {
        return Err(Error::Invalid);
    }
    if version == TREE_VERSION {
        return Ok(FileRecord {
            path,
            size,
            pieces: Vec::new(),
            root: Some(reader.array()?),
            hash: reader.array()?,
        });
    }
    if u64::from(count) > (reader.0.len() as u64) / 32 {
        return Err(Error::Invalid);
    }
    let pieces = (0..count)
        .map(|_| reader.array())
        .collect::<Result<_, _>>()?;
    Ok(FileRecord {
        path,
        size,
        pieces,
        root: None,
        hash: reader.array()?,
    })
}

// A cursor over untrusted bytes that never reads past the end.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    // Consume exactly `n` bytes.
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if n > self.0.len() {
            return Err(Error::Invalid);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    // Consume exactly N bytes as an array.
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Invalid)
    }

    // Consume a big-endian u32.
    fn u32(&mut self) -> Result<u32, Error> {
        self.array().map(u32::from_be_bytes)
    }
}

#[cfg(test)]
#[path = "codec_tests.rs"]
pub(crate) mod tests;
