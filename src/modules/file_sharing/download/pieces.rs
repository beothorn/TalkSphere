//! The requester's durable store of verified manifests and pieces (CR2SE Public File Sharing section 18).
//!
//! Callers: the downloader, extraction, the requester contract (as its manifest port) and `node-ctl`. Each share has its own
//! owner-only directory holding the verified manifest and, for every file being downloaded, two sparse files: `N.part`,
//! the file's bytes at their own offsets, and `N.hashes`, the 32-byte hash of every verified piece at `index * 32`. A piece
//! counts as stored only once both its bytes and its hash are durable: a range's bytes are written and synced first, then
//! its hashes, so a crash in between leaves those pieces missing, never wrong. A hash of all zero bytes marks a missing
//! piece. Stored pieces are verified again against their recorded hash, and against the manifest's piece hash when the
//! manifest lists one, whenever they are read, so damaged storage reads as missing. This layout keeps a 43 GB download in two
//! files instead of millions, lets an interrupted download resume with only the missing pieces, and leaves a complete
//! `N.part` that is exactly the file. Stores written by earlier versions, with one file per piece, are migrated on open.
use crate::modules::{
    cryptography::primitives::hash::{self, Sha256State},
    discovery::codec::ShareId,
    file_sharing::{
        check,
        error::Error,
        manifest::{FileRecord, Limits as ManifestLimits, Manifest},
        profile,
        request::Range,
        service::client::Manifests,
    },
    messaging::file_io::{create_dir, hex, unhex, write_atomic},
};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    os::unix::fs::{FileExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

/// Bytes of one recorded piece hash.
const HASH_BYTES: u64 = 32;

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
    /// 64 shares and no byte bound beyond the free disk space (checked when a download begins), with the profile's manifest
    /// bound and file count.
    fn default() -> Self {
        Self {
            shares: 64,
            bytes: u64::MAX,
            manifest: ManifestLimits {
                bytes: profile::MAXIMUM_MANIFEST_BYTES,
                files: profile::MAXIMUM_FILES,
            },
        }
    }
}

/// One run of consecutive missing pieces of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gap {
    /// The file's index in the manifest.
    pub file: u32,
    /// The first missing piece.
    pub first: u32,
    /// How many consecutive pieces are missing from `first`.
    pub count: u32,
}

/// How far a download has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Pieces stored and verified.
    pub stored_pieces: u64,
    /// Pieces of every file.
    pub total_pieces: u64,
    /// Bytes of the stored pieces.
    pub stored_bytes: u64,
    /// Bytes of every file.
    pub total_bytes: u64,
}

/// The verified pieces this node holds.
pub struct Pieces {
    directory: PathBuf,
    limits: Limits,
    shares: Mutex<BTreeMap<ShareId, Held>>,
}

// One kept share: its manifest and, per file, which pieces are stored.
struct Held {
    manifest: Arc<Manifest>,
    present: Vec<Bits>,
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
            migrate(&path, &manifest)?;
            let present = manifest
                .files()
                .iter()
                .enumerate()
                .map(|(index, record)| load_present(&path, index, record, manifest.piece_size()))
                .collect::<Result<_, _>>()?;
            shares.insert(
                id,
                Held {
                    manifest: Arc::new(manifest),
                    present,
                },
            );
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
    /// `Limit` above the store bounds or when the disk holding the store has less free space than the share's bytes not yet
    /// stored by other downloads; `Storage` on a failed write.
    pub fn begin(&self, manifest: &Manifest) -> Result<Arc<Manifest>, Error> {
        tracing::trace!("Keeping a downloaded manifest");
        let id = manifest.id();
        let mut shares = self.lock();
        if let Some(held) = shares.get(&id) {
            return Ok(held.manifest.clone());
        }
        let held: u64 = shares.values().map(|h| total(&h.manifest)).sum();
        if shares.len() >= self.limits.shares
            || manifest.bytes().len() as u64 > self.limits.manifest.bytes
            || manifest.files().len() > self.limits.manifest.files as usize
            || held.saturating_add(total(manifest)) > self.limits.bytes
        {
            return Err(Error::Limit);
        }
        // Sparse files reserve nothing, so a download that cannot fit would fail hours later; refuse it now instead.
        if let Ok(space) = rustix::fs::statvfs(&self.directory) {
            let free = space.f_bavail.saturating_mul(space.f_frsize);
            if total(manifest) > free {
                tracing::warn!(
                    needed = total(manifest),
                    free,
                    "Not enough free disk space for a download"
                );
                return Err(Error::Limit);
            }
        }
        let directory = self.share_dir(id);
        create_dir(&directory).map_err(|_| Error::Storage)?;
        write_atomic(&directory.join("manifest"), manifest.bytes()).map_err(|_| Error::Storage)?;
        let manifest = Arc::new(manifest.clone());
        let present = manifest
            .files()
            .iter()
            .map(|f| Bits::new(piece_count(f, manifest.piece_size())))
            .collect();
        shares.insert(
            id,
            Held {
                manifest: manifest.clone(),
                present,
            },
        );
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
        tracing::trace!("Removing a downloaded share");
        let mut shares = self.lock();
        if shares.remove(&share).is_none() {
            return Ok(false);
        }
        std::fs::remove_dir_all(self.share_dir(share)).map_err(|_| Error::Storage)?;
        Ok(true)
    }

