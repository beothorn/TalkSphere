//! Session-owned blobs: large local values moved in bounded chunks (CR2SE Node API "Values and blobs").
//!
//! Callers: the blob operations, value translation (inputs read finished blobs, large outputs become new ones) and the
//! session, which drops the store when it ends. Every blob is a file in the session's own owner-only directory, named by a
//! random opaque handle that is never a path the client chose. Writes are sequential from zero, 1 to 65536 bytes each, and
//! never pass the declared length; a refused write changes nothing. Finishing at the exact length makes a blob immutable,
//! and only finished blobs can be read or used. A blob used by a running invocation is pinned and cannot be closed. The
//! declared length is reserved against the session's and the node's quotas when the blob is created and released when it
//! closes. Dropping the store deletes every file and releases everything.
use super::{
    error::{ApiError, Code},
    limits::{Limits, MAXIMUM_CHUNK_BYTES},
};
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// Blob bytes reserved by every session of a node together.
#[derive(Default)]
pub struct NodeQuota(AtomicU64);

impl NodeQuota {
    /// Bytes reserved now.
    pub fn used(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    // Reserve `bytes` when the total stays within `limit`.
    fn reserve(&self, bytes: u64, limit: u64) -> bool {
        self.0
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |used| {
                used.checked_add(bytes).filter(|total| *total <= limit)
            })
            .is_ok()
    }

    // Give `bytes` back.
    fn release(&self, bytes: u64) {
        self.0.fetch_sub(bytes, Ordering::SeqCst);
    }
}

struct Blob {
    declared: u64,
    written: u64,
    finished: bool,
    pins: usize,
}

/// The blobs of one session.
pub struct Blobs {
    dir: PathBuf,
    limits: Limits,
    node: Arc<NodeQuota>,
    reserved: u64,
    entries: HashMap<String, Blob>,
}

