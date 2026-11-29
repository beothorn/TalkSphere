//! The requester's durable store of verified manifests and pieces (CR2SE Public File Sharing section 18).
//!
//! Callers: the downloader, extraction, the requester contract (as its manifest port) and `node-ctl`. Each share has its own
//! owner-only directory holding the verified manifest and one file per verified piece, named by file and piece index, so a
//! piece is never reused under another share and an interrupted download resumes with only the missing pieces. A piece is
//! written only after its own hash matches the manifest, and a file is complete only after its whole-file hash matches. Files
//! are replaced atomically; stored pieces are verified again whenever they are read.
use crate::modules::{
    cryptography::primitives::hash::{self, Sha256State},
    discovery::codec::ShareId,
    file_sharing::{
        error::Error,
        manifest::{Limits as ManifestLimits, Manifest},
        profile,
        request::Range,
        service::client::Manifests,
    },
    messaging::file_io::{create_dir, hex, unhex, write_atomic},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

/// Finite bounds of one download store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most shares kept.
    pub shares: usize,
    /// Most file bytes of all kept shares, counted by their manifests.
    pub bytes: u64,
    /// Largest manifest and most files of one share.
    pub manifest: ManifestLimits,
}

impl Default for Limits {
    /// 64 shares and 256 MiB with the profile's manifest bound and file count.
    fn default() -> Self {
        Self {
            shares: 64,
            bytes: 256 * 1024 * 1024,
            manifest: ManifestLimits {
                bytes: profile::MAXIMUM_MANIFEST_BYTES,
                files: profile::MAXIMUM_FILES,
            },
        }
    }
}

/// The verified pieces this node holds.
pub struct Pieces {
    directory: PathBuf,
    limits: Limits,
    shares: Mutex<BTreeMap<ShareId, Arc<Manifest>>>,
}

impl Pieces {
    /// Open (creating when absent) the store in `directory`.
    /// # Errors
    /// `Storage` when it is unusable or holds a malformed, misnamed or over-limit share.
    pub fn open(directory: &Path, limits: Limits) -> Result<Self, Error> {
        tracing::trace!("Opening the downloader's piece store");
        create_dir(directory).map_err(|_| Error::Storage)?;
        let mut shares = BTreeMap::new();
        for entry in std::fs::read_dir(directory).map_err(|_| Error::Storage)? {
            let path = entry.map_err(|_| Error::Storage)?.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            let Some(id) = unhex(name).map(ShareId) else {
                continue;
            };
            let manifest_path = path.join("manifest");
            // A share directory without a manifest is an interrupted begin; it holds nothing usable.
            if !manifest_path.exists() {
                continue;
            }
            let bytes = std::fs::read(manifest_path).map_err(|_| Error::Storage)?;
            let manifest = Manifest::decode(&bytes, limits.manifest).map_err(|_| Error::Storage)?;
            if manifest.id() != id {
                return Err(Error::Storage);
            }
            shares.insert(id, Arc::new(manifest));
        }
        if shares.len() > limits.shares {
            return Err(Error::Storage);
        }
        Ok(Self {
            directory: directory.to_path_buf(),
            limits,
            shares: Mutex::new(shares),
        })
    }

    /// The manifest limits a downloaded manifest must satisfy.
    pub fn manifest_limits(&self) -> ManifestLimits {
        self.limits.manifest
    }

    /// Keep a verified manifest so its pieces can be stored; keeping it again changes nothing.
    /// # Errors
    /// `Limit` above the store bounds; `Storage` on a failed write.
    pub fn begin(&self, manifest: &Manifest) -> Result<Arc<Manifest>, Error> {
        tracing::trace!("Keeping a downloaded manifest");
        let id = manifest.id();
        let mut shares = self.lock();
        if let Some(held) = shares.get(&id) {
            return Ok(held.clone());
        }
        let held: u64 = shares.values().map(|m| total(m)).sum();
        if shares.len() >= self.limits.shares
            || manifest.bytes().len() as u64 > self.limits.manifest.bytes
            || manifest.files().len() > self.limits.manifest.files as usize
            || held.saturating_add(total(manifest)) > self.limits.bytes
        {
            return Err(Error::Limit);
        }
        let directory = self.directory.join(hex(&id.0));
        create_dir(&directory).map_err(|_| Error::Storage)?;
        write_atomic(&directory.join("manifest"), manifest.bytes()).map_err(|_| Error::Storage)?;
        let manifest = Arc::new(manifest.clone());
        shares.insert(id, manifest.clone());
        Ok(manifest)
    }

    /// Every kept share.
    pub fn shares(&self) -> Vec<ShareId> {
        self.lock().keys().copied().collect()
    }

    /// Forget a share and delete its pieces.
    /// # Errors
    /// `Storage` when they cannot be removed.
    pub fn remove(&self, share: ShareId) -> Result<bool, Error> {
        let mut shares = self.lock();
        if shares.remove(&share).is_none() {
            return Ok(false);
        }
        std::fs::remove_dir_all(self.directory.join(hex(&share.0))).map_err(|_| Error::Storage)?;
        Ok(true)
    }

