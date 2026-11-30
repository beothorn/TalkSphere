//! The durable journal of accepted File Sharing operations: the exact staged result of each one and how it ended.
//!
//! Callers: the participant. Every operation is a read, so one entry per Services operation key records `Prepared` (the staged
//! result and the token that authorizes its commit), `Committed` (the result, so a lost reply is answered with exactly what
//! was charged) or `Aborted`. Entries are replaced atomically and bounded in number: the oldest finished entry is evicted
//! when full and prepared entries never are. An unreadable entry is refused, never guessed at.
//!
//! A result that can be produced again from immutable data, such as a download from a hosted share, is put with its
//! *source*, the encoded request. A prepared entry still stores its whole result, because a staged read must survive the
//! withdrawal of its share; once committed, the entry file records only the source and the result's SHA-256 instead of up
//! to 4 MiB of piece data, while memory keeps the bytes. After a restart a committed result is regenerated from the source
//! and kept only if it has the recorded hash. When the share was withdrawn or damaged since, the entry still says
//! `Committed` (the operation's outcome is what recovery needs) but holds no result, so nothing can be answered with other
//! bytes.
use crate::modules::{
    file_sharing::error::Error,
    messaging::file_io::{create_dir, hex, unhex, unhex_vec, write_atomic},
    services::contract::OperationKey,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// How one operation stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// The staged result is durable; only this token may commit it.
    Prepared {
        /// The encoded result value.
        result: Vec<u8>,
        /// The commit token.
        token: [u8; 32],
    },
    /// The operation committed once with this result.
    Committed {
        /// The encoded result value.
        result: Vec<u8>,
    },
    /// The coordinator aborted before commitment; nothing was applied.
    Aborted,
}

enum Backing {
    Disk(PathBuf),
    Memory { fail_writes: bool },
}

struct Inner {
    entries: BTreeMap<OperationKey, Entry>,
    /// The request each regenerable result was produced from.
    sources: BTreeMap<OperationKey, Vec<u8>>,
    finished: VecDeque<OperationKey>,
    backing: Backing,
}

/// Produces a result again from the source it was put with.
pub type Regenerate<'a> = &'a dyn Fn(&[u8]) -> Result<Vec<u8>, Error>;

/// The journal.
pub struct Journal {
    limit: usize,
    inner: Mutex<Inner>,
}

impl Journal {
    /// A volatile journal holding at most `limit` entries.
    pub fn volatile(limit: usize) -> Self {
        tracing::trace!("Creating a volatile File Sharing journal");
        Self::with(
            limit,
            Backing::Memory { fail_writes: false },
            BTreeMap::new(),
            BTreeMap::new(),
        )
    }

    /// Open (creating when absent) a native journal in `dir`.
    /// # Errors
    /// `Storage` when the directory cannot be created or an entry file is unreadable or malformed.
    pub fn open(dir: &Path, limit: usize) -> Result<Self, Error> {
        Self::open_with(dir, limit, &|_| Err(Error::Storage))
    }

    /// Open (creating when absent) a native journal in `dir`, regenerating results put with a source through `regenerate`.
    /// # Errors
    /// `Storage` when the directory cannot be created, an entry file is unreadable or malformed, or a regenerated result
    /// does not have its recorded hash.
    pub fn open_with(dir: &Path, limit: usize, regenerate: Regenerate<'_>) -> Result<Self, Error> {
        tracing::trace!("Opening the native File Sharing journal");
        create_dir(dir).map_err(|_| Error::Storage)?;
        let mut entries = BTreeMap::new();
        let mut sources = BTreeMap::new();
        for item in std::fs::read_dir(dir).map_err(|_| Error::Storage)? {
            let path = item.map_err(|_| Error::Storage)?.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.ends_with(".tmp") {
                let _ = std::fs::remove_file(&path);
                continue;
            }
            let Some(key) = name.strip_suffix(".json").and_then(parse_key) else {
                continue;
            };
            let bytes = std::fs::read(&path).map_err(|_| Error::Storage)?;
            let (entry, source) = parse_entry(&bytes, regenerate)?;
            if let Some(source) = source {
                sources.insert(key, source);
            }
            entries.insert(key, entry);
        }
        Ok(Self::with(
            limit,
            Backing::Disk(dir.to_path_buf()),
            entries,
            sources,
        ))
    }

