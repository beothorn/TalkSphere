//! Linux descriptor-anchored, owner-only durable Services snapshots; separate from Identity storage.
//!
//! An image is stored as content-defined chunks (see `chunking`), each in an owner-only file `c-HASH` named by its
//! SHA-256, plus an index `services.bin` listing them in order with the hash of the whole image. A commit writes and syncs
//! only chunks not already stored, syncs the directory, then installs the index atomically, so an index never names a chunk
//! that is not durable. Chunks the new index no longer names are then removed; leftovers from a crash are removed on the
//! next open. A coordinator image that holds a 4 MiB result therefore rewrites a few kilobytes per phase change instead of
//! the whole image. An index written by an older version (the complete framed image) is still read and replaced by the
//! chunked form on the next commit.
use super::{
    Error,
    contract::Limits,
    persistence::{Persistence, Record},
    record_codec,
};
use rustix::fs::{self, AtFlags, CWD, FlockOperation, Mode, OFlags};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{Read, Write},
    path::{Component, Path},
};

/// The chunks of one image in order: (offset, length, SHA-256).
type ChunkTable = Vec<(usize, usize, [u8; 32])>;
/// A parsed index: (SHA-256, length) of each chunk in order, and the image length.
type Index = (Vec<([u8; 32], u32)>, u64);
/// First bytes of a chunked index.
const INDEX_MAGIC: &[u8; 8] = b"TSSVIDX1";
/// Name prefix of chunk files.
const CHUNK_PREFIX: &str = "c-";

/// Locked protected store. Protection excludes other users, not the same account or root.
pub struct FileStore {
    directory: File,
    _lock: File,
    limits: Limits,
    /// Chunk names the installed index refers to.
    live: BTreeSet<String>,
    /// The last committed image and its chunks as (offset, length, hash), so an unchanged chunk is recognised by comparing
    /// bytes instead of hashing it again.
    previous: Option<(Vec<u8>, ChunkTable)>,
    #[cfg(test)]
    fault: Option<u8>,
}
impl FileStore {
    /// Open an existing directory or explicitly create only the final directory; retain a no-follow directory anchor and exclusive lock.
    /// # Errors
    /// Rejects unsafe paths, insecure ownership/modes, lock contention and unavailable storage.
    pub fn open(path: &Path, limits: Limits, create: bool) -> Result<Self, Error> {
        tracing::trace!("Opening a protected Services store");
        limits.validate()?;
        let directory = directory(path, create)?;
        protected(&directory, true)?;
        let lock = File::from(
            fs::openat(
                &directory,
                "writer.lock",
                OFlags::RDWR
                    | OFlags::CREATE
                    | OFlags::NOFOLLOW
                    | OFlags::CLOEXEC
                    | OFlags::NONBLOCK,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|_| Error::Storage)?,
        );
        protected(&lock, false)?;
        fs::flock(&lock, FlockOperation::NonBlockingLockExclusive).map_err(|_| Error::Denied)?;
        // Uncommitted staging never becomes the current snapshot, including after interrupted writes. `services.pending` is
        // the staging name of earlier versions; chunk staging files are removed with unreferenced chunks below.
        for pending in ["services.pending", "services.bin.pending"] {
            match fs::openat(
                &directory,
                pending,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            ) {
                Ok(fd) => {
                    protected(&File::from(fd), false)?;
                    fs::unlinkat(&directory, pending, AtFlags::empty())
                        .map_err(|_| Error::Storage)?;
                    directory.sync_all().map_err(|_| Error::Unknown)?;
                }
                Err(rustix::io::Errno::NOENT) => {}
                Err(_) => return Err(Error::Storage),
            }
        }
        let mut store = Self {
            directory,
            _lock: lock,
            limits,
            live: BTreeSet::new(),
            previous: None,
            #[cfg(test)]
            fault: None,
        };
        store.live = store.index_chunks()?;
        store.collect(true)?;
        Ok(store)
    }