    /// Store every piece of `data` for `range` whose hash matches the manifest, returning how many were newly stored.
    ///
    /// A version 2 manifest lists no piece hashes, so its range is stored only when `proof` (the download's range proof)
    /// proves every piece against the file's piece root; each piece's proven hash is recorded so it can be checked again
    /// when read. A version 1 range must come without a proof.
    /// # Errors
    /// `NotAvailable` for an unknown share; `Invalid` when the data is not the range's length, a version 1 piece does not
    /// match (the matching pieces are still stored) or a version 2 proof is missing or fails (nothing is stored); `Storage`
    /// on a failed write.
    pub fn record(
        &self,
        share: ShareId,
        range: &Range,
        data: &[u8],
        proof: Option<&[u8]>,
    ) -> Result<u32, Error> {
        tracing::trace!("Recording downloaded pieces");
        let manifest = self.manifest(share).ok_or(Error::NotAvailable)?;
        let file = manifest
            .files()
            .get(range.file_index as usize)
            .ok_or(Error::Invalid)?;
        if file.root.is_some() {
            let proof = proof.ok_or(Error::Invalid)?;
            if !check::pieces_proven(&manifest, range, data, proof) {
                return Err(Error::Invalid);
            }
            let (hashes, _, _) =
                check::piece_hashes(&manifest, range, data).ok_or(Error::Invalid)?;
            let mut verified = Vec::with_capacity(hashes.len());
            let mut offset = 0usize;
            for (i, digest) in hashes.into_iter().enumerate() {
                let index = range.first_piece + i as u32;
                let (_, length) = manifest.piece_size().bounds(file.size, index)?;
                verified.push((index, offset, digest));
                offset += length as usize;
            }
            return self.write_verified(share, &manifest, range.file_index, data, &verified);
        }
        if proof.is_some() {
            return Err(Error::Invalid);
        }
        let mut verified = Vec::new();
        let mut mismatch = false;
        let mut offset = 0usize;
        for index in range.first_piece..range.first_piece.saturating_add(range.piece_count) {
            let (_, length) = manifest.piece_size().bounds(file.size, index)?;
            let end = offset.checked_add(length as usize).ok_or(Error::Invalid)?;
            let chunk = data.get(offset..end).ok_or(Error::Invalid)?;
            let digest = hash::sha256(chunk, chunk.len()).map_err(|_| Error::Invalid)?;
            if listed_hash(file, index) == Some(digest) {
                verified.push((index, offset, digest));
            } else {
                mismatch = true;
            }
            offset = end;
        }
        let stored = self.write_verified(share, &manifest, range.file_index, data, &verified)?;
        if mismatch || offset != data.len() {
            return Err(Error::Invalid);
        }
        Ok(stored)
    }

    /// Whether a verified copy of a piece is recorded; its bytes are checked again when read.
    pub fn has(&self, share: ShareId, file: u32, piece: u32) -> bool {
        self.lock()
            .get(&share)
            .and_then(|h| h.present.get(file as usize))
            .is_some_and(|bits| bits.get(piece))
    }

    /// The verified bytes of a stored piece.
    /// # Errors
    /// `NotAvailable` when absent or the share or piece is unknown; `Storage` when the stored bytes no longer match.
    pub fn piece(&self, share: ShareId, file: u32, piece: u32) -> Result<Vec<u8>, Error> {
        if !self.has(share, file, piece) {
            return Err(Error::NotAvailable);
        }
        let manifest = self.manifest(share).ok_or(Error::NotAvailable)?;
        let record = manifest
            .files()
            .get(file as usize)
            .ok_or(Error::NotAvailable)?;
        let directory = self.share_dir(share);
        let part = File::open(part_path(&directory, file)).map_err(|_| Error::Storage)?;
        let hashes = File::open(hashes_path(&directory, file)).map_err(|_| Error::Storage)?;
        read_piece(&part, &hashes, &manifest, record, piece)
    }

