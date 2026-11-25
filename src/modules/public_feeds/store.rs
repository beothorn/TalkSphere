//! The publisher's durable feed: immutable signed messages, added atomically, behind a port.
//!
//! Callers: local publication, the read service and composition. The store belongs to one publisher identity and holds only complete messages that passed the
//! same verification a reader applies, so a message that is not durable and valid is never visible to `read` (specification sections 6 and 11). A message
//! ID is bound to its bytes for as long as it is available: re-adding the same bytes is a no-op and different bytes are a `Conflict`. Withdrawal is local policy: no tombstone and no retention promise.
//! Native stores keep one owner-only file per message, written to a temporary file, flushed and renamed, with the directory flushed too, so a crash leaves
//! either no file or a complete one. A file that does not verify when the store is opened is an error and is never repaired or silently dropped.
//! Persistence here is independent of the paid Storage service and of every other feed family.
use super::{
    error::Error,
    message::{Attachment, Content, Message},
    signing,
    terms::Limits,
};
use crate::modules::{
    identity::api::IdentityId,
    messaging::file_io::{create_dir, hex, unhex, write_atomic},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

/// Where the currently available messages come from.
pub trait Feed: Send + Sync {
    /// One consistent snapshot of every available message, taken at a single instant: concurrent publication or withdrawal yields either the state before or after.
    /// # Errors
    /// `Storage` when the feed cannot be read.
    fn snapshot(&self) -> Result<Vec<Arc<Message>>, Error>;
}

/// Largest accepted message file: the profile's largest message plus its framing.
const MAXIMUM_FILE_BYTES: u64 = 16_384 + 256;
const FILE_EXTENSION: &str = "msg";

// Where messages live.
enum Backing {
    Disk(PathBuf),
    Memory { fail_writes: bool },
}

struct Inner {
    index: BTreeMap<[u8; 32], Arc<Message>>,
    backing: Backing,
}

/// The publisher's feed store.
pub struct FeedStore {
    owner: IdentityId,
    limits: Limits,
    maximum_messages: usize,
    state: Mutex<Inner>,
}

impl FeedStore {
    /// A volatile store for tests and simulations. `limits` is what every added message must satisfy and `maximum_messages` bounds the feed's size.
    pub fn volatile(owner: IdentityId, limits: Limits, maximum_messages: usize) -> Self {
        tracing::trace!("Creating a volatile feed store");
        Self::with(
            owner,
            limits,
            maximum_messages,
            BTreeMap::new(),
            Backing::Memory { fail_writes: false },
        )
    }

    /// Open (creating when absent) a native store in `dir`, verifying every message file.
    /// # Errors
    /// `Storage` when the directory cannot be created or a message file is unreadable, oversized, malformed, named for another ID or does not verify for `owner`; `Limit`
    /// when more than `maximum_messages` files exist. Nothing is repaired; leftover temporary files of an interrupted write are removed because they were never visible.
    pub fn open(
        dir: &Path,
        owner: IdentityId,
        limits: Limits,
        maximum_messages: usize,
    ) -> Result<Self, Error> {
        tracing::trace!("Opening the native feed store");
        create_dir(dir).map_err(|_| Error::Storage)?;
        // Files are judged against the profile, not the current offering: tightening an offering later must not make an older message unreadable (reads skip
        // messages the offering no longer permits).
        let index = load(dir, owner, &Limits::profile(), maximum_messages)?;
        Ok(Self::with(
            owner,
            limits,
            maximum_messages,
            index,
            Backing::Disk(dir.to_path_buf()),
        ))
    }

    fn with(
        owner: IdentityId,
        limits: Limits,
        maximum_messages: usize,
        index: BTreeMap<[u8; 32], Arc<Message>>,
        backing: Backing,
    ) -> Self {
        Self {
            owner,
            limits,
            maximum_messages,
            state: Mutex::new(Inner { index, backing }),
        }
    }

    /// The identity whose feed this is.
    pub fn owner(&self) -> IdentityId {
        tracing::trace!("Reading the feed owner");
        self.owner
    }

    /// The limits every message must satisfy.
    pub fn limits(&self) -> Limits {
        tracing::trace!("Reading the feed limits");
        self.limits
    }

    /// Make later writes of a volatile store fail (or succeed again), to test write-failure paths. No effect on native stores.
    pub fn fail_writes(&self, fail: bool) {
        tracing::trace!("Setting feed store write failure injection");
        if let Backing::Memory { fail_writes } = &mut self.lock().backing {
            *fail_writes = fail;
        }
    }

    /// Add a complete signed message durably, after verifying it exactly as a reader would (feed ownership, fields, limits, hash and signature).
    /// Adding bytes identical to an available message is a no-op.
    /// # Errors
    /// `Invalid` or `Limit` when verification fails; `Conflict` when the ID is available with different bytes; `Limit` when the feed is full; `Storage` when the write
    /// fails, in which case the message is not visible.
    pub fn insert(&self, message: Message) -> Result<(), Error> {
        tracing::trace!("Adding a message to the feed");
        signing::verify(&message, self.owner, &self.limits)?;
        let mut state = self.lock();
        let id = message.content.message_id;
        if let Some(existing) = state.index.get(&id) {
            return if **existing == message {
                Ok(())
            } else {
                Err(Error::Conflict)
            };
        }
        if state.index.len() >= self.maximum_messages {
            return Err(Error::Limit);
        }
        match &state.backing {
            Backing::Disk(dir) => write_file(dir, &message)?,
            Backing::Memory { fail_writes: true } => return Err(Error::Storage),
            Backing::Memory { .. } => {}
        }
        state.index.insert(id, Arc::new(message));
        Ok(())
    }

    /// Stop serving a message by local policy. There is no tombstone and no retention promise; a missing ID is a no-op.
    /// # Errors
    /// `Storage` when the file cannot be removed, in which case the message stays available.
    pub fn withdraw(&self, message_id: &[u8; 32]) -> Result<(), Error> {
        tracing::trace!("Withdrawing a message from the feed");
        let mut state = self.lock();
        if !state.index.contains_key(message_id) {
            return Ok(());
        }
        match &state.backing {
            Backing::Disk(dir) => {
                std::fs::remove_file(file_of(dir, message_id)).map_err(|_| Error::Storage)?;
                sync_dir(dir)?;
            }
            Backing::Memory { fail_writes: true } => return Err(Error::Storage),
            Backing::Memory { .. } => {}
        }
        state.index.remove(message_id);
        Ok(())
    }

    /// The available message with this ID, if any.
    pub fn get(&self, message_id: &[u8; 32]) -> Option<Arc<Message>> {
        tracing::trace!("Reading one feed message");
        self.lock().index.get(message_id).cloned()
    }

    /// The number of available messages.
    pub fn len(&self) -> usize {
        tracing::trace!("Counting feed messages");
        self.lock().index.len()
    }

    /// Whether the feed has no messages.
    pub fn is_empty(&self) -> bool {
        tracing::trace!("Checking whether the feed is empty");
        self.lock().index.is_empty()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Feed for FeedStore {
    // A copy of the shared handles under the lock: one instant, whatever happens next.
    fn snapshot(&self) -> Result<Vec<Arc<Message>>, Error> {
        tracing::trace!("Taking a consistent feed snapshot");
        Ok(self.lock().index.values().cloned().collect())
    }
}

// The file holding a message.
fn file_of(dir: &Path, id: &[u8; 32]) -> PathBuf {
    dir.join(format!("{}.{FILE_EXTENSION}", hex(id)))
}

// The file bytes: the canonical length, the canonical bytes, the public key and the signature.
fn encode_file(message: &Message, limits: &Limits) -> Result<Vec<u8>, Error> {
    let canonical = message.content.canonical_bytes(limits)?;
    let mut out = (canonical.len() as u64).to_be_bytes().to_vec();
    out.extend_from_slice(&canonical);
    out.extend_from_slice(&message.publisher_public_key);
    out.extend_from_slice(&message.publisher_signature);
    Ok(out)
}

// Decode a file, recalculating the hash instead of trusting any stored value.
fn decode_file(bytes: &[u8], limits: &Limits) -> Result<Message, Error> {
    let (length, rest) = bytes.split_first_chunk::<8>().ok_or(Error::Storage)?;
    let length = usize::try_from(u64::from_be_bytes(*length)).map_err(|_| Error::Storage)?;
    if rest.len() != length.checked_add(96).ok_or(Error::Storage)? {
        return Err(Error::Storage);
    }
    let (canonical, tail) = rest.split_at(length);
    let content = Content::decode(canonical, limits).map_err(|_| Error::Storage)?;
    let message_hash = signing::message_hash(&content, limits).map_err(|_| Error::Storage)?;
    Ok(Message {
        content,
        publisher_public_key: tail[..32].try_into().map_err(|_| Error::Storage)?,
        publisher_signature: tail[32..].try_into().map_err(|_| Error::Storage)?,
        message_hash,
    })
}

// Write a message file atomically and flush the directory entry.
fn write_file(dir: &Path, message: &Message) -> Result<(), Error> {
    let bytes = encode_file(message, &Limits::profile())?;
    write_atomic(&file_of(dir, &message.content.message_id), &bytes).map_err(|_| Error::Storage)?;
    sync_dir(dir)
}

// Flush a directory so a rename or removal survives a crash.
fn sync_dir(dir: &Path) -> Result<(), Error> {
    std::fs::File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|_| Error::Storage)
}

// Load and verify every message file of a directory.
fn load(
    dir: &Path,
    owner: IdentityId,
    limits: &Limits,
    maximum_messages: usize,
) -> Result<BTreeMap<[u8; 32], Arc<Message>>, Error> {
    let mut index = BTreeMap::new();
    for entry in std::fs::read_dir(dir).map_err(|_| Error::Storage)? {
        let path = entry.map_err(|_| Error::Storage)?.path();
        match path.extension().and_then(|e| e.to_str()) {
            // A temporary file is the debris of a write that never completed.
            Some("tmp") => std::fs::remove_file(&path).map_err(|_| Error::Storage)?,
            Some(FILE_EXTENSION) => {
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or(Error::Storage)?;
                let id: [u8; 32] = unhex(name).ok_or(Error::Storage)?;
                let meta = std::fs::symlink_metadata(&path).map_err(|_| Error::Storage)?;
                if !meta.is_file() || meta.len() > MAXIMUM_FILE_BYTES {
                    return Err(Error::Storage);
                }
                let message =
                    decode_file(&std::fs::read(&path).map_err(|_| Error::Storage)?, limits)?;
                if message.content.message_id != id
                    || signing::verify(&message, owner, limits).is_err()
                {
                    return Err(Error::Storage);
                }
                if index.len() >= maximum_messages {
                    return Err(Error::Limit);
                }
                index.insert(id, Arc::new(message));
            }
            _ => return Err(Error::Storage),
        }
    }
    Ok(index)
}

/// A convenience for tests and tools: an attachment-free text message's content.
pub fn text_content(
    message_id: [u8; 32],
    publisher_id: IdentityId,
    published_at: u64,
    body: &str,
    attachments: Vec<Attachment>,
) -> Content {
    tracing::trace!("Building feed message content");
    Content {
        message_id,
        publisher_id,
        published_at,
        body: body.to_string(),
        attachments,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::messaging::ports::Signer;
    use crate::modules::public_feeds::{
        message::tests::wide,
        signing::{sign, tests::VectorPublisher},
    };

    /// A signed message of the vector publisher with the given ID byte, time and body.
    pub(crate) fn message(id: u8, at: u64, body: &str) -> Message {
        let publisher = VectorPublisher::new();
        let content = text_content([id; 32], publisher.identity(), at, body, vec![]);
        sign(&publisher, content, &wide()).unwrap()
    }

    /// A volatile feed of the vector publisher.
    pub(crate) fn store() -> FeedStore {
        FeedStore::volatile(VectorPublisher::new().identity(), wide(), 16)
    }

    /// A scratch directory unique to one test.
    pub(crate) fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("talksphere-feed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    // PF-03/PF-10: a valid message becomes visible, the same bytes are a no-op, different bytes under the ID are refused and the original stays.
    #[test]
    fn identifiers_are_bound_to_their_bytes() {
        let feed = store();
        let original = message(1, 100, "first");
        assert_eq!(feed.insert(original.clone()), Ok(()));
        assert_eq!(feed.insert(original.clone()), Ok(()));
        assert_eq!(feed.len(), 1);
        let changed = message(1, 100, "changed");
        assert_eq!(feed.insert(changed), Err(Error::Conflict));
        assert_eq!(*feed.get(&[1; 32]).unwrap(), original);
        assert_eq!(feed.snapshot().unwrap().len(), 1);
    }

    // PF-03/PF-04: messages that do not verify for this feed (another publisher, a tampered body, a message above the limits) are never visible.
    #[test]
    fn unverified_messages_are_never_visible() {
        let feed = store();
        let mut tampered = message(2, 100, "x");
        tampered.content.body.push('!');
        assert!(feed.insert(tampered).is_err());
        let stranger = crate::modules::messaging::test_support::TestIdentity::new(9);
        let content = text_content([3; 32], stranger.identity(), 1, "other", vec![]);
        let foreign = sign(&stranger, content, &wide()).unwrap();
        assert_eq!(feed.insert(foreign), Err(Error::Invalid));
        let mut tight = FeedStore::volatile(VectorPublisher::new().identity(), wide(), 16);
        tight.limits.maximum_body_bytes = 3;
        assert_eq!(tight.insert(message(4, 1, "long body")), Err(Error::Limit));
        assert!(feed.is_empty());
        assert!(feed.snapshot().unwrap().is_empty());
    }

    // PF-03: a failing write exposes nothing, and the same message succeeds once writing works again; a full feed refuses more.
    #[test]
    fn a_failed_write_leaves_no_partial_message() {
        let feed = store();
        feed.fail_writes(true);
        assert_eq!(feed.insert(message(1, 1, "a")), Err(Error::Storage));
        assert!(feed.get(&[1; 32]).is_none() && feed.is_empty());
        feed.fail_writes(false);
        assert_eq!(feed.insert(message(1, 1, "a")), Ok(()));
        let small = FeedStore::volatile(VectorPublisher::new().identity(), wide(), 1);
        small.insert(message(1, 1, "a")).unwrap();
        assert_eq!(small.insert(message(2, 2, "b")), Err(Error::Limit));
    }

    // PF-10: withdrawal stops serving the message with no tombstone, and a reader's held copy keeps its original signature and hash.
    #[test]
    fn withdrawal_keeps_verified_copies_valid() {
        let feed = store();
        let kept = message(1, 1, "keep");
        feed.insert(kept.clone()).unwrap();
        feed.withdraw(&[1; 32]).unwrap();
        feed.withdraw(&[1; 32]).unwrap();
        assert!(feed.snapshot().unwrap().is_empty());
        assert_eq!(signing::verify(&kept, feed.owner(), &wide()), Ok(()));
        // A correction is a new message ID, never a change of bytes under the old one; the old ID may even be reused only by the same bytes.
        assert_eq!(feed.insert(kept.clone()), Ok(()));
        feed.fail_writes(true);
        assert_eq!(feed.withdraw(&[1; 32]), Err(Error::Storage));
        assert!(feed.get(&[1; 32]).is_some());
    }

    // PF-13: a native store keeps acknowledged messages with the same immutable bytes across a restart, rejects tampered files and removes interrupted temporaries.
    #[test]
    fn native_messages_survive_a_restart() {
        let dir = scratch("restart");
        let owner = VectorPublisher::new().identity();
        let (a, b) = (message(1, 5, "alpha"), message(2, 6, "beta"));
        {
            let feed = FeedStore::open(&dir, owner, wide(), 16).unwrap();
            feed.insert(a.clone()).unwrap();
            feed.insert(b.clone()).unwrap();
            feed.withdraw(&[2; 32]).unwrap();
        }
        std::fs::write(dir.join(format!("{}.tmp", hex(&[3; 32]))), b"partial").unwrap();
        let feed = FeedStore::open(&dir, owner, wide(), 16).unwrap();
        assert_eq!(feed.len(), 1);
        assert_eq!(*feed.get(&[1; 32]).unwrap(), a);
        assert!(!dir.join(format!("{}.tmp", hex(&[3; 32]))).exists());
        drop(feed);
        // A modified file no longer verifies and is an error, not silently ignored.
        let path = file_of(&dir, &[1; 32]);
        let mut bytes = std::fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(
            FeedStore::open(&dir, owner, wide(), 16).err(),
            Some(Error::Storage)
        );
        // Another publisher's feed, a misnamed file and an unknown file are refused too.
        std::fs::write(&path, encode_file(&a, &wide()).unwrap()).unwrap();
        assert_eq!(
            FeedStore::open(&dir, IdentityId([8; 32]), wide(), 16).err(),
            Some(Error::Storage)
        );
        std::fs::rename(&path, file_of(&dir, &[7; 32])).unwrap();
        assert_eq!(
            FeedStore::open(&dir, owner, wide(), 16).err(),
            Some(Error::Storage)
        );
        std::fs::rename(file_of(&dir, &[7; 32]), &path).unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        assert_eq!(
            FeedStore::open(&dir, owner, wide(), 16).err(),
            Some(Error::Storage)
        );
        std::fs::remove_file(dir.join("notes.txt")).unwrap();
        assert_eq!(
            FeedStore::open(&dir, owner, wide(), 0).err(),
            Some(Error::Limit)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // PF-03: a native write failure (a read-only directory) leaves nothing visible and nothing on disk, and recovers when the directory is writable again.
    #[test]
    fn a_native_write_failure_leaves_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("readonly");
        let owner = VectorPublisher::new().identity();
        let feed = FeedStore::open(&dir, owner, wide(), 16).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let denied = std::fs::File::create(dir.join("probe")).is_err();
        let result = feed.insert(message(1, 1, "a"));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        if denied {
            assert_eq!(result, Err(Error::Storage));
            assert!(feed.is_empty());
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        }
        assert_eq!(feed.insert(message(1, 1, "a")), Ok(()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // The file format refuses a wrong length, truncation and an oversized file.
    #[test]
    fn malformed_files_are_rejected() {
        let good = encode_file(&message(1, 1, "a"), &wide()).unwrap();
        assert!(decode_file(&good, &wide()).is_ok());
        assert!(decode_file(&good[..good.len() - 1], &wide()).is_err());
        assert!(decode_file(&good[..4], &wide()).is_err());
        let mut longer = good.clone();
        longer.push(0);
        assert!(decode_file(&longer, &wide()).is_err());
    }
}
