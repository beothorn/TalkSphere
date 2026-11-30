//! The host's durable, bounded store of complete shares (CR2SE Public File Sharing section 8).
//!
//! Callers: the host engine and node composition. Each share lives in its own owner-only directory named by its share ID,
//! holding the canonical manifest and one file per manifest file named by index, never by a manifest path, so no share name
//! ever becomes a filesystem path. A share is copied into a temporary directory, every piece and file hash is verified, and
//! the directory is renamed into place only when all of it matches, so a share is advertised only when complete. Reads verify
//! each piece again, so damaged storage is a failure and never wrong bytes. Withdrawal renames the share away before deleting
//! it, so no later request sees a partial share.
//!
//! A share can instead be hosted *in place*: the store keeps the manifest and, per file, the path and [`Stamp`] (device,
//! inode, size and change times) the file had while its manifest was built, and reads the file where it is. Nothing is
//! copied, so a 43 GB file needs no second 43 GB. A file is reopened without following any symbolic link and its stamp
//! compared every time; a file that changed, moved or disappeared makes the store withdraw the share and fail the read,
//! and pieces are still verified as they are read. In-place shares count toward the share limit but not the byte limit,
//! which bounds the store's own copies.
//!
//! A version 2 share also keeps, per file, its piece tree in `tree-N` (every level, about 64 bytes per piece), checked
//! against the manifest's piece root when it is written. Reads verify each piece against the tree's leaf, and range proofs
//! are built from the file with a few positioned reads.
use crate::modules::{
    cryptography::primitives::hash::{self, Sha256State},
    discovery::codec::ShareId,
    file_sharing::{
        error::Error,
        manifest::{
            Limits as ManifestLimits, Manifest,
            build::Stamp,
            codec::TREE_VERSION,
            tree::{self, Levels, Tree},
        },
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
    shares: Mutex<BTreeMap<ShareId, Hosted>>,
}

/// Where an in-place file is and the stamp it must still have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Absolute path of the file.
    pub path: PathBuf,
    /// Its identity when the manifest was built.
    pub stamp: Stamp,
}

// One hosted share: its manifest and, for an in-place share, its files' sources in manifest order.
#[derive(Clone)]
struct Hosted {
    manifest: Arc<Manifest>,
    sources: Option<Arc<Vec<Source>>>,
}