    // A journal over loaded entries.
    fn with(
        limit: usize,
        backing: Backing,
        entries: BTreeMap<OperationKey, Entry>,
        sources: BTreeMap<OperationKey, Vec<u8>>,
    ) -> Self {
        let finished = entries
            .iter()
            .filter(|(_, e)| !matches!(e, Entry::Prepared { .. }))
            .map(|(k, _)| *k)
            .collect();
        Self {
            limit,
            inner: Mutex::new(Inner {
                entries,
                sources,
                finished,
                backing,
            }),
        }
    }

    /// Make the next writes of a volatile journal fail (tests only).
    pub fn fail_writes(&self, fail: bool) {
        if let Backing::Memory { fail_writes } = &mut self.lock().backing {
            *fail_writes = fail;
        }
    }

    /// The entry of `key`.
    pub fn get(&self, key: OperationKey) -> Option<Entry> {
        self.lock().entries.get(&key).cloned()
    }

    /// Durably replace the entry of `key`, evicting the oldest finished entry when full.
    /// # Errors
    /// `Limit` when full of prepared entries; `Storage` when the write fails, in which case nothing changed.
    pub fn put(&self, key: OperationKey, entry: Entry) -> Result<(), Error> {
        self.put_from(key, entry, None)
    }

    /// Like [`Journal::put`], recording that the entry's result can be regenerated from `source`. A later put of the same
    /// key without a source keeps the earlier one.
    /// # Errors
    /// As for [`Journal::put`].
    pub fn put_from(
        &self,
        key: OperationKey,
        entry: Entry,
        source: Option<&[u8]>,
    ) -> Result<(), Error> {
        tracing::trace!("Journaling a File Sharing operation");
        let mut inner = self.lock();
        if !inner.entries.contains_key(&key) && inner.entries.len() >= self.limit {
            let Some(oldest) = inner.finished.pop_front() else {
                return Err(Error::Limit);
            };
            if let Backing::Disk(dir) = &inner.backing {
                std::fs::remove_file(path_of(dir, oldest)).map_err(|_| Error::Storage)?;
            }
            inner.entries.remove(&oldest);
            inner.sources.remove(&oldest);
        }
        let source = source
            .map(<[u8]>::to_vec)
            .or_else(|| inner.sources.get(&key).cloned());
        match &inner.backing {
            Backing::Disk(dir) => write_atomic(
                &path_of(dir, key),
                &encode_entry(&entry, source.as_deref())?,
            )
            .map_err(|_| Error::Storage)?,
            Backing::Memory { fail_writes } if *fail_writes => return Err(Error::Storage),
            Backing::Memory { .. } => {}
        }
        if !matches!(entry, Entry::Prepared { .. }) && !inner.finished.contains(&key) {
            inner.finished.push_back(key);
        }
        inner.entries.insert(key, entry);
        if let Some(source) = source {
            inner.sources.insert(key, source);
        }
        Ok(())
    }

    /// Every prepared operation with its token.
    pub fn prepared(&self) -> Vec<(OperationKey, [u8; 32])> {
        self.lock()
            .entries
            .iter()
            .filter_map(|(k, e)| match e {
                Entry::Prepared { token, .. } => Some((*k, *token)),
                _ => None,
            })
            .collect()
    }

