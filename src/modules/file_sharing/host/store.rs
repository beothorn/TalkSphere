//! The host's durable, bounded store of complete shares (CR2SE Public File Sharing section 8).
//!
//! Callers: the host engine and node composition. Each share lives in its own owner-only directory named by its share ID,
//! holding the canonical manifest and one file per manifest file named by index, never by a manifest path, so no share name
//! ever becomes a filesystem path. A share is copied into a temporary directory, every piece and file hash is verified, and
//! the directory is renamed into place only when all of it matches, so a share is advertised only when complete. Reads verify
//! each piece again, so damaged storage is a failure and never wrong bytes. Withdrawal renames the share away before deleting
//! it, so no later request sees a partial share.
use crate::modules::{
    cryptography::primitives::hash::{self, Sha256State},
    discovery::codec::ShareId,
    file_sharing::{
        error::Error,
        manifest::{Limits as ManifestLimits, Manifest},
        profile,
        request::Range,
    },
    messaging::file_io::{create_dir, hex, unhex, write_atomic},
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

/// Finite bounds of one store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most hosted shares.
    pub shares: usize,
    /// Most file bytes across all shares.
    pub bytes: u64,
    /// Largest manifest and most files of one share.
    pub manifest: ManifestLimits,
}

impl Default for Limits {
    /// 64 shares and 256 MiB, with the profile's manifest bound and file count.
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

/// The share store of one host.
pub struct Store {
    directory: PathBuf,
    limits: Limits,
    shares: Mutex<BTreeMap<ShareId, Arc<Manifest>>>,
}

impl Store {
    /// Open (creating when absent) the store in `directory`, loading every share. Unfinished imports are discarded.
    /// # Errors
    /// `Storage` when the directory is unusable or a share is malformed, misnamed, incomplete or above the limits; nothing is
    /// repaired.
    pub fn open(directory: &Path, limits: Limits) -> Result<Self, Error> {
        tracing::trace!("Opening the hosted share store");
        create_dir(directory).map_err(|_| Error::Storage)?;
        let mut shares = BTreeMap::new();
        for entry in std::fs::read_dir(directory).map_err(|_| Error::Storage)? {
            let path = entry.map_err(|_| Error::Storage)?.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.starts_with(".tmp-") || name.starts_with(".gone-") {
                std::fs::remove_dir_all(&path).map_err(|_| Error::Storage)?;
                continue;
            }
            let Some(id) = unhex(name).map(ShareId) else {
                continue;
            };
            let manifest = load(&path, id, limits.manifest)?;
            shares.insert(id, Arc::new(manifest));
        }
        let total: u64 = shares.values().map(|m| share_bytes(m)).sum();
        if shares.len() > limits.shares || total > limits.bytes {
            return Err(Error::Storage);
        }
        Ok(Self {
            directory: directory.to_path_buf(),
            limits,
            shares: Mutex::new(shares),
        })
    }

    /// Copy a share into the store from `source`, which opens file `index` of the manifest, and advertise it only when every
    /// piece and file hash matches. Importing a share already held changes nothing.
    /// # Errors
    /// `Limit` above the manifest or store bounds; `Invalid` when a source file differs from the manifest; `Storage` for a
    /// read or write failure. On any error nothing is advertised.
    pub fn import(
        &self,
        manifest: &Manifest,
        mut source: impl FnMut(usize) -> Result<File, Error>,
    ) -> Result<ShareId, Error> {
        tracing::trace!("Importing a share into the host store");
        let id = manifest.id();
        let bytes = manifest.bytes();
        if bytes.len() as u64 > self.limits.manifest.bytes
            || manifest.files().len() > self.limits.manifest.files as usize
        {
            return Err(Error::Limit);
        }
        let mut shares = self.lock();
        if shares.contains_key(&id) {
            return Ok(id);
        }
        let held: u64 = shares.values().map(|m| share_bytes(m)).sum();
        if shares.len() >= self.limits.shares
            || held.saturating_add(share_bytes(manifest)) > self.limits.bytes
        {
            return Err(Error::Limit);
        }
        let temporary = self.directory.join(format!(".tmp-{}", hex(&id.0)));
        let _ = std::fs::remove_dir_all(&temporary);
        create_dir(&temporary).map_err(|_| Error::Storage)?;
        let copied = copy_share(manifest, &temporary, &mut source).and_then(|()| {
            let target = self.directory.join(hex(&id.0));
            std::fs::rename(&temporary, target).map_err(|_| Error::Storage)
        });
        if let Err(error) = copied {
            let _ = std::fs::remove_dir_all(&temporary);
            return Err(error);
        }
        shares.insert(id, Arc::new(manifest.clone()));
        Ok(id)
    }

    /// Stop hosting a share and delete its bytes; withdrawing an unknown share changes nothing.
    /// # Errors
    /// `Storage` when it cannot be moved away.
    pub fn withdraw(&self, id: ShareId) -> Result<bool, Error> {
        tracing::trace!("Withdrawing a hosted share");
        let mut shares = self.lock();
        if !shares.contains_key(&id) {
            return Ok(false);
        }
        let gone = self.directory.join(format!(".gone-{}", hex(&id.0)));
        let _ = std::fs::remove_dir_all(&gone);
        std::fs::rename(self.directory.join(hex(&id.0)), &gone).map_err(|_| Error::Storage)?;
        shares.remove(&id);
        // The share is already gone for requests; a leftover directory is removed at the next open.
        let _ = std::fs::remove_dir_all(&gone);
        Ok(true)
    }

