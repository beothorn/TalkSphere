//! The durable journal of accepted Discovery operations: the exact effect each one will make and how it ended.
//!
//! Callers: the participant. One entry per Services operation key records `Prepared` (the effect and the token that
//! authorizes its commit), `Committed` (the decision time an index batch was accepted at, so a lost reply is answered from the
//! original result) or `Aborted`. Entries are replaced atomically and bounded in number: the oldest finished entry is evicted
//! when full and prepared entries never are. An unreadable entry is refused, never guessed at.
use crate::modules::{
    discovery::{error::Error, index::store::IndexId},
    messaging::file_io::{create_dir, hex, unhex, unhex_vec, write_atomic},
    services::contract::OperationKey,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// The state change of one accepted operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// A lookup or listing: nothing changes. The staged result (Services value encoding) is kept so a lost reply after a
    /// restart is answered with exactly the result that was charged.
    Query {
        /// The encoded result value.
        result: Vec<u8>,
    },
    /// Retain a validated batch under placement identifiers fixed at preparation.
    Index {
        /// One identifier per record.
        ids: Vec<IndexId>,
        /// The exact encoded records, in submitted order.
        records: Vec<Vec<u8>>,
        /// The agreed price.
        price: u64,
    },
}

impl Effect {
    /// The durable encoding.
    pub fn encode(&self) -> Vec<u8> {
        let value = match self {
            Self::Query { result } => json!({"kind": "query", "result": hex(result)}),
            Self::Index {
                ids,
                records,
                price,
            } => json!({
                "kind": "index",
                "ids": ids.iter().map(|id| hex(&id.0)).collect::<Vec<_>>(),
                "records": records.iter().map(|r| hex(r)).collect::<Vec<_>>(),
                "price": price,
            }),
        };
        value.to_string().into_bytes()
    }

    /// Decode a durable encoding.
    /// # Errors
    /// `Storage` for anything that is not exactly an encoded effect.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let value: Value = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
        parse_effect(&value).ok_or(Error::Storage)
    }
}

// The effect a durable value describes.
fn parse_effect(value: &Value) -> Option<Effect> {
    match value["kind"].as_str()? {
        "query" => Some(Effect::Query {
            result: unhex_vec(value["result"].as_str()?)?,
        }),
        "index" => {
            let list = |name: &str| {
                value[name]
                    .as_array()
                    .map(|items| items.iter().map(|i| i.as_str()).collect::<Option<Vec<_>>>())
            };
            let ids = list("ids")??
                .into_iter()
                .map(|t| unhex(t).map(IndexId))
                .collect::<Option<Vec<_>>>()?;
            let records = list("records")??
                .into_iter()
                .map(unhex_vec)
                .collect::<Option<Vec<_>>>()?;
            if ids.len() != records.len() || ids.is_empty() {
                return None;
            }
            Some(Effect::Index {
                ids,
                records,
                price: value["price"].as_u64()?,
            })
        }
        _ => None,
    }
}