impl Hosted {
    // The bytes this share occupies in the store itself: none when hosted in place.
    fn stored_bytes(&self) -> u64 {
        if self.sources.is_some() {
            0
        } else {
            share_bytes(&self.manifest)
        }
    }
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
            let Some(hosted) = load(&path, id, limits.manifest)? else {
                // An in-place file changed while the node was stopped: the share is withdrawn, never served differently.
                tracing::warn!(
                    "A share hosted in place no longer matches its files and was withdrawn"
                );
                std::fs::remove_dir_all(&path).map_err(|_| Error::Storage)?;
                continue;
            };
            shares.insert(id, hosted);
        }
        let total: u64 = shares.values().map(Hosted::stored_bytes).sum();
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
        let held: u64 = shares.values().map(Hosted::stored_bytes).sum();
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
        shares.insert(
            id,
            Hosted {
                manifest: Arc::new(manifest.clone()),
                sources: None,
            },
        );
        Ok(id)
    }

    /// Host a share in place, reading its files where they are. `sources` gives, in manifest order, each file's absolute
    /// path and the stamp it had while the manifest was built; each is reopened without following links and must still
    /// have that stamp and the manifest's size. A version 2 manifest also needs `piece_hashes`, each file's piece hashes in
    /// manifest order, whose tree must have the manifest's piece root; version 1 takes none. Hosting a share already held
    /// changes nothing.
    /// # Errors
    /// `Limit` above the manifest or share-count bounds; `Invalid` for a source that is missing, a link, another file or
    /// changed, or piece hashes that do not give the manifest's roots; `Storage` for a write failure. On any error nothing
    /// is advertised.
    pub fn import_in_place(
        &self,
        manifest: &Manifest,
        sources: Vec<Source>,
        piece_hashes: &[Vec<[u8; 32]>],
    ) -> Result<ShareId, Error> {
        tracing::trace!("Hosting a share in place");
        let id = manifest.id();
        if manifest.bytes().len() as u64 > self.limits.manifest.bytes
            || manifest.files().len() > self.limits.manifest.files as usize
        {
            return Err(Error::Limit);
        }
        if sources.len() != manifest.files().len() {
            return Err(Error::Invalid);
        }
        for (source, record) in sources.iter().zip(manifest.files()) {
            if source.stamp.size != record.size || open_source(source).is_err() {
                return Err(Error::Invalid);
            }
        }
        let trees = trees_from_hashes(manifest, piece_hashes)?;
        let mut shares = self.lock();
        if shares.contains_key(&id) {
            return Ok(id);
        }
        if shares.len() >= self.limits.shares {
            return Err(Error::Limit);
        }
        let temporary = self.directory.join(format!(".tmp-{}", hex(&id.0)));
        let _ = std::fs::remove_dir_all(&temporary);
        create_dir(&temporary).map_err(|_| Error::Storage)?;
        let written = write_trees(&temporary, &trees)
            .and_then(|()| {
                write_atomic(&temporary.join("sources"), &encode_sources(&sources))
                    .map_err(|_| Error::Storage)
            })
            .and_then(|()| {
                write_atomic(&temporary.join("manifest"), manifest.bytes())
                    .map_err(|_| Error::Storage)
            })
            .map_err(|_| Error::Storage)
            .and_then(|()| {
                File::open(&temporary)
                    .and_then(|d| d.sync_all())
                    .map_err(|_| Error::Storage)
            })
            .and_then(|()| {
                std::fs::rename(&temporary, self.directory.join(hex(&id.0)))
                    .map_err(|_| Error::Storage)
            });
        if let Err(error) = written {
            let _ = std::fs::remove_dir_all(&temporary);
            return Err(error);
        }
        shares.insert(
            id,
            Hosted {
                manifest: Arc::new(manifest.clone()),
                sources: Some(Arc::new(sources)),
            },
        );
        Ok(id)
    }

    /// Whether a hosted share is served in place.
    pub fn in_place(&self, id: ShareId) -> bool {
        self.lock().get(&id).is_some_and(|h| h.sources.is_some())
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
        self.lock().get(&id).map(|h| h.manifest.clone())
    }

    /// Every hosted share ID in unsigned byte order.
    pub fn shares(&self) -> Vec<ShareId> {
        self.lock().keys().copied().collect()
    }

    /// Total file bytes of hosted shares.
    pub fn bytes(&self) -> u64 {
        self.lock().values().map(Hosted::stored_bytes).sum()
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
            let hosted = shares.get(&id).cloned().ok_or(Error::ShareUnavailable)?;
            let file = match &hosted.sources {
                None => File::open(
                    self.directory
                        .join(hex(&id.0))
                        .join(format!("file-{}", range.file_index)),
                )
                .map_err(|_| Error::Storage)?,
                Some(sources) => {
                    let source = sources
                        .get(range.file_index as usize)
                        .ok_or(Error::Invalid)?;
                    match open_source(source) {
                        Ok(file) => file,
                        Err(_) => {
                            drop(shares);
                            tracing::warn!(
                                "A file hosted in place changed; its share is withdrawn"
                            );
                            let _ = self.withdraw(id);
                            return Err(Error::Storage);
                        }
                    }
                }
            };
            (hosted.manifest, file)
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
        let verified = if manifest.version() == TREE_VERSION {
            let leaves = self.tree_file(id, range.file_index, &manifest)?;
            chunks.len() == range.piece_count as usize
                && chunks.enumerate().all(|(i, chunk)| {
                    let index = range.first_piece as usize + i;
                    hash::sha256(chunk, chunk.len()).is_ok_and(|h| {
                        leaves
                            .hash(0, index)
                            .is_ok_and(|leaf| leaf == tree::leaf(&h))
                    })
                })
        } else {
            chunks.len() == range.piece_count as usize
                && chunks
                    .zip(expected)
                    .all(|(chunk, hash)| hash::sha256(chunk, chunk.len()).is_ok_and(|h| h == *hash))
        };
        if verified {
            Ok(data)
        } else {
            Err(Error::Storage)
        }
    }

    /// The range proof of `range` of a hosted version 2 share, as concatenated hashes.
    /// # Errors
    /// `ShareUnavailable` when the share is not hosted; `Invalid` for a version 1 share or a range outside the file;
    /// `Storage` when its tree cannot be read.
    pub fn proof(&self, id: ShareId, range: &Range) -> Result<Vec<u8>, Error> {
        tracing::trace!("Building a range proof from a hosted piece tree");
        let manifest = self.manifest(id).ok_or(Error::ShareUnavailable)?;
        if manifest.version() != TREE_VERSION {
            return Err(Error::Invalid);
        }
        let levels = self.tree_file(id, range.file_index, &manifest)?;
        Ok(tree::proof_of(&levels, range.first_piece, range.piece_count)?.concat())
    }

    // The stored piece tree of one file of a version 2 share.
    fn tree_file(&self, id: ShareId, file: u32, manifest: &Manifest) -> Result<TreeFile, Error> {
        let record = manifest.files().get(file as usize).ok_or(Error::Invalid)?;
        let pieces = u64::from(record.piece_count(manifest.piece_size())?);
        TreeFile::open(
            &self.directory.join(hex(&id.0)).join(format!("tree-{file}")),
            pieces,
        )
    }

    // The share index, even after a panic elsewhere: it changes only after the filesystem did.
    fn lock(&self) -> MutexGuard<'_, BTreeMap<ShareId, Hosted>> {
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