impl Blobs {
    /// A store whose files live in the new directory `dir`, under `limits` and the node-wide `node` quota.
    /// # Errors
    /// `internal_error` when the directory cannot be created.
    pub fn new(dir: &Path, limits: Limits, node: Arc<NodeQuota>) -> Result<Self, ApiError> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|_| ApiError::new(Code::InternalError, "blob storage is unavailable"))?;
        Ok(Self {
            dir: dir.to_path_buf(),
            limits,
            node,
            reserved: 0,
            entries: HashMap::new(),
        })
    }

    /// Create an empty blob that will hold exactly `length` bytes, reserving them.
    /// # Errors
    /// `resource_limit` when the length, the blob count or a quota would be exceeded.
    pub fn create(&mut self, length: u64) -> Result<String, ApiError> {
        let full = ApiError::new(Code::ResourceLimit, "the blob quota is exhausted");
        if length > self.limits.maximum_blob_bytes || self.entries.len() >= self.limits.blobs {
            return Err(full);
        }
        let session = self
            .reserved
            .checked_add(length)
            .filter(|t| *t <= self.limits.session_blob_bytes);
        let Some(session) = session else {
            return Err(full);
        };
        if !self.node.reserve(length, self.limits.node_blob_bytes) {
            return Err(full);
        }
        let handle = random_handle();
        let created = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.path(&handle));
        if created.is_err() {
            self.node.release(length);
            return Err(ApiError::new(
                Code::InternalError,
                "blob storage is unavailable",
            ));
        }
        self.reserved = session;
        self.entries.insert(
            handle.clone(),
            Blob {
                declared: length,
                written: 0,
                finished: false,
                pins: 0,
            },
        );
        Ok(handle)
    }

    /// Append `data` at `offset`, which must be where the last write ended; returns the bytes written.
    /// # Errors
    /// `invalid_handle` for an unknown blob; `invalid_request` for a finished blob, a gap or overlap, an empty or oversized
    /// chunk or bytes beyond the declared length; nothing changes then.
    pub fn write(&mut self, handle: &str, offset: u64, data: &[u8]) -> Result<u32, ApiError> {
        let path = self.path(handle);
        let blob = self.entry(handle)?;
        let refused = |message| Err(ApiError::invalid(message));
        if blob.finished {
            return refused("the blob is finished");
        }
        if data.is_empty() || data.len() > MAXIMUM_CHUNK_BYTES {
            return refused("a chunk must hold 1 to 65536 bytes");
        }
        if offset != blob.written {
            return refused("writes must continue where the last one ended");
        }
        if blob.written + data.len() as u64 > blob.declared {
            return refused("the write passes the declared length");
        }
        let appended = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(data));
        if appended.is_err() {
            // A partial append would desynchronize the length; restore the file to what was accepted before.
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .and_then(|f| f.set_len(blob.written));
            return Err(ApiError::new(
                Code::InternalError,
                "blob storage is unavailable",
            ));
        }
        blob.written += data.len() as u64;
        Ok(data.len() as u32)
    }

    /// Make a fully written blob immutable and return its length.
    /// # Errors
    /// `invalid_handle` for an unknown blob; `invalid_request` before the declared length is written.
    pub fn finish(&mut self, handle: &str) -> Result<u64, ApiError> {
        let blob = self.entry(handle)?;
        if blob.written != blob.declared {
            return Err(ApiError::invalid("the blob is not complete"));
        }
        blob.finished = true;
        Ok(blob.declared)
    }

    /// Up to `length` bytes of a finished blob from `offset`, and whether they reach its end.
    /// # Errors
    /// `invalid_handle`; `invalid_request` for an unfinished blob, a length outside 1 to 65536 or an offset past the end.
    pub fn read(
        &mut self,
        handle: &str,
        offset: u64,
        length: u32,
    ) -> Result<(Vec<u8>, bool), ApiError> {
        let path = self.path(handle);
        let blob = self.finished(handle)?;
        if length == 0 || length as usize > MAXIMUM_CHUNK_BYTES {
            return Err(ApiError::invalid("a read must ask for 1 to 65536 bytes"));
        }
        if offset > blob.declared {
            return Err(ApiError::invalid("the offset is past the end"));
        }
        let count = u64::from(length).min(blob.declared - offset);
        let mut data = vec![0; count as usize];
        std::fs::File::open(&path)
            .and_then(|mut file| {
                file.seek(SeekFrom::Start(offset))?;
                file.read_exact(&mut data)
            })
            .map_err(|_| ApiError::new(Code::InternalError, "blob storage is unavailable"))?;
        Ok((data, offset + count == blob.declared))
    }

    /// Close a blob, deleting it and releasing its reservation.
    /// # Errors
    /// `invalid_handle`; `conflict` while an invocation uses it.
    pub fn close(&mut self, handle: &str) -> Result<(), ApiError> {
        if self.entry(handle)?.pins > 0 {
            return Err(ApiError::new(
                Code::Conflict,
                "the blob is in use by an invocation",
            ));
        }
        let blob = self.entries.remove(handle).ok_or(invalid_handle())?;
        let _ = std::fs::remove_file(self.path(handle));
        self.reserved -= blob.declared;
        self.node.release(blob.declared);
        Ok(())
    }

    /// Pin a finished blob for an invocation and return its whole content.
    /// # Errors
    /// `invalid_handle`; `invalid_request` for an unfinished blob.
    pub fn pin(&mut self, handle: &str) -> Result<Vec<u8>, ApiError> {
        let path = self.path(handle);
        self.finished(handle)?;
        let content = std::fs::read(&path)
            .map_err(|_| ApiError::new(Code::InternalError, "blob storage is unavailable"))?;
        if let Some(blob) = self.entries.get_mut(handle) {
            blob.pins += 1;
        }
        Ok(content)
    }

    /// Release one pin of `handle`; an unknown handle is ignored.
    pub fn unpin(&mut self, handle: &str) {
        if let Some(blob) = self.entries.get_mut(handle) {
            blob.pins = blob.pins.saturating_sub(1);
        }
    }

    /// Store `content` as a new finished read-only blob, as for a large result.
    /// # Errors
    /// `resource_limit` when a quota would be exceeded.
    pub fn publish(&mut self, content: &[u8]) -> Result<String, ApiError> {
        let handle = self.create(content.len() as u64)?;
        std::fs::write(self.path(&handle), content).map_err(|_| {
            let _ = self.close(&handle);
            ApiError::new(Code::InternalError, "blob storage is unavailable")
        })?;
        if let Some(blob) = self.entries.get_mut(&handle) {
            blob.written = blob.declared;
            blob.finished = true;
        }
        Ok(handle)
    }

    /// Bytes this session has reserved.
    pub fn reserved(&self) -> u64 {
        self.reserved
    }

    // The entry of a handle this session owns.
    fn entry(&mut self, handle: &str) -> Result<&mut Blob, ApiError> {
        self.entries.get_mut(handle).ok_or(invalid_handle())
    }

    // The entry of a finished blob.
    fn finished(&mut self, handle: &str) -> Result<&mut Blob, ApiError> {
        let blob = self.entry(handle)?;
        if !blob.finished {
            return Err(ApiError::invalid("the blob is not finished"));
        }
        Ok(blob)
    }

    // The file of a handle; handles are lowercase hex made here, so they never name another path.
    fn path(&self, handle: &str) -> PathBuf {
        let safe = handle.len() == 32
            && handle
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
        self.dir.join(if safe { handle } else { "invalid" })
    }
}

impl Drop for Blobs {
    // Delete every file and release every reservation when the session ends.
    fn drop(&mut self) {
        self.node.release(self.reserved);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// The error of a handle this session does not own.
fn invalid_handle() -> ApiError {
    ApiError::new(
        Code::InvalidHandle,
        "the handle is not valid in this session",
    )
}

// A fresh opaque handle: 16 random bytes in lowercase hex.
fn random_handle() -> String {
    let mut bytes = [0u8; 16];
    // Without randomness the handle would be guessable; fail closed by using a value no file can collide with.
    if getrandom::fill(&mut bytes).is_err() {
        return "unavailable".into();
    }
    crate::modules::messaging::file_io::hex(&bytes)
}

#[cfg(test)]
#[path = "blobs_tests.rs"]
pub(crate) mod tests;
