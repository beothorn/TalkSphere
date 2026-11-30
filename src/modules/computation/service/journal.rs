//! The durable journal of accepted computations: whether each one started, its staged completion record and how it ended.
//!
//! Callers: the provider. One entry per Services operation key, written atomically before the state it describes is acted
//! on. `Started` is written immediately before the worker starts, so a crash during a computation leaves a durable trace
//! and the computation is never run again (CR2SE Computation CO-09). `Prepared` holds the encoded completion record and the
//! token that commits it, `Committed` the record charged for, so a lost reply is answered with exactly that record, and
//! `Aborted` an attempt that ended without a charge. The journal is bounded in number: the oldest finished entry is
//! evicted when full, while started and prepared entries never are. An unreadable entry is refused, never guessed at.
use crate::modules::{
    computation::error::Error,
    messaging::file_io::{create_dir, hex, unhex, unhex_vec, write_atomic},
    services::contract::OperationKey,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// How one accepted computation stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// The worker was (or was about to be) started; no completion was recorded yet.
    Started,
    /// The completion record is staged; only this token commits it.
    Prepared {
        /// The encoded completion record.
        record: Vec<u8>,
        /// The commit token.
        token: [u8; 32],
    },
    /// The computation committed once with this record.
    Committed {
        /// The encoded completion record.
        record: Vec<u8>,
    },
    /// The attempt ended without a charge.
    Aborted,
}

impl Entry {
    // Whether the entry may be evicted to make room.
    fn finished(&self) -> bool {
        matches!(self, Self::Committed { .. } | Self::Aborted)
    }
}

enum Backing {
    Disk(PathBuf),
    Memory { fail_writes: bool },
}

struct Inner {
    entries: BTreeMap<OperationKey, Entry>,
    finished: VecDeque<OperationKey>,
    backing: Backing,
}

/// The journal.
pub struct Journal {
    limit: usize,
    inner: Mutex<Inner>,
}

impl Journal {
    /// A volatile journal holding at most `limit` entries.
    pub fn volatile(limit: usize) -> Self {
        tracing::trace!("Creating a volatile Computation journal");
        Self::with(
            limit,
            Backing::Memory { fail_writes: false },
            BTreeMap::new(),
        )
    }