// Load one stored share, checking its name, manifest and file lengths; `None` for an in-place share whose files changed.
fn load(directory: &Path, id: ShareId, limits: ManifestLimits) -> Result<Option<Hosted>, Error> {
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
    if manifest.version() == TREE_VERSION {
        for (index, record) in manifest.files().iter().enumerate() {
            let pieces = u64::from(
                record
                    .piece_count(manifest.piece_size())
                    .map_err(|_| Error::Storage)?,
            );
            let length = std::fs::metadata(directory.join(format!("tree-{index}")))
                .map_err(|_| Error::Storage)?
                .len();
            if length != tree::layout(pieces).1 {
                return Err(Error::Storage);
            }
        }
    }
    let sources_path = directory.join("sources");
    if sources_path.exists() {
        let sources = decode_sources(&std::fs::read(sources_path).map_err(|_| Error::Storage)?)?;
        if sources.len() != manifest.files().len() {
            return Err(Error::Storage);
        }
        let intact = sources
            .iter()
            .zip(manifest.files())
            .all(|(source, record)| {
                source.stamp.size == record.size && open_source(source).is_ok()
            });
        return Ok(intact.then(|| Hosted {
            manifest: Arc::new(manifest),
            sources: Some(Arc::new(sources)),
        }));
    }
    for (index, file) in manifest.files().iter().enumerate() {
        let stored = std::fs::metadata(directory.join(format!("file-{index}")))
            .map_err(|_| Error::Storage)?;
        if stored.len() != file.size {
            return Err(Error::Storage);
        }
    }
    Ok(Some(Hosted {
        manifest: Arc::new(manifest),
        sources: None,
    }))
}

// The piece trees of a version 2 manifest from each file's piece hashes, each checked against its piece root; none for
// version 1, whose manifest lists the hashes.
fn trees_from_hashes(
    manifest: &Manifest,
    piece_hashes: &[Vec<[u8; 32]>],
) -> Result<Vec<Tree>, Error> {
    if manifest.version() != TREE_VERSION {
        return Ok(Vec::new());
    }
    if piece_hashes.len() != manifest.files().len() {
        return Err(Error::Invalid);
    }
    manifest
        .files()
        .iter()
        .zip(piece_hashes)
        .map(|(record, hashes)| {
            let tree = Tree::build(hashes);
            let count = record.piece_count(manifest.piece_size())?;
            if tree.pieces() != u64::from(count) || Some(tree.root()) != record.root {
                return Err(Error::Invalid);
            }
            Ok(tree)
        })
        .collect()
}

// Write each file's piece tree as `tree-N` in `directory`.
fn write_trees(directory: &Path, trees: &[Tree]) -> Result<(), Error> {
    for (index, tree) in trees.iter().enumerate() {
        write_atomic(&directory.join(format!("tree-{index}")), &tree.encode())
            .map_err(|_| Error::Storage)?;
    }
    Ok(())
}

// A stored piece tree read with positioned reads, one hash at a time.
struct TreeFile {
    file: File,
    levels: Vec<(u64, usize)>,
    pieces: u64,
}

impl TreeFile {
    // Open the tree of a file of `pieces` pieces, requiring its exact length.
    fn open(path: &Path, pieces: u64) -> Result<Self, Error> {
        let file = File::open(path).map_err(|_| Error::Storage)?;
        let (levels, total) = tree::layout(pieces);
        if file.metadata().map_err(|_| Error::Storage)?.len() != total {
            return Err(Error::Storage);
        }
        Ok(Self {
            file,
            levels,
            pieces,
        })
    }
}

impl Levels for TreeFile {
    fn pieces(&self) -> u64 {
        self.pieces
    }
    fn hash(&self, level: usize, index: usize) -> Result<[u8; 32], Error> {
        use std::os::unix::fs::FileExt;
        let (offset, size) = self.levels.get(level).copied().ok_or(Error::Invalid)?;
        if index >= size {
            return Err(Error::Invalid);
        }
        let mut hash = [0; 32];
        self.file
            .read_exact_at(&mut hash, offset + index as u64 * tree::HASH_BYTES as u64)
            .map_err(|_| Error::Storage)?;
        Ok(hash)
    }
}