    /// Store every piece of `data` for `range` whose hash matches, returning how many were stored.
    /// # Errors
    /// `NotAvailable` for an unknown share; `Invalid` when the data is not the range's length or any piece does not match
    /// (the matching pieces are still stored); `Storage` on a failed write.
    pub fn record(&self, share: ShareId, range: &Range, data: &[u8]) -> Result<u32, Error> {
        tracing::trace!("Recording downloaded pieces");
        let manifest = self.manifest(share).ok_or(Error::NotAvailable)?;
        let file = manifest
            .files()
            .get(range.file_index as usize)
            .ok_or(Error::Invalid)?;
        let size = manifest.piece_size();
        let mut offset = 0usize;
        let (mut stored, mut mismatch) = (0, false);
        for index in range.first_piece..range.first_piece.saturating_add(range.piece_count) {
            let (_, length) = size.bounds(file.size, index)?;
            let end = offset.checked_add(length as usize).ok_or(Error::Invalid)?;
            let chunk = data.get(offset..end).ok_or(Error::Invalid)?;
            offset = end;
            if hash::sha256(chunk, chunk.len()).ok() == file.pieces.get(index as usize).copied() {
                write_atomic(&self.piece_path(share, range.file_index, index), chunk)
                    .map_err(|_| Error::Storage)?;
                stored += 1;
            } else {
                mismatch = true;
            }
        }
        if mismatch || offset != data.len() {
            return Err(Error::Invalid);
        }
        Ok(stored)
    }

    /// Whether a verified copy of a piece is stored.
    pub fn has(&self, share: ShareId, file: u32, piece: u32) -> bool {
        self.piece(share, file, piece).is_ok()
    }

    /// The verified bytes of a stored piece.
    /// # Errors
    /// `NotAvailable` when absent or the share or piece is unknown; `Storage` when the stored bytes no longer match.
    pub fn piece(&self, share: ShareId, file: u32, piece: u32) -> Result<Vec<u8>, Error> {
        let manifest = self.manifest(share).ok_or(Error::NotAvailable)?;
        let expected = manifest
            .files()
            .get(file as usize)
            .and_then(|f| f.pieces.get(piece as usize))
            .ok_or(Error::NotAvailable)?;
        let bytes = std::fs::read(self.piece_path(share, file, piece)).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::NotAvailable
            } else {
                Error::Storage
            }
        })?;
        if hash::sha256(&bytes, bytes.len()).ok() != Some(*expected) {
            return Err(Error::Storage);
        }
        Ok(bytes)
    }

    /// The `(file index, piece index)` pairs still missing or damaged, in order.
    /// # Errors
    /// `NotAvailable` for an unknown share.
    pub fn missing(&self, share: ShareId) -> Result<Vec<(u32, u32)>, Error> {
        let manifest = self.manifest(share).ok_or(Error::NotAvailable)?;
        let mut missing = Vec::new();
        for (file, record) in manifest.files().iter().enumerate() {
            let file = u32::try_from(file).map_err(|_| Error::Invalid)?;
            for piece in 0..u32::try_from(record.pieces.len()).map_err(|_| Error::Invalid)? {
                if !self.has(share, file, piece) {
                    missing.push((file, piece));
                }
            }
        }
        Ok(missing)
    }

    /// Visit the verified bytes of a complete file in order, succeeding only when the whole-file hash matches.
    /// # Errors
    /// `NotAvailable` when a piece is missing; `Invalid` when the assembled file does not match its hash; the writer's error.
    pub fn assemble(
        &self,
        share: ShareId,
        file: u32,
        mut write: impl FnMut(&[u8]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        tracing::trace!("Assembling a verified file");
        let manifest = self.manifest(share).ok_or(Error::NotAvailable)?;
        let record = manifest
            .files()
            .get(file as usize)
            .ok_or(Error::NotAvailable)?;
        let size = usize::try_from(record.size).map_err(|_| Error::Limit)?;
        let mut whole = Sha256State::new(size);
        for piece in 0..u32::try_from(record.pieces.len()).map_err(|_| Error::Invalid)? {
            let bytes = self.piece(share, file, piece)?;
            whole.update(&bytes).map_err(|_| Error::Invalid)?;
            write(&bytes)?;
        }
        if whole.finish() != record.hash {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    // The file of one stored piece.
    fn piece_path(&self, share: ShareId, file: u32, piece: u32) -> PathBuf {
        self.directory
            .join(hex(&share.0))
            .join(format!("{file}-{piece}.piece"))
    }

    // The share index, even after a panic elsewhere: it changes only after the filesystem did.
    fn lock(&self) -> MutexGuard<'_, BTreeMap<ShareId, Arc<Manifest>>> {
        self.shares.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Manifests for Pieces {
    fn manifest(&self, share: ShareId) -> Option<Arc<Manifest>> {
        self.lock().get(&share).cloned()
    }
}

// The file bytes a manifest describes.
fn total(manifest: &Manifest) -> u64 {
    manifest
        .files()
        .iter()
        .fold(0u64, |sum, f| sum.saturating_add(f.size))
}

#[cfg(test)]
#[path = "pieces_tests.rs"]
pub(crate) mod tests;