    /// How many pieces of the share are still missing.
    /// # Errors
    /// `NotAvailable` for an unknown share.
    pub fn missing_count(&self, share: ShareId) -> Result<u64, Error> {
        let shares = self.lock();
        let held = shares.get(&share).ok_or(Error::NotAvailable)?;
        Ok(held.present.iter().map(Bits::missing).sum())
    }

    /// Stored and total pieces and bytes of a share.
    /// # Errors
    /// `NotAvailable` for an unknown share.
    pub fn progress(&self, share: ShareId) -> Result<Progress, Error> {
        let shares = self.lock();
        let held = shares.get(&share).ok_or(Error::NotAvailable)?;
        let size = held.manifest.piece_size();
        let mut progress = Progress {
            stored_pieces: 0,
            total_pieces: 0,
            stored_bytes: 0,
            total_bytes: total(&held.manifest),
        };
        for (record, bits) in held.manifest.files().iter().zip(&held.present) {
            progress.total_pieces += u64::from(bits.len);
            progress.stored_pieces += u64::from(bits.len) - bits.missing();
            // Every stored piece is full except possibly the file's last one.
            let last = bits.len.checked_sub(1);
            if let Some(index) = last.filter(|i| bits.get(*i)) {
                progress.stored_bytes += size.bounds(record.size, index).map_or(0, |(_, l)| l);
            }
            let full =
                u64::from(bits.len) - bits.missing() - u64::from(last.is_some_and(|i| bits.get(i)));
            progress.stored_bytes += full * u64::from(size.bytes());
        }
        Ok(progress)
    }

    /// The runs of consecutive missing pieces, in file and piece order, at most `limit` of them.
    /// # Errors
    /// `NotAvailable` for an unknown share.
    pub fn gaps(&self, share: ShareId, limit: usize) -> Result<Vec<Gap>, Error> {
        tracing::trace!("Listing missing piece runs");
        let shares = self.lock();
        let held = shares.get(&share).ok_or(Error::NotAvailable)?;
        let mut gaps = Vec::new();
        for (file, bits) in held.present.iter().enumerate() {
            let file = u32::try_from(file).map_err(|_| Error::Invalid)?;
            for (first, count) in bits.gaps() {
                if gaps.len() == limit {
                    return Ok(gaps);
                }
                gaps.push(Gap { file, first, count });
            }
        }
        Ok(gaps)
    }

    /// The `(file index, piece index)` pairs still missing, in order.
    /// # Errors
    /// `NotAvailable` for an unknown share.
    pub fn missing(&self, share: ShareId) -> Result<Vec<(u32, u32)>, Error> {
        Ok(self
            .gaps(share, usize::MAX)?
            .into_iter()
            .flat_map(|g| (g.first..g.first + g.count).map(move |p| (g.file, p)))
            .collect())
    }

