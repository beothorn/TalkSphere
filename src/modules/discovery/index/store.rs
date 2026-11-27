//! Durable, bounded storage of accepted index placements (CR2SE Discovery section 9).
//!
//! Callers: the indexer, which inserts one accepted batch at its durable commit and reads placements for lookups and retention
//! checks. A batch is written as one owner-only file, atomically, so a crash leaves either every placement of the batch or none
//! (DI-05). Inserting the same batch again is recognized and changes nothing, so a recovered commit is idempotent. Native
//! stores re-read a placement's bytes from disk for a retention check, so lost or damaged bytes are detected instead of being
//! answered from memory. All counts and bytes are bounded, including per requester, per signer and per record key, so one
//! identity cannot fill the store through cheap volume.
use crate::modules::{
    discovery::{
        codec::{Record, RecordId, RecordKey},
        error::Error,
    },
    identity::{api::IdentityId, text},
    messaging::file_io::{create_dir, hex, unhex, unhex_vec, write_atomic},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// A provider-generated random 32-byte placement identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IndexId(pub [u8; 32]);

/// Finite bounds of one store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most placements held until they are reclaimed.
    pub placements: usize,
    /// Most encoded record bytes held.
    pub bytes: u64,
    /// Most placements one requester may hold.
    pub per_requester: usize,
    /// Most placements of records by one signer.
    pub per_signer: usize,
    /// Most placements of records of one supersession key.
    pub per_key: usize,
}

impl Default for Limits {
    /// Finite defaults for one node: 4096 placements and 4 MiB, at most 256 per requester, 64 per signer and 16 per key.
    fn default() -> Self {
        Self {
            placements: 4096,
            bytes: 4 * 1024 * 1024,
            per_requester: 256,
            per_signer: 64,
            per_key: 16,
        }
    }
}

/// One accepted batch: the placements one `index` invocation created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    /// Requester that paid for the batch.
    pub requester: IdentityId,
    /// Provider time of durable acceptance, Unix seconds.
    pub accepted_at: u64,
    /// Offering the batch was accepted under.
    pub offering: String,
    /// Credit issuer of the payment.
    pub issuer: IdentityId,
    /// Exact price charged for the whole batch.
    pub price: u64,
    /// The placements, in submitted-record order.
    pub entries: Vec<Entry>,
}

/// One placement of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The placement identifier.
    pub index_id: IndexId,
    /// The exact retained record.
    pub record: Record,
    /// End of the retention commitment: `min(record.expiresAt, acceptedAt + maximumIndexRetentionSeconds)`.
    pub stored_until: u64,
}

/// What the store knows about one placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// The placement identifier.
    pub index_id: IndexId,
    /// The record ID.
    pub record_id: RecordId,
    /// The retained record.
    pub record: Record,
    /// Requester that owns the placement.
    pub requester: IdentityId,
    /// Durable acceptance time.
    pub accepted_at: u64,
    /// End of the retention commitment.
    pub stored_until: u64,
    // The batch file holding the placement: its first placement's identifier.
    batch: IndexId,
}

// Where batches live.
enum Backing {
    Disk(PathBuf),
    Memory {
        batches: BTreeMap<IndexId, Batch>,
        fail_writes: bool,
    },
}

struct Inner {
    placements: BTreeMap<IndexId, Placement>,
    bytes: u64,
    backing: Backing,
}

/// The placement store.
pub struct Store {
    limits: Limits,
    state: Mutex<Inner>,
}

/// Largest accepted batch file: 64 MiB, far above any batch a finite offering accepts.
const MAXIMUM_BATCH_FILE_BYTES: u64 = 64 * 1024 * 1024;

impl Store {
    /// A volatile store for tests and simulations.
    pub fn volatile(limits: Limits) -> Self {
        tracing::trace!("Creating a volatile Discovery placement store");
        Self::with(
            limits,
            Backing::Memory {
                batches: BTreeMap::new(),
                fail_writes: false,
            },
            BTreeMap::new(),
        )
    }