    // The chunk names the installed index refers to; none for an absent or older full-image index.
    fn index_chunks(&self) -> Result<BTreeSet<String>, Error> {
        let Some(bytes) = self.read_file("services.bin", self.index_maximum()?)? else {
            return Ok(BTreeSet::new());
        };
        if !bytes.starts_with(INDEX_MAGIC) {
            return Ok(BTreeSet::new());
        }
        Ok(parse_index(&bytes)?
            .0
            .iter()
            .map(|(hash, _)| chunk_name(hash))
            .collect())
    }

    // Remove chunk files the installed index does not name, and, at open, interrupted chunk writes.
    fn collect(&self, opening: bool) -> Result<(), Error> {
        tracing::trace!("Removing unreferenced Services image chunks");
        let mut names = Vec::new();
        let dir = fs::Dir::read_from(&self.directory).map_err(|_| Error::Storage)?;
        for entry in dir {
            let entry = entry.map_err(|_| Error::Storage)?;
            let Ok(name) = entry.file_name().to_str() else {
                continue;
            };
            let stale_chunk = name.starts_with(CHUNK_PREFIX)
                && !name.ends_with(".pending")
                && !self.live.contains(name);
            let interrupted =
                opening && name.starts_with(CHUNK_PREFIX) && name.ends_with(".pending");
            if stale_chunk || interrupted {
                names.push(name.to_string());
            }
        }
        for name in &names {
            fs::unlinkat(&self.directory, name.as_str(), AtFlags::empty())
                .map_err(|_| Error::Storage)?;
        }
        Ok(())
    }

    // Read a whole protected file of at most `maximum` bytes; `None` when it does not exist.
    fn read_file(&self, name: &str, maximum: usize) -> Result<Option<Vec<u8>>, Error> {
        let file = match fs::openat(
            &self.directory,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        ) {
            Ok(fd) => File::from(fd),
            Err(rustix::io::Errno::NOENT) => return Ok(None),
            Err(_) => return Err(Error::Storage),
        };
        protected(&file, false)?;
        if file.metadata().map_err(|_| Error::Storage)?.len() > maximum as u64 {
            return Err(Error::Limit);
        }
        let mut bytes = Vec::new();
        file.take(maximum as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Storage)?;
        Ok(Some(bytes))
    }

    // Write `bytes` to `name` through a synced pending file and an atomic rename; the caller syncs the directory.
    fn write_file(&self, name: &str, bytes: &[u8], cuts: (u8, u8, u8)) -> Result<(), Error> {
        let pending = format!("{name}.pending");
        let mut file = File::from(
            fs::openat(
                &self.directory,
                pending.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|_| Error::Storage)?,
        );
        let mut installed = false;
        let result = (|| {
            protected(&file, false)?;
            self.cut(cuts.0)?;
            file.write_all(bytes).map_err(|_| Error::Storage)?;
            self.cut(cuts.1)?;
            file.sync_all().map_err(|_| Error::Storage)?;
            self.cut(cuts.2)?;
            fs::renameat(&self.directory, pending.as_str(), &self.directory, name)
                .map_err(|_| Error::Storage)?;
            installed = true;
            Ok(())
        })();
        if !installed {
            let _ = fs::unlinkat(&self.directory, pending.as_str(), AtFlags::empty());
        }
        result
    }