    /// The manifest of a hosted share.
    pub fn manifest(&self, id: ShareId) -> Option<Arc<Manifest>> {
        self.lock().get(&id).cloned()
    }

    /// Every hosted share ID in unsigned byte order.
    pub fn shares(&self) -> Vec<ShareId> {
        self.lock().keys().copied().collect()
    }

    /// Total file bytes of hosted shares.
    pub fn bytes(&self) -> u64 {
        self.lock().values().map(|m| share_bytes(m)).sum()
    }

    /// Read the pieces of `range` of a hosted share, verifying every piece hash. `length` is the range's exact byte count.
    /// # Errors
    /// `ShareUnavailable` when the share is not hosted; `Storage` when stored bytes are missing, short or no longer match
    /// the manifest.
    pub fn read(&self, id: ShareId, range: &Range, length: u64) -> Result<Vec<u8>, Error> {
        tracing::trace!("Reading verified pieces of a hosted share");
        let (manifest, mut file) = {
            // Opening under the lock pins the bytes: a later withdrawal cannot take an open file away.
            let shares = self.lock();
            let manifest = shares.get(&id).cloned().ok_or(Error::ShareUnavailable)?;
            let file = File::open(
                self.directory
                    .join(hex(&id.0))
                    .join(format!("file-{}", range.file_index)),
            )
            .map_err(|_| Error::Storage)?;
            (manifest, file)
        };
        let record = usize::try_from(range.file_index)
            .ok()
            .and_then(|i| manifest.files().get(i))
            .ok_or(Error::Invalid)?;
        let piece = manifest.piece_size();
        let (offset, _) = piece.bounds(record.size, range.first_piece)?;
        let length = usize::try_from(length).map_err(|_| Error::Limit)?;
        let mut data = vec![0; length];
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(&mut data))
            .map_err(|_| Error::Storage)?;
        let chunks = data.chunks(piece.bytes() as usize);
        let expected = record
            .pieces
            .iter()
            .skip(range.first_piece as usize)
            .take(range.piece_count as usize);
        let verified = chunks.len() == range.piece_count as usize
            && chunks
                .zip(expected)
                .all(|(chunk, hash)| hash::sha256(chunk, chunk.len()).is_ok_and(|h| h == *hash));
        if verified {
            Ok(data)
        } else {
            Err(Error::Storage)
        }
    }

    // The share index, even after a panic elsewhere: it changes only after the filesystem did.
    fn lock(&self) -> MutexGuard<'_, BTreeMap<ShareId, Arc<Manifest>>> {
        self.shares.lock().unwrap_or_else(|p| p.into_inner())
    }
}

// The file bytes a share occupies.
fn share_bytes(manifest: &Manifest) -> u64 {
    manifest
        .files()
        .iter()
        .fold(0u64, |sum, f| sum.saturating_add(f.size))
}

// Load one stored share, checking its name, manifest and file lengths.
fn load(directory: &Path, id: ShareId, limits: ManifestLimits) -> Result<Manifest, Error> {
    let path = directory.join("manifest");
    let length = std::fs::metadata(&path).map_err(|_| Error::Storage)?.len();
    if length > limits.bytes {
        return Err(Error::Storage);
    }
    let bytes = std::fs::read(path).map_err(|_| Error::Storage)?;
    let manifest = Manifest::decode(&bytes, limits).map_err(|_| Error::Storage)?;
    if manifest.id() != id {
        return Err(Error::Storage);
    }
    for (index, file) in manifest.files().iter().enumerate() {
        let stored = std::fs::metadata(directory.join(format!("file-{index}")))
            .map_err(|_| Error::Storage)?;
        if stored.len() != file.size {
            return Err(Error::Storage);
        }
    }
    Ok(manifest)
}

// Copy every file into `directory`, verifying pieces and file hashes, then write the manifest and sync the directory.
fn copy_share(
    manifest: &Manifest,
    directory: &Path,
    source: &mut impl FnMut(usize) -> Result<File, Error>,
) -> Result<(), Error> {
    let piece = manifest.piece_size();
    let mut buffer = vec![0; piece.bytes() as usize];
    for (index, record) in manifest.files().iter().enumerate() {
        let mut input = source(index)?;
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join(format!("file-{index}")))
            .map_err(|_| Error::Storage)?;
        let size = usize::try_from(record.size).map_err(|_| Error::Limit)?;
        let mut whole = Sha256State::new(size);
        for (piece_index, expected) in record.pieces.iter().enumerate() {
            let index = u32::try_from(piece_index).map_err(|_| Error::Invalid)?;
            let (_, length) = piece.bounds(record.size, index)?;
            let chunk = &mut buffer[..length as usize];
            input.read_exact(chunk).map_err(|_| Error::Invalid)?;
            if hash::sha256(chunk, chunk.len()).map_err(|_| Error::Invalid)? != *expected {
                return Err(Error::Invalid);
            }
            whole.update(chunk).map_err(|_| Error::Invalid)?;
            output.write_all(chunk).map_err(|_| Error::Storage)?;
        }
        let mut extra = [0];
        if input.read(&mut extra).map_err(|_| Error::Storage)? != 0 || whole.finish() != record.hash
        {
            return Err(Error::Invalid);
        }
        output.sync_all().map_err(|_| Error::Storage)?;
    }
    write_atomic(&directory.join("manifest"), manifest.bytes()).map_err(|_| Error::Storage)?;
    File::open(directory)
        .and_then(|d| d.sync_all())
        .map_err(|_| Error::Storage)
}

#[cfg(test)]
#[path = "store_tests.rs"]
pub(crate) mod tests;