    /// Open (creating when absent) a native journal in `dir`, holding at most `limit` entries.
    /// # Errors
    /// `Storage` when the directory cannot be created or an entry file is unreadable or malformed.
    pub fn open(dir: &Path, limit: usize) -> Result<Self, Error> {
        tracing::trace!("Opening the native Computation journal");
        create_dir(dir).map_err(|_| Error::Storage)?;
        let mut entries = BTreeMap::new();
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
            entries.insert(key, parse_entry(&bytes)?);
        }
        Ok(Self::with(limit, Backing::Disk(dir.to_path_buf()), entries))
    }

    // A journal over loaded entries.
    fn with(limit: usize, backing: Backing, entries: BTreeMap<OperationKey, Entry>) -> Self {
        let finished = entries
            .iter()
            .filter(|(_, e)| e.finished())
            .map(|(k, _)| *k)
            .collect();
        Self {
            limit,
            inner: Mutex::new(Inner {
                entries,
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
    /// `Limit` when full of unfinished entries; `Storage` when the write fails, in which case nothing changed.
    pub fn put(&self, key: OperationKey, entry: Entry) -> Result<(), Error> {
        tracing::trace!("Journaling a Computation operation");
        let mut inner = self.lock();
        if !inner.entries.contains_key(&key) && inner.entries.len() >= self.limit {
            let Some(oldest) = inner.finished.pop_front() else {
                return Err(Error::Limit);
            };
            if let Backing::Disk(dir) = &inner.backing {
                std::fs::remove_file(path_of(dir, oldest)).map_err(|_| Error::Storage)?;
            }
            inner.entries.remove(&oldest);
        }
        match &inner.backing {
            Backing::Disk(dir) => write_atomic(&path_of(dir, key), &encode_entry(&entry))
                .map_err(|_| Error::Storage)?,
            Backing::Memory { fail_writes } if *fail_writes => return Err(Error::Storage),
            Backing::Memory { .. } => {}
        }
        if entry.finished() && !inner.finished.contains(&key) {
            inner.finished.push_back(key);
        }
        inner.entries.insert(key, entry);
        Ok(())
    }

    /// Durably replace the entry of `key` with `entry` only while it is still `expected`, returning whether it was replaced.
    /// # Errors
    /// `Storage` when the write fails, in which case nothing changed.
    pub fn replace(
        &self,
        key: OperationKey,
        expected: &Entry,
        entry: Entry,
    ) -> Result<bool, Error> {
        tracing::trace!("Moving a Computation operation to its next state");
        let mut inner = self.lock();
        if inner.entries.get(&key) != Some(expected) {
            return Ok(false);
        }
        match &inner.backing {
            Backing::Disk(dir) => write_atomic(&path_of(dir, key), &encode_entry(&entry))
                .map_err(|_| Error::Storage)?,
            Backing::Memory { fail_writes } if *fail_writes => return Err(Error::Storage),
            Backing::Memory { .. } => {}
        }
        if entry.finished() && !inner.finished.contains(&key) {
            inner.finished.push_back(key);
        }
        inner.entries.insert(key, entry);
        Ok(true)
    }

    /// Every operation that started but never recorded a completion: after a restart these are failed without a charge.
    pub fn started(&self) -> Vec<OperationKey> {
        self.lock()
            .entries
            .iter()
            .filter(|(_, e)| **e == Entry::Started)
            .map(|(k, _)| *k)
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

// The durable JSON form of an entry; records are hex, so they never need escaping.
fn encode_entry(entry: &Entry) -> Vec<u8> {
    match entry {
        Entry::Started => json!({"state": "started"}),
        Entry::Prepared { record, token } => {
            json!({"state": "prepared", "record": hex(record), "token": hex(token)})
        }
        Entry::Committed { record } => json!({"state": "committed", "record": hex(record)}),
        Entry::Aborted => json!({"state": "aborted"}),
    }
    .to_string()
    .into_bytes()
}

// The entry a durable form describes.
fn parse_entry(bytes: &[u8]) -> Result<Entry, Error> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
    let record = || {
        value["record"]
            .as_str()
            .and_then(unhex_vec)
            .ok_or(Error::Storage)
    };
    Ok(match value["state"].as_str() {
        Some("started") => Entry::Started,
        Some("prepared") => Entry::Prepared {
            record: record()?,
            token: value["token"]
                .as_str()
                .and_then(unhex)
                .ok_or(Error::Storage)?,
        },
        Some("committed") => Entry::Committed { record: record()? },
        Some("aborted") => Entry::Aborted,
        _ => return Err(Error::Storage),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::identity::api::IdentityId;

    // An operation key from one byte.
    pub(crate) fn key(n: u8) -> OperationKey {
        OperationKey {
            requester: IdentityId([n; 32]),
            connection: [n; 32],
            stream: u32::from(n),
        }
    }

    // Every entry survives a reopen; temporary files and foreign names are ignored, a malformed entry is refused.
    #[test]
    fn entries_survive_a_reopen() {
        let dir =
            std::env::temp_dir().join(format!("talksphere-compute-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let journal = Journal::open(&dir, 8).unwrap();
        let entries = [
            Entry::Started,
            Entry::Prepared {
                record: vec![1, 2],
                token: [7; 32],
            },
            Entry::Committed { record: vec![3] },
            Entry::Aborted,
        ];
        for (n, entry) in entries.iter().enumerate() {
            journal.put(key(n as u8), entry.clone()).unwrap();
        }
        std::fs::write(dir.join("x.json.tmp"), b"junk").unwrap();
        std::fs::write(dir.join("notes.txt"), b"junk").unwrap();
        let reopened = Journal::open(&dir, 8).unwrap();
        for (n, entry) in entries.iter().enumerate() {
            assert_eq!(reopened.get(key(n as u8)).as_ref(), Some(entry));
        }
        assert_eq!(reopened.started(), vec![key(0)]);
        assert!(!dir.join("x.json.tmp").exists());
        std::fs::write(path_of(&dir, key(9)), b"{\"state\":\"maybe\"}").unwrap();
        assert!(matches!(Journal::open(&dir, 8), Err(Error::Storage)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // When full, the oldest finished entry is evicted; a journal full of unfinished entries refuses more, and a failed
    // write changes nothing.
    #[test]
    fn the_journal_is_bounded() {
        let journal = Journal::volatile(2);
        journal.put(key(1), Entry::Aborted).unwrap();
        journal.put(key(2), Entry::Started).unwrap();
        journal.put(key(3), Entry::Started).unwrap();
        assert_eq!(journal.get(key(1)), None);
        assert_eq!(journal.put(key(4), Entry::Started), Err(Error::Limit));
        assert_eq!(
            journal.replace(key(2), &Entry::Aborted, Entry::Started),
            Ok(false)
        );
        assert_eq!(
            journal.replace(key(2), &Entry::Started, Entry::Aborted),
            Ok(true)
        );
        journal.fail_writes(true);
        assert_eq!(journal.put(key(2), Entry::Started), Err(Error::Storage));
        assert_eq!(
            journal.replace(key(2), &Entry::Aborted, Entry::Started),
            Err(Error::Storage)
        );
        assert_eq!(journal.get(key(2)), Some(Entry::Aborted));
    }
}