    // Largest index: one entry per minimum-size chunk of the largest image, plus fixed fields.
    fn index_maximum(&self) -> Result<usize, Error> {
        let image = record_codec::maximum(self.limits)?;
        Ok(image.max(20 + 36 * (image / super::chunking::MINIMUM_BYTES + 1)))
    }
    // Test-only cut points bracket durability; no production configuration selects a fault.
    fn cut(&self, point: u8) -> Result<(), Error> {
        tracing::trace!("Checking Services durable commit progress");
        #[cfg(test)]
        if self.fault == Some(point) {
            return Err(if point >= 4 {
                Error::Unknown
            } else {
                Error::Storage
            });
        }
        let _ = point;
        Ok(())
    }
}
impl Persistence for FileStore {
    // Load a complete bounded current record and synchronize its directory before recovering uncertain state.
    fn load(&mut self) -> Result<Option<Record>, Error> {
        tracing::trace!("Loading a protected durable Services snapshot");
        let Some(index) = self.read_file("services.bin", self.index_maximum()?)? else {
            return Ok(None);
        };
        let bytes = if index.starts_with(INDEX_MAGIC) {
            let (chunks, length) = parse_index(&index)?;
            if length > record_codec::maximum(self.limits)? as u64 {
                return Err(Error::Limit);
            }
            let mut bytes = Vec::with_capacity(length as usize);
            for (hash, size) in &chunks {
                let chunk = self
                    .read_file(&chunk_name(hash), super::chunking::MAXIMUM_BYTES)?
                    .ok_or(Error::Storage)?;
                if chunk.len() != *size as usize
                    || <[u8; 32]>::from(Sha256::digest(&chunk)) != *hash
                {
                    return Err(Error::Invalid);
                }
                bytes.extend_from_slice(&chunk);
            }
            if bytes.len() as u64 != length {
                return Err(Error::Invalid);
            }
            bytes
        } else {
            index
        };
        let record = record_codec::decode(&bytes, self.limits)?;
        self.directory.sync_all().map_err(|_| Error::Unknown)?;
        Ok(Some(record))
    }
    // Acknowledge only after new chunks are synced and named, the index is synced and installed, and the directory synced.
    fn commit(&mut self, record: &Record) -> Result<(), Error> {
        tracing::trace!("Committing a complete protected Services snapshot");
        let bytes = record_codec::encode(record, self.limits)?;
        let mut known = std::collections::HashMap::new();
        if let Some((image, table)) = &self.previous {
            for &(offset, length, hash) in table {
                known
                    .entry(length)
                    .or_insert_with(Vec::new)
                    .push((&image[offset..offset + length], hash));
            }
        }
        let mut chunks = Vec::new();
        let mut table = Vec::new();
        let mut start = 0;
        for length in super::chunking::split(&bytes) {
            let chunk = &bytes[start..start + length];
            let hash = known
                .get(&length)
                .and_then(|candidates| candidates.iter().find(|(old, _)| *old == chunk))
                .map(|(_, hash)| *hash)
                .unwrap_or_else(|| Sha256::digest(chunk).into());
            chunks.push((hash, chunk));
            table.push((start, length, hash));
            start += length;
        }
        let names: BTreeSet<String> = chunks.iter().map(|(hash, _)| chunk_name(hash)).collect();
        let mut written = BTreeSet::new();
        for (hash, chunk) in &chunks {
            let name = chunk_name(hash);
            if self.live.contains(&name) || written.contains(&name) {
                continue;
            }
            self.write_file(&name, chunk, (1, 2, 3))?;
            written.insert(name);
        }
        if !written.is_empty() {
            self.directory.sync_all().map_err(|_| Error::Storage)?;
        }
        let index = encode_index(&chunks, &bytes);
        self.write_file("services.bin", &index, (1, 2, 3))?;
        self.cut(4)?;
        self.directory.sync_all().map_err(|_| Error::Unknown)?;
        self.cut(5)?;
        self.live = names;
        self.previous = Some((bytes.clone(), table));
        // Removing superseded chunks is cleanup: a failure leaves files that the next open removes.
        if self.collect(false).is_err() {
            tracing::warn!(
                "Superseded Services image chunks could not be removed; the next start removes them"
            );
        }
        Ok(())
    }
}

// The file name of a chunk.
fn chunk_name(hash: &[u8; 32]) -> String {
    let mut name = String::from(CHUNK_PREFIX);
    for byte in hash {
        name.push_str(&format!("{byte:02x}"));
    }
    name
}