    // The state, even after a panic elsewhere: changes are applied only after their write.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

// The file of one operation key.
fn path_of(dir: &Path, key: OperationKey) -> PathBuf {
    dir.join(format!(
        "{}-{}-{:08x}.json",
        hex(&key.requester.0),
        hex(&key.connection),
        key.stream
    ))
}

// The key a file name encodes.
fn parse_key(name: &str) -> Option<OperationKey> {
    let mut parts = name.split('-');
    let requester = unhex(parts.next()?)?;
    let connection = unhex(parts.next()?)?;
    let stream = u32::from_str_radix(parts.next()?, 16).ok()?;
    parts.next().is_none().then_some(OperationKey {
        requester: crate::modules::identity::api::IdentityId(requester),
        connection,
        stream,
    })
}

// The durable form of an entry: the result itself, or its source and hash when it can be regenerated.
fn encode_entry(entry: &Entry, source: Option<&[u8]>) -> Result<Vec<u8>, Error> {
    // A committed result with a source is recorded by its hash; any other result follows the JSON header as raw bytes, so a
    // 4 MiB result is written once as 4 MiB.
    let (mut value, raw): (Value, Option<&[u8]>) = match entry {
        Entry::Prepared { result, token } => (
            json!({"state": "prepared", "token": hex(token), "raw": true}),
            Some(result),
        ),
        Entry::Committed { result } => match source {
            Some(_) => (
                json!({"state": "committed", "hash": hex(&digest(result)?)}),
                None,
            ),
            None => (json!({"state": "committed", "raw": true}), Some(result)),
        },
        Entry::Aborted => (json!({"state": "aborted"}), None),
    };
    if let Some(source) = source {
        value["source"] = hex(source).into();
    }
    let header = value.to_string().into_bytes();
    let Some(raw) = raw else {
        return Ok(header);
    };
    let mut out = RAW_MAGIC.to_vec();
    out.extend_from_slice(&(header.len() as u32).to_be_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(raw);
    Ok(out)
}

/// First bytes of an entry whose whole result follows its JSON header as raw bytes.
const RAW_MAGIC: &[u8; 5] = b"TSFJ\x01";

// The entry a durable form describes, with its source when it has one; a regenerated result must have the recorded hash.
fn parse_entry(
    bytes: &[u8],
    regenerate: Regenerate<'_>,
) -> Result<(Entry, Option<Vec<u8>>), Error> {
    let (header, raw) = match bytes.strip_prefix(RAW_MAGIC) {
        Some(rest) => {
            let (length, rest) = rest.split_at_checked(4).ok_or(Error::Storage)?;
            let length =
                u32::from_be_bytes(length.try_into().map_err(|_| Error::Storage)?) as usize;
            let (header, raw) = rest.split_at_checked(length).ok_or(Error::Storage)?;
            (header, Some(raw))
        }
        None => (bytes, None),
    };
    let value: Value = serde_json::from_slice(header).map_err(|_| Error::Storage)?;
    let source = match value.get("source") {
        Some(source) => Some(source.as_str().and_then(unhex_vec).ok_or(Error::Storage)?),
        None => None,
    };
    let result = || -> Result<Vec<u8>, Error> {
        if value.get("raw") == Some(&Value::Bool(true)) {
            return raw.map(<[u8]>::to_vec).ok_or(Error::Storage);
        }
        if let Some(text) = value.get("result") {
            return text.as_str().and_then(unhex_vec).ok_or(Error::Storage);
        }
        let expected: [u8; 32] = value["hash"]
            .as_str()
            .and_then(unhex)
            .ok_or(Error::Storage)?;
        let source = source.as_deref().ok_or(Error::Storage)?;
        match regenerate(source) {
            Ok(result) if digest(&result)? == expected => Ok(result),
            _ => {
                tracing::warn!(
                    "A committed File Sharing result can no longer be produced from its share; only its outcome is kept"
                );
                Ok(Vec::new())
            }
        }
    };
    let entry = match value["state"].as_str() {
        Some("prepared") => Entry::Prepared {
            result: result()?,
            token: value["token"]
                .as_str()
                .and_then(unhex)
                .ok_or(Error::Storage)?,
        },
        Some("committed") => Entry::Committed { result: result()? },
        Some("aborted") => Entry::Aborted,
        _ => return Err(Error::Storage),
    };
    Ok((entry, source))
}

// The SHA-256 of a result.
fn digest(result: &[u8]) -> Result<[u8; 32], Error> {
    crate::modules::cryptography::primitives::hash::sha256(result, result.len())
        .map_err(|_| Error::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::identity::api::IdentityId;

    // An operation key from one byte.
    fn key(n: u8) -> OperationKey {
        OperationKey {
            requester: IdentityId([n; 32]),
            connection: [n; 32],
            stream: u32::from(n) + 1,
        }
    }

    // A prepared entry.
    fn prepared() -> Entry {
        Entry::Prepared {
            result: vec![1, 2, 3],
            token: [7; 32],
        }
    }

    // Every entry kind survives reopening, temporary files are discarded and damaged entries refused.
    #[test]
    fn entries_persist_across_reopen() {
        let dir =
            std::env::temp_dir().join(format!("talksphere-files-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let journal = Journal::open(&dir, 8).unwrap();
        journal.put(key(1), prepared()).unwrap();
        journal
            .put(key(2), Entry::Committed { result: vec![9] })
            .unwrap();
        journal.put(key(3), Entry::Aborted).unwrap();
        std::fs::write(dir.join("x.tmp"), b"partial").unwrap();
        drop(journal);
        let reopened = Journal::open(&dir, 8).unwrap();
        assert_eq!(reopened.get(key(1)), Some(prepared()));
        assert_eq!(
            reopened.get(key(2)),
            Some(Entry::Committed { result: vec![9] })
        );
        assert_eq!(reopened.prepared(), vec![(key(1), [7; 32])]);
        assert!(!dir.join("x.tmp").exists());
        std::fs::write(path_of(&dir, key(4)), b"{}").unwrap();
        assert_eq!(Journal::open(&dir, 8).err(), Some(Error::Storage));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A committed result put with its source is stored as the source and a hash and regenerated after reopening; when the
    // bytes differ or cannot be produced, only the committed outcome is kept. Prepared entries keep their whole result.
    #[test]
    fn sourced_results_are_regenerated_and_checked() {
        let dir = std::env::temp_dir().join(format!(
            "talksphere-files-journal-src-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let result = vec![5u8; 100_000];
        let journal = Journal::open(&dir, 8).unwrap();
        let entry = Entry::Prepared {
            result: result.clone(),
            token: [7; 32],
        };
        journal
            .put_from(key(1), entry.clone(), Some(b"request"))
            .unwrap();
        journal
            .put(
                key(1),
                Entry::Committed {
                    result: result.clone(),
                },
            )
            .unwrap();
        let on_disk = std::fs::read(path_of(&dir, key(1))).unwrap();
        assert!(
            on_disk.len() < 300,
            "the entry stores a reference, not the result"
        );
        drop(journal);
        let same = |source: &[u8]| {
            assert_eq!(source, b"request");
            Ok(vec![5u8; 100_000])
        };
        let reopened = Journal::open_with(&dir, 8, &same).unwrap();
        assert_eq!(reopened.get(key(1)), Some(Entry::Committed { result }));
        drop(reopened);
        // Different bytes, or none (a withdrawn share), keep only the outcome.
        let other = |_: &[u8]| Ok(vec![6u8; 100_000]);
        let empty = Some(Entry::Committed { result: vec![] });
        assert_eq!(
            Journal::open_with(&dir, 8, &other).unwrap().get(key(1)),
            empty
        );
        assert_eq!(Journal::open(&dir, 8).unwrap().get(key(1)), empty);
        // A prepared entry keeps its whole result, so it never depends on the share.
        let journal = Journal::open(&dir, 8).unwrap();
        journal
            .put_from(key(2), entry.clone(), Some(b"request"))
            .unwrap();
        drop(journal);
        assert_eq!(Journal::open(&dir, 8).unwrap().get(key(2)), Some(entry));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The oldest finished entry is evicted when full, prepared entries never, and a failed write changes nothing.
    #[test]
    fn the_journal_is_bounded_and_atomic() {
        let journal = Journal::volatile(2);
        journal.put(key(1), Entry::Aborted).unwrap();
        journal.put(key(2), prepared()).unwrap();
        journal.put(key(3), prepared()).unwrap();
        assert_eq!(journal.get(key(1)), None);
        assert_eq!(journal.put(key(4), Entry::Aborted), Err(Error::Limit));
        journal.fail_writes(true);
        assert_eq!(journal.put(key(2), Entry::Aborted), Err(Error::Storage));
        assert!(matches!(journal.get(key(2)), Some(Entry::Prepared { .. })));
    }
}