/// How one operation stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// The exact effect is durably prepared; only this token may commit it.
    Prepared {
        /// The effect.
        effect: Effect,
        /// The commit token.
        token: [u8; 32],
    },
    /// The effect was applied once at this decision time (zero for a query).
    Committed {
        /// The effect.
        effect: Effect,
        /// The decision time.
        at: u64,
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
        tracing::trace!("Creating a volatile Discovery journal");
        Self::with(
            limit,
            Backing::Memory { fail_writes: false },
            BTreeMap::new(),
        )
    }

    /// Open (creating when absent) a native journal in `dir`.
    /// # Errors
    /// `Storage` when the directory cannot be created or an entry file is unreadable or malformed.
    pub fn open(dir: &Path, limit: usize) -> Result<Self, Error> {
        tracing::trace!("Opening the native Discovery journal");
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
            .filter(|(_, e)| !matches!(e, Entry::Prepared { .. }))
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
    /// `Limit` when full of prepared entries; `Storage` when the write fails, in which case nothing changed.
    pub fn put(&self, key: OperationKey, entry: Entry) -> Result<(), Error> {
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
        if !matches!(entry, Entry::Prepared { .. }) && !inner.finished.contains(&key) {
            inner.finished.push_back(key);
        }
        inner.entries.insert(key, entry);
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

// The durable form of an entry.
fn encode_entry(entry: &Entry) -> Vec<u8> {
    let effect_hex = |e: &Effect| hex(&e.encode());
    let value = match entry {
        Entry::Prepared { effect, token } => {
            json!({"state": "prepared", "effect": effect_hex(effect), "token": hex(token)})
        }
        Entry::Committed { effect, at } => {
            json!({"state": "committed", "effect": effect_hex(effect), "at": at})
        }
        Entry::Aborted => json!({"state": "aborted"}),
    };
    value.to_string().into_bytes()
}

// The entry a durable form describes.
fn parse_entry(bytes: &[u8]) -> Result<Entry, Error> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
    let effect = || {
        value["effect"]
            .as_str()
            .and_then(unhex_vec)
            .ok_or(Error::Storage)
            .and_then(|b| Effect::decode(&b))
    };
    match value["state"].as_str() {
        Some("prepared") => Ok(Entry::Prepared {
            effect: effect()?,
            token: value["token"]
                .as_str()
                .and_then(unhex)
                .ok_or(Error::Storage)?,
        }),
        Some("committed") => Ok(Entry::Committed {
            effect: effect()?,
            at: value["at"].as_u64().ok_or(Error::Storage)?,
        }),
        Some("aborted") => Ok(Entry::Aborted),
        _ => Err(Error::Storage),
    }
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

    // An index effect.
    fn effect() -> Effect {
        Effect::Index {
            ids: vec![IndexId([1; 32])],
            records: vec![vec![1, 2, 3]],
            price: 5,
        }
    }

    // Every entry kind survives reopening a native journal, and a leftover temporary file is discarded.
    #[test]
    fn entries_persist_across_reopen() {
        let dir = std::env::temp_dir().join(format!(
            "talksphere-discovery-journal-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let journal = Journal::open(&dir, 8).unwrap();
        journal
            .put(
                key(1),
                Entry::Prepared {
                    effect: effect(),
                    token: [7; 32],
                },
            )
            .unwrap();
        journal
            .put(
                key(2),
                Entry::Committed {
                    effect: Effect::Query { result: vec![9] },
                    at: 0,
                },
            )
            .unwrap();
        journal.put(key(3), Entry::Aborted).unwrap();
        std::fs::write(dir.join("x.tmp"), b"partial").unwrap();
        drop(journal);
        let reopened = Journal::open(&dir, 8).unwrap();
        assert_eq!(
            reopened.get(key(1)),
            Some(Entry::Prepared {
                effect: effect(),
                token: [7; 32]
            })
        );
        assert_eq!(reopened.get(key(3)), Some(Entry::Aborted));
        assert_eq!(reopened.prepared(), vec![(key(1), [7; 32])]);
        assert!(!dir.join("x.tmp").exists());
        std::fs::write(path_of(&dir, key(4)), b"{}").unwrap();
        assert_eq!(Journal::open(&dir, 8).err(), Some(Error::Storage));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The journal evicts the oldest finished entry when full, never a prepared one, and a failed write changes nothing.
    #[test]
    fn the_journal_is_bounded_and_atomic() {
        let journal = Journal::volatile(2);
        journal.put(key(1), Entry::Aborted).unwrap();
        journal
            .put(
                key(2),
                Entry::Prepared {
                    effect: effect(),
                    token: [1; 32],
                },
            )
            .unwrap();
        journal
            .put(
                key(3),
                Entry::Prepared {
                    effect: effect(),
                    token: [2; 32],
                },
            )
            .unwrap();
        assert_eq!(journal.get(key(1)), None);
        assert_eq!(journal.put(key(4), Entry::Aborted), Err(Error::Limit));
        journal.fail_writes(true);
        assert_eq!(journal.put(key(2), Entry::Aborted), Err(Error::Storage));
        assert!(matches!(journal.get(key(2)), Some(Entry::Prepared { .. })));
    }

    // Effects round trip and malformed encodings are refused.
    #[test]
    fn effects_round_trip() {
        for e in [effect(), Effect::Query { result: vec![] }] {
            assert_eq!(Effect::decode(&e.encode()), Ok(e));
        }
        assert_eq!(
            Effect::decode(b"{\"kind\":\"index\",\"ids\":[],\"records\":[],\"price\":1}"),
            Err(Error::Storage)
        );
        assert_eq!(Effect::decode(b"nope"), Err(Error::Storage));
    }
}