    /// Visit the verified bytes of a complete file in order, succeeding only when the whole-file hash matches.
    ///
    /// A piece whose stored bytes no longer match is marked missing again, so the next download fetches it.
    /// # Errors
    /// `NotAvailable` when a piece is missing or damaged; `Invalid` when the assembled file does not match its hash; the
    /// writer's error.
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
        let mut whole = Sha256State::new(usize::try_from(record.size).map_err(|_| Error::Limit)?);
        let count = piece_count(record, manifest.piece_size());
        if count > 0 {
            let directory = self.share_dir(share);
            let part = File::open(part_path(&directory, file)).map_err(|_| Error::NotAvailable)?;
            let hashes =
                File::open(hashes_path(&directory, file)).map_err(|_| Error::NotAvailable)?;
            for piece in 0..count {
                if !self.has(share, file, piece) {
                    return Err(Error::NotAvailable);
                }
                let bytes = match read_piece(&part, &hashes, &manifest, record, piece) {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        self.forget_piece(share, file, piece);
                        return Err(Error::NotAvailable);
                    }
                };
                whole.update(&bytes).map_err(|_| Error::Invalid)?;
                write(&bytes)?;
            }
        }
        if whole.finish() != record.hash {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    /// Where the complete bytes of `file` are kept. Use it only after `assemble` succeeded for that file: it is then exactly
    /// the file, and nothing writes to it again.
    pub fn part_path(&self, share: ShareId, file: u32) -> PathBuf {
        part_path(&self.share_dir(share), file)
    }

    // Write the verified pieces of one range and record their hashes: bytes first, synced, then hashes, synced.
    fn write_verified(
        &self,
        share: ShareId,
        manifest: &Manifest,
        file: u32,
        data: &[u8],
        verified: &[(u32, usize, [u8; 32])],
    ) -> Result<u32, Error> {
        let fresh: Vec<_> = verified
            .iter()
            .filter(|(index, _, _)| !self.has(share, file, *index))
            .collect();
        if fresh.is_empty() {
            return Ok(0);
        }
        let directory = self.share_dir(share);
        let record = manifest.files().get(file as usize).ok_or(Error::Invalid)?;
        let part = open_rw(&part_path(&directory, file))?;
        let size = manifest.piece_size();
        for (index, offset, _) in &fresh {
            let (start, length) = size.bounds(record.size, *index)?;
            let bytes = &data[*offset..*offset + length as usize];
            part.write_all_at(bytes, start)
                .map_err(|_| Error::Storage)?;
        }
        part.sync_data().map_err(|_| Error::Storage)?;
        let hashes = open_rw(&hashes_path(&directory, file))?;
        for (index, _, digest) in &fresh {
            hashes
                .write_all_at(digest, u64::from(*index) * HASH_BYTES)
                .map_err(|_| Error::Storage)?;
        }
        hashes.sync_data().map_err(|_| Error::Storage)?;
        let mut shares = self.lock();
        let bits = shares
            .get_mut(&share)
            .and_then(|h| h.present.get_mut(file as usize))
            .ok_or(Error::NotAvailable)?;
        for (index, _, _) in &fresh {
            bits.set(*index, true);
        }
        Ok(fresh.len() as u32)
    }

    // Mark a damaged piece missing so it is fetched again.
    fn forget_piece(&self, share: ShareId, file: u32, piece: u32) {
        tracing::warn!(
            file,
            piece,
            "A stored piece no longer matches its hash; it will be downloaded again"
        );
        if let Some(bits) = self
            .lock()
            .get_mut(&share)
            .and_then(|h| h.present.get_mut(file as usize))
        {
            bits.set(piece, false);
        }
    }

    // The directory of one share.
    fn share_dir(&self, share: ShareId) -> PathBuf {
        self.directory.join(hex(&share.0))
    }

    // The share index, even after a panic elsewhere: it changes only after the filesystem did.
    fn lock(&self) -> MutexGuard<'_, BTreeMap<ShareId, Held>> {
        self.shares.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Manifests for Pieces {
    fn manifest(&self, share: ShareId) -> Option<Arc<Manifest>> {
        self.lock().get(&share).map(|h| h.manifest.clone())
    }
}

// A fixed-size set of piece flags.
struct Bits {
    words: Vec<u64>,
    len: u32,
}

impl Bits {
    // All `len` pieces missing.
    fn new(len: u32) -> Self {
        Self {
            words: vec![0; (len as usize).div_ceil(64)],
            len,
        }
    }
    // Whether piece `i` is stored; out-of-range pieces are not.
    fn get(&self, i: u32) -> bool {
        i < self.len && self.words[(i / 64) as usize] & (1 << (i % 64)) != 0
    }
    // Mark piece `i` stored or missing.
    fn set(&mut self, i: u32, value: bool) {
        if i >= self.len {
            return;
        }
        let word = &mut self.words[(i / 64) as usize];
        if value {
            *word |= 1 << (i % 64);
        } else {
            *word &= !(1 << (i % 64));
        }
    }
    // How many pieces are missing.
    fn missing(&self) -> u64 {
        u64::from(self.len)
            - self
                .words
                .iter()
                .map(|w| u64::from(w.count_ones()))
                .sum::<u64>()
    }
    // The runs of missing pieces as (first, count), skipping full words quickly.
    fn gaps(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let mut i = 0u32;
        std::iter::from_fn(move || {
            while i < self.len && self.get(i) {
                if i.is_multiple_of(64) && self.words[(i / 64) as usize] == u64::MAX {
                    i += 64;
                } else {
                    i += 1;
                }
            }
            if i >= self.len {
                return None;
            }
            let first = i;
            while i < self.len && !self.get(i) {
                i += 1;
            }
            Some((first, i - first))
        })
    }
}

// The number of pieces of a file record: listed in version 1, from the size in version 2.
fn piece_count(
    record: &FileRecord,
    piece: crate::modules::file_sharing::manifest::PieceSize,
) -> u32 {
    record.piece_count(piece).unwrap_or(0)
}

// The manifest's own hash of a piece, when the manifest lists piece hashes.
fn listed_hash(record: &FileRecord, piece: u32) -> Option<[u8; 32]> {
    record.pieces.get(piece as usize).copied()
}

// Which pieces of one file have a recorded hash; the bytes are verified when read.
fn load_present(
    directory: &Path,
    file: usize,
    record: &FileRecord,
    piece: crate::modules::file_sharing::manifest::PieceSize,
) -> Result<Bits, Error> {
    let count = piece_count(record, piece);
    let mut bits = Bits::new(count);
    let Ok(hashes) = std::fs::read(hashes_path(directory, file as u32)) else {
        return Ok(bits);
    };
    for (index, digest) in hashes
        .as_chunks::<32>()
        .0
        .iter()
        .enumerate()
        .take(count as usize)
    {
        let index = index as u32;
        let listed = listed_hash(record, index);
        if *digest != [0; 32] && listed.is_none_or(|l| l == *digest) {
            bits.set(index, true);
        }
    }
    Ok(bits)
}

// Read one stored piece and check it against its recorded hash and the manifest's listed hash.
fn read_piece(
    part: &File,
    hashes: &File,
    manifest: &Manifest,
    record: &FileRecord,
    piece: u32,
) -> Result<Vec<u8>, Error> {
    let (start, length) = manifest.piece_size().bounds(record.size, piece)?;
    let mut bytes = vec![0; length as usize];
    part.read_exact_at(&mut bytes, start)
        .map_err(|_| Error::Storage)?;
    let mut recorded = [0; 32];
    hashes
        .read_exact_at(&mut recorded, u64::from(piece) * HASH_BYTES)
        .map_err(|_| Error::Storage)?;
    let digest = hash::sha256(&bytes, bytes.len()).map_err(|_| Error::Storage)?;
    if digest != recorded || listed_hash(record, piece).is_some_and(|l| l != digest) {
        return Err(Error::Storage);
    }
    Ok(bytes)
}

// Move pieces kept one file per piece by earlier versions into the sparse layout, then delete them.
fn migrate(directory: &Path, manifest: &Manifest) -> Result<(), Error> {
    let mut legacy = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(|_| Error::Storage)? {
        let path = entry.map_err(|_| Error::Storage)?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some((file, piece)) = name
            .strip_suffix(".piece")
            .and_then(|stem| stem.split_once('-'))
            .and_then(|(f, p)| Some((f.parse::<u32>().ok()?, p.parse::<u32>().ok()?)))
        else {
            continue;
        };
        legacy.push((file, piece, path));
    }
    if legacy.is_empty() {
        return Ok(());
    }
    tracing::info!(
        pieces = legacy.len(),
        "Migrating downloaded pieces to the sparse layout"
    );
    for (file, piece, path) in &legacy {
        let Some(record) = manifest.files().get(*file as usize) else {
            continue;
        };
        let bytes = std::fs::read(path).map_err(|_| Error::Storage)?;
        let digest = hash::sha256(&bytes, bytes.len()).map_err(|_| Error::Storage)?;
        let Ok((start, length)) = manifest.piece_size().bounds(record.size, *piece) else {
            continue;
        };
        if listed_hash(record, *piece) != Some(digest) || bytes.len() as u64 != length {
            continue;
        }
        let part = open_rw(&part_path(directory, *file))?;
        part.write_all_at(&bytes, start)
            .map_err(|_| Error::Storage)?;
        part.sync_data().map_err(|_| Error::Storage)?;
        let hashes = open_rw(&hashes_path(directory, *file))?;
        hashes
            .write_all_at(&digest, u64::from(*piece) * HASH_BYTES)
            .map_err(|_| Error::Storage)?;
        hashes.sync_data().map_err(|_| Error::Storage)?;
    }
    for (_, _, path) in legacy {
        std::fs::remove_file(path).map_err(|_| Error::Storage)?;
    }
    Ok(())
}

// Open (creating, owner-only) a sparse file for positioned writes.
fn open_rw(path: &Path) -> Result<File, Error> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map_err(|_| Error::Storage)
}

// The bytes of file `file` of a share.
fn part_path(directory: &Path, file: u32) -> PathBuf {
    directory.join(format!("{file}.part"))
}

// The recorded piece hashes of file `file` of a share.
fn hashes_path(directory: &Path, file: u32) -> PathBuf {
    directory.join(format!("{file}.hashes"))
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