    /// Open (creating when absent) a native store in `dir`, loading every batch.
    /// # Errors
    /// `Storage` when the directory cannot be created, or a batch file is unreadable, oversized, malformed, holds a record that
    /// does not verify, or exceeds the limits; nothing is repaired or replaced.
    pub fn open(dir: &Path, limits: Limits) -> Result<Self, Error> {
        tracing::trace!("Opening the native Discovery placement store");
        create_dir(dir).map_err(|_| Error::Storage)?;
        let mut placements = BTreeMap::new();
        for entry in std::fs::read_dir(dir).map_err(|_| Error::Storage)? {
            let path = entry.map_err(|_| Error::Storage)?.path();
            match path.extension().and_then(|e| e.to_str()) {
                Some("json") => {}
                // A leftover temporary file is an interrupted write that never became a batch.
                Some("tmp") => {
                    let _ = std::fs::remove_file(&path);
                    continue;
                }
                _ => continue,
            }
            let batch = read_batch(&path)?;
            let first = batch.entries.first().ok_or(Error::Storage)?.index_id;
            if path != batch_path(dir, first) {
                return Err(Error::Storage);
            }
            for placement in placements_of(&batch) {
                if placements.insert(placement.index_id, placement).is_some() {
                    return Err(Error::Storage);
                }
            }
        }
        let store = Self::with(limits, Backing::Disk(dir.to_path_buf()), placements);
        let total = store.lock().placements.len();
        if total > limits.placements {
            return Err(Error::Storage);
        }
        Ok(store)
    }

    // A store over a backing and its loaded placements.
    fn with(limits: Limits, backing: Backing, placements: BTreeMap<IndexId, Placement>) -> Self {
        let bytes = placements
            .values()
            .map(|p| p.record.bytes().len() as u64)
            .sum();
        Self {
            limits,
            state: Mutex::new(Inner {
                placements,
                bytes,
                backing,
            }),
        }
    }

    /// Make the next writes of a volatile store fail (tests only); a native store ignores this.
    pub fn fail_writes(&self, fail: bool) {
        if let Backing::Memory { fail_writes, .. } = &mut self.lock().backing {
            *fail_writes = fail;
        }
    }

    /// Simulate the loss of one placement's retained bytes in a volatile store (tests only); a native store ignores this.
    pub fn lose(&self, index_id: IndexId) {
        let mut inner = self.lock();
        let Some(batch_id) = inner.placements.get(&index_id).map(|p| p.batch) else {
            return;
        };
        if let Backing::Memory { batches, .. } = &mut inner.backing {
            batches.remove(&batch_id);
        }
    }

    /// Check that a batch would fit the limits now, without writing it.
    /// # Errors
    /// `Limit` when the batch would exceed the total, per-requester, per-signer or per-key bounds.
    pub fn admit(&self, requester: IdentityId, records: &[&Record]) -> Result<(), Error> {
        tracing::trace!("Checking Discovery placement limits for a batch");
        let inner = self.lock();
        self.fits(&inner, requester, records)
    }