// The index of an image: magic, chunk count, (hash, length) per chunk and the total length. Every chunk is checked against
// its own hash when loaded, so the whole image needs no second hash.
fn encode_index(chunks: &[([u8; 32], &[u8])], bytes: &[u8]) -> Vec<u8> {
    let mut out = INDEX_MAGIC.to_vec();
    out.extend_from_slice(&(chunks.len() as u32).to_be_bytes());
    for (hash, chunk) in chunks {
        out.extend_from_slice(hash);
        out.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
    }
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out
}

// Parse an index exactly; trailing or missing bytes are invalid.
fn parse_index(bytes: &[u8]) -> Result<Index, Error> {
    let rest = bytes.strip_prefix(INDEX_MAGIC).ok_or(Error::Invalid)?;
    let (count, mut rest) = rest.split_at_checked(4).ok_or(Error::Invalid)?;
    let count = u32::from_be_bytes(count.try_into().map_err(|_| Error::Invalid)?) as usize;
    if rest.len()
        != count
            .checked_mul(36)
            .and_then(|n| n.checked_add(8))
            .ok_or(Error::Invalid)?
    {
        return Err(Error::Invalid);
    }
    let mut chunks = Vec::with_capacity(count);
    for _ in 0..count {
        let (hash, tail) = rest.split_at(32);
        let (length, tail) = tail.split_at(4);
        let length = u32::from_be_bytes(length.try_into().map_err(|_| Error::Invalid)?);
        if length == 0 || length as usize > super::chunking::MAXIMUM_BYTES {
            return Err(Error::Invalid);
        }
        chunks.push((hash.try_into().map_err(|_| Error::Invalid)?, length));
        rest = tail;
    }
    Ok((
        chunks,
        u64::from_be_bytes(rest.try_into().map_err(|_| Error::Invalid)?),
    ))
}
// Walk all path components through retained no-follow descriptors; create only the final component.
fn directory(path: &Path, create: bool) -> Result<File, Error> {
    tracing::trace!("Anchoring a no-follow Services directory path");
    let components: Vec<_> = path.components().collect();
    if components.is_empty() {
        return Err(Error::Invalid);
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dir = File::from(
        fs::openat(
            CWD,
            if path.is_absolute() { "/" } else { "." },
            flags,
            Mode::empty(),
        )
        .map_err(|_| Error::Storage)?,
    );
    for (i, component) in components.iter().enumerate() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(name) => {
                let fd = match fs::openat(&dir, *name, flags, Mode::empty()) {
                    Ok(fd) => fd,
                    Err(rustix::io::Errno::NOENT) if create && i + 1 == components.len() => {
                        match fs::mkdirat(&dir, *name, Mode::RUSR | Mode::WUSR | Mode::XUSR) {
                            Ok(()) => {}
                            Err(rustix::io::Errno::EXIST) => {}
                            Err(_) => return Err(Error::Storage),
                        }
                        dir.sync_all().map_err(|_| Error::Unknown)?;
                        fs::openat(&dir, *name, flags, Mode::empty()).map_err(|_| Error::Storage)?
                    }
                    Err(_) => return Err(Error::Storage),
                };
                dir = File::from(fd);
            }
            _ => return Err(Error::Invalid),
        }
    }
    Ok(dir)
}
// Verify metadata on the opened descriptor, including link count, instead of racing a path stat.
fn protected(file: &File, directory: bool) -> Result<(), Error> {
    tracing::trace!("Validating Services store ownership and permissions");
    let m = fs::fstat(file).map_err(|_| Error::Storage)?;
    let mode = if directory { 0o040700 } else { 0o100600 };
    if m.st_uid != rustix::process::geteuid().as_raw()
        || m.st_mode & 0o177777 != mode
        || (!directory && m.st_nlink != 1)
    {
        return Err(Error::Denied);
    }
    Ok(())
}
#[cfg(test)]
#[path = "tests/linux.rs"]
mod tests;