// Open an in-place file by its absolute path without following any symbolic link, and require its recorded stamp.
fn open_source(source: &Source) -> Result<File, Error> {
    use rustix::fs::{CWD, Mode, OFlags, ResolveFlags};
    if !source.path.is_absolute() {
        return Err(Error::Invalid);
    }
    let file = File::from(
        rustix::fs::openat2(
            CWD,
            &source.path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        )
        .map_err(|_| Error::Invalid)?,
    );
    if Stamp::of(&file)? != source.stamp {
        return Err(Error::Invalid);
    }
    Ok(file)
}

// The durable form of in-place sources: one JSON object per file with the path's bytes in hexadecimal and its stamp.
fn encode_sources(sources: &[Source]) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let list: Vec<serde_json::Value> = sources
        .iter()
        .map(|s| {
            serde_json::json!({
                "path": hex(s.path.as_os_str().as_bytes()),
                "device": s.stamp.device, "inode": s.stamp.inode, "size": s.stamp.size,
                "modified": [s.stamp.modified.0, s.stamp.modified.1],
                "changed": [s.stamp.changed.0, s.stamp.changed.1],
            })
        })
        .collect();
    serde_json::Value::Array(list).to_string().into_bytes()
}

// The sources a durable form describes; anything malformed is refused.
fn decode_sources(bytes: &[u8]) -> Result<Vec<Source>, Error> {
    use std::os::unix::ffi::OsStrExt;
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
    let number = |v: &serde_json::Value| v.as_u64().ok_or(Error::Storage);
    let signed = |v: &serde_json::Value| v.as_i64().ok_or(Error::Storage);
    let pair = |v: &serde_json::Value| -> Result<(i64, i64), Error> {
        Ok((signed(&v[0])?, signed(&v[1])?))
    };
    value
        .as_array()
        .ok_or(Error::Storage)?
        .iter()
        .map(|item| {
            let path = item["path"]
                .as_str()
                .and_then(crate::modules::messaging::file_io::unhex_vec)
                .ok_or(Error::Storage)?;
            Ok(Source {
                path: PathBuf::from(std::ffi::OsStr::from_bytes(&path)),
                stamp: Stamp {
                    device: number(&item["device"])?,
                    inode: number(&item["inode"])?,
                    size: number(&item["size"])?,
                    modified: pair(&item["modified"])?,
                    changed: pair(&item["changed"])?,
                },
            })
        })
        .collect()
}

// Copy every file into `directory`, verifying pieces and file hashes, then write the manifest and sync the directory.
fn copy_share(
    manifest: &Manifest,
    directory: &Path,
    source: &mut impl FnMut(usize) -> Result<File, Error>,
) -> Result<(), Error> {
    let piece = manifest.piece_size();
    let mut buffer = vec![0; piece.bytes() as usize];
    let mut trees = Vec::new();
    for (index, record) in manifest.files().iter().enumerate() {
        let mut input = source(index)?;
        let mut hashes = Vec::new();
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join(format!("file-{index}")))
            .map_err(|_| Error::Storage)?;
        let size = usize::try_from(record.size).map_err(|_| Error::Limit)?;
        let mut whole = Sha256State::new(size);
        for piece_index in 0..record.piece_count(piece)? {
            let (_, length) = piece.bounds(record.size, piece_index)?;
            let chunk = &mut buffer[..length as usize];
            input.read_exact(chunk).map_err(|_| Error::Invalid)?;
            let digest = hash::sha256(chunk, chunk.len()).map_err(|_| Error::Invalid)?;
            if record.root.is_none() && record.pieces.get(piece_index as usize) != Some(&digest) {
                return Err(Error::Invalid);
            }
            hashes.push(digest);
            whole.update(chunk).map_err(|_| Error::Invalid)?;
            output.write_all(chunk).map_err(|_| Error::Storage)?;
        }
        let mut extra = [0];
        if input.read(&mut extra).map_err(|_| Error::Storage)? != 0 || whole.finish() != record.hash
        {
            return Err(Error::Invalid);
        }
        output.sync_all().map_err(|_| Error::Storage)?;
        trees.push(hashes);
    }
    write_trees(directory, &trees_from_hashes(manifest, &trees)?)?;
    write_atomic(&directory.join("manifest"), manifest.bytes()).map_err(|_| Error::Storage)?;
    File::open(directory)
        .and_then(|d| d.sync_all())
        .map_err(|_| Error::Storage)
}

#[cfg(test)]
#[path = "store_tests.rs"]
pub(crate) mod tests;