    /// Durably insert one accepted batch, or recognize it as already inserted.
    /// # Errors
    /// `Invalid` for an empty batch; `Conflict` when one of its identifiers belongs to different placements; `Limit` when it
    /// does not fit; `Storage` when the write fails, in which case nothing changed.
    pub fn insert(&self, batch: &Batch) -> Result<(), Error> {
        tracing::trace!("Durably inserting an accepted Discovery batch");
        let first = batch.entries.first().ok_or(Error::Invalid)?.index_id;
        let mut inner = self.lock();
        let new = placements_of(batch);
        let known = new
            .iter()
            .filter(|p| inner.placements.contains_key(&p.index_id))
            .count();
        if known == new.len()
            && new
                .iter()
                .all(|p| inner.placements.get(&p.index_id) == Some(p))
        {
            return Ok(());
        }
        if known > 0 {
            return Err(Error::Conflict);
        }
        let records: Vec<&Record> = batch.entries.iter().map(|e| &e.record).collect();
        self.fits(&inner, batch.requester, &records)?;
        match &mut inner.backing {
            Backing::Disk(dir) => {
                let bytes = serde_json::to_vec(&batch_value(batch)).map_err(|_| Error::Storage)?;
                write_atomic(&batch_path(dir, first), &bytes).map_err(|_| Error::Storage)?;
            }
            Backing::Memory {
                batches,
                fail_writes,
            } => {
                if *fail_writes {
                    return Err(Error::Storage);
                }
                batches.insert(first, batch.clone());
            }
        }
        for placement in new {
            inner.bytes += placement.record.bytes().len() as u64;
            inner.placements.insert(placement.index_id, placement);
        }
        Ok(())
    }

    /// The placement with this identifier, as loaded or inserted.
    pub fn placement(&self, index_id: IndexId) -> Option<Placement> {
        self.lock().placements.get(&index_id).cloned()
    }

    /// Every placement whose commitment has not ended at `now`.
    pub fn active(&self, now: u64) -> Vec<Placement> {
        self.lock()
            .placements
            .values()
            .filter(|p| p.stored_until > now)
            .cloned()
            .collect()
    }

    /// Re-read the exact retained bytes of one placement from durable storage.
    /// # Errors
    /// `NotAvailable` for an unknown placement; `RecordUnavailable` when the bytes cannot be read or no longer match the
    /// accepted record.
    pub fn retained_bytes(&self, index_id: IndexId) -> Result<Vec<u8>, Error> {
        tracing::trace!("Reading retained Discovery record bytes from storage");
        let inner = self.lock();
        let placement = inner.placements.get(&index_id).ok_or(Error::NotAvailable)?;
        let batch = match &inner.backing {
            Backing::Disk(dir) => read_batch(&batch_path(dir, placement.batch)).ok(),
            Backing::Memory { batches, .. } => batches.get(&placement.batch).cloned(),
        };
        batch
            .and_then(|b| b.entries.into_iter().find(|e| e.index_id == index_id))
            .filter(|e| e.record.id() == placement.record_id)
            .map(|e| e.record.bytes().to_vec())
            .ok_or(Error::RecordUnavailable)
    }

    /// Remove every batch whose placements have all ended at `now`, returning how many placements were removed.
    /// # Errors
    /// `Storage` when a batch file cannot be removed; placements of that batch stay.
    pub fn reclaim(&self, now: u64) -> Result<usize, Error> {
        tracing::trace!("Reclaiming ended Discovery placements");
        let mut inner = self.lock();
        let mut batches: BTreeMap<IndexId, bool> = BTreeMap::new();
        for p in inner.placements.values() {
            let ended = batches.entry(p.batch).or_insert(true);
            *ended &= p.stored_until <= now;
        }
        let mut removed = 0;
        for (batch, _) in batches.into_iter().filter(|(_, ended)| *ended) {
            match &mut inner.backing {
                Backing::Disk(dir) => {
                    std::fs::remove_file(batch_path(dir, batch)).map_err(|_| Error::Storage)?
                }
                Backing::Memory { batches, .. } => {
                    batches.remove(&batch);
                }
            }
            let gone: Vec<IndexId> = inner
                .placements
                .values()
                .filter(|p| p.batch == batch)
                .map(|p| p.index_id)
                .collect();
            for id in gone {
                if let Some(p) = inner.placements.remove(&id) {
                    inner.bytes -= p.record.bytes().len() as u64;
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    // Whether the records fit every bound beside what is already held.
    fn fits(&self, inner: &Inner, requester: IdentityId, records: &[&Record]) -> Result<(), Error> {
        let limits = self.limits;
        let added_bytes: u64 = records.iter().map(|r| r.bytes().len() as u64).sum();
        if inner.placements.len() + records.len() > limits.placements
            || inner.bytes.saturating_add(added_bytes) > limits.bytes
        {
            return Err(Error::Limit);
        }
        let held = |test: &dyn Fn(&Placement) -> bool| {
            inner.placements.values().filter(|p| test(p)).count()
        };
        if held(&|p| p.requester == requester) + records.len() > limits.per_requester {
            return Err(Error::Limit);
        }
        let mut signers: BTreeMap<IdentityId, usize> = BTreeMap::new();
        let mut keys: BTreeMap<RecordKey, usize> = BTreeMap::new();
        for record in records {
            *signers.entry(record.signer()).or_default() += 1;
            *keys.entry(record.key()).or_default() += 1;
        }
        for (signer, count) in signers {
            if held(&|p| p.record.signer() == signer) + count > limits.per_signer {
                return Err(Error::Limit);
            }
        }
        for (key, count) in keys {
            if held(&|p| p.record.key() == key) + count > limits.per_key {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }

    // The state, even after a panic in another thread: every change is applied after its write, so it stays consistent.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

// The placements a batch creates.
fn placements_of(batch: &Batch) -> Vec<Placement> {
    let Some(first) = batch.entries.first().map(|e| e.index_id) else {
        return Vec::new();
    };
    batch
        .entries
        .iter()
        .map(|e| Placement {
            index_id: e.index_id,
            record_id: e.record.id(),
            record: e.record.clone(),
            requester: batch.requester,
            accepted_at: batch.accepted_at,
            stored_until: e.stored_until,
            batch: first,
        })
        .collect()
}

// The file of the batch whose first placement is `first`.
fn batch_path(dir: &Path, first: IndexId) -> PathBuf {
    dir.join(format!("{}.json", hex(&first.0)))
}

// The durable form of a batch.
fn batch_value(batch: &Batch) -> Value {
    json!({
        "version": 1,
        "requester": text::format(batch.requester),
        "acceptedAt": batch.accepted_at,
        "offering": batch.offering,
        "issuer": text::format(batch.issuer),
        "price": batch.price,
        "entries": batch.entries.iter().map(|e| json!({
            "indexId": hex(&e.index_id.0),
            "storedUntil": e.stored_until,
            "record": hex(e.record.bytes()),
        })).collect::<Vec<_>>(),
    })
}

// Read and fully validate one batch file.
fn read_batch(path: &Path) -> Result<Batch, Error> {
    let meta = std::fs::metadata(path).map_err(|_| Error::Storage)?;
    if meta.len() > MAXIMUM_BATCH_FILE_BYTES {
        return Err(Error::Storage);
    }
    let value: Value = serde_json::from_slice(&std::fs::read(path).map_err(|_| Error::Storage)?)
        .map_err(|_| Error::Storage)?;
    parse_batch(&value).ok_or(Error::Storage)
}

// The batch a durable value describes; records are verified again, so a damaged file is refused rather than trusted.
fn parse_batch(value: &Value) -> Option<Batch> {
    if value["version"] != 1 {
        return None;
    }
    let id = |name: &str| text::parse(value[name].as_str()?).ok();
    let entries = value["entries"]
        .as_array()?
        .iter()
        .map(|e| {
            Some(Entry {
                index_id: IndexId(unhex(e["indexId"].as_str()?)?),
                stored_until: e["storedUntil"].as_u64()?,
                record: Record::decode(&unhex_vec(e["record"].as_str()?)?, u16::MAX).ok()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    if entries.is_empty() {
        return None;
    }
    Some(Batch {
        requester: id("requester")?,
        accepted_at: value["acceptedAt"].as_u64()?,
        offering: value["offering"].as_str()?.to_string(),
        issuer: id("issuer")?,
        price: value["price"].as_u64()?,
        entries,
    })
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
