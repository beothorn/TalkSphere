//! Protection of the content a server hosts for others (Messaging placements and hosted publications) as sealed replica
//! items kept at contributing clients.
//!
//! Callers: the maintenance loop runs [`sync`] after each pass; recovery after local loss reads the same [`Index`]. Each
//! active placement is encoded with its store's backup encoding, split into parts that each fit one sealed Storage object of
//! the wanted terms, and every part becomes one replica item. The index entry naming the parts is written **before** any part
//! is added to the book, so a crash leaves at worst an entry whose missing parts the next pass adds again; a part is never in
//! the book without an entry. A placement that ends (removed, expired, recovered or gone) loses its entry and its parts; its
//! copies at clients then lapse at their own expiry. A renewed placement is protected again under new parts before the old
//! parts are removed. A placement whose record the store no longer has at all, while its entry is unexpired, was **lost**, not
//! ended: its entry is kept and [`restore`] rebuilds it from the local sealed parts or, when those are missing or damaged,
//! from a holder's copy, before the store accepts any newer state for it. Dependencies: the replica book and sealer, and the
//! family stores' public backup encodings.
use super::{
    book::{Book, BookError, Item},
    sealer::{OVERHEAD, Sealer},
};
use crate::{
    composition::node::control::protocol::{hex, unhex},
    modules::{cryptography::primitives::hash::sha256, hosted_publications, messaging},
};
use serde_json::{Value, json};
use std::{
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Most placements the index protects; bounded below the book's item limit.
pub const MAXIMUM_ENTRIES: usize = 512;
/// Most parts one placement may need.
pub const MAXIMUM_PARTS: usize = 16;
/// Largest accepted index file.
const MAXIMUM_FILE_BYTES: u64 = 4 * 1_048_576;
const INDEX_FILE: &str = "protected.json";

/// The family store a protected placement comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// A Messaging placement (a pending message).
    Messaging,
    /// A hosted publication placement.
    Hosted,
}

impl Source {
    /// Stable name used in the index file and in output.
    pub fn name(self) -> &'static str {
        tracing::trace!("Naming a protected placement source");
        match self {
            Self::Messaging => "messaging",
            Self::Hosted => "hostedPublications",
        }
    }
    // Parse a stored name.
    fn parse(name: &str) -> Option<Self> {
        tracing::trace!("Parsing a protected placement source");
        match name {
            "messaging" => Some(Self::Messaging),
            "hostedPublications" => Some(Self::Hosted),
            _ => None,
        }
    }
}

/// One protected placement and the replica items holding its backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Where the placement lives.
    pub source: Source,
    /// The placement identifier in that store.
    pub placement: [u8; 32],
    /// Replica item identifiers of the backup's parts, in order.
    pub parts: Vec<[u8; 16]>,
    /// Length of the whole backup in bytes.
    pub size: u64,
    /// SHA-256 of the whole backup, checked after reassembly.
    pub hash: [u8; 32],
    /// The placement's expiry when it was protected; a change (a renewal) protects it again.
    pub expires_at: u64,
}

/// Why the index failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexError {
    /// The file is unreadable, oversized or malformed.
    Corrupt,
    /// The file could not be written.
    Write,
    /// The index already protects the most placements.
    Full,
}

/// The durable, owner-only index of protected placements, replaced atomically.
pub struct Index {
    path: PathBuf,
    entries: Mutex<Vec<Entry>>,
}

impl Index {
    /// Open the index in the replicas directory `dir` (which must exist), empty when the file is absent.
    /// # Errors
    /// `Corrupt` for an unreadable, oversized or malformed file.
    pub fn open(dir: &Path) -> Result<Self, IndexError> {
        tracing::trace!("Opening the protected placement index");
        let path = dir.join(INDEX_FILE);
        let entries = match std::fs::metadata(&path) {
            Ok(meta) if meta.len() > MAXIMUM_FILE_BYTES => return Err(IndexError::Corrupt),
            Ok(_) => parse(&std::fs::read(&path).map_err(|_| IndexError::Corrupt)?)
                .ok_or(IndexError::Corrupt)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Err(IndexError::Corrupt),
        };
        Ok(Self {
            path,
            entries: Mutex::new(entries),
        })
    }

    /// Every entry, in insertion order.
    pub fn entries(&self) -> Vec<Entry> {
        tracing::trace!("Listing protected placements");
        self.lock().clone()
    }

    /// The entry of one placement.
    pub fn get(&self, source: Source, placement: [u8; 32]) -> Option<Entry> {
        tracing::trace!("Reading one protected placement");
        self.lock()
            .iter()
            .find(|e| e.source == source && e.placement == placement)
            .cloned()
    }

    /// Record or replace the entry of one placement durably.
    /// # Errors
    /// `Full` or `Write`; memory is unchanged on failure.
    pub fn put(&self, entry: Entry) -> Result<(), IndexError> {
        tracing::trace!("Recording a protected placement");
        let mut entries = self.lock();
        let mut next = entries.clone();
        next.retain(|e| !(e.source == entry.source && e.placement == entry.placement));
        if next.len() >= MAXIMUM_ENTRIES {
            return Err(IndexError::Full);
        }
        next.push(entry);
        self.persist(&next)?;
        *entries = next;
        Ok(())
    }

    /// Forget one placement durably; forgetting an absent one does nothing.
    /// # Errors
    /// `Write`; memory is unchanged on failure.
    pub fn remove(&self, source: Source, placement: [u8; 32]) -> Result<(), IndexError> {
        tracing::trace!("Forgetting a protected placement");
        let mut entries = self.lock();
        let mut next = entries.clone();
        next.retain(|e| !(e.source == source && e.placement == placement));
        if next.len() == entries.len() {
            return Ok(());
        }
        self.persist(&next)?;
        *entries = next;
        Ok(())
    }

    // The entries, recovering from a poisoned lock because every change is persisted before memory changes.
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    // Write the whole index to a private temporary file, sync it and rename it over the old one.
    fn persist(&self, entries: &[Entry]) -> Result<(), IndexError> {
        tracing::trace!("Persisting the protected placement index");
        let document = json!({
            "version": 1,
            "entries": entries.iter().map(|e| json!({
                "source": e.source.name(), "placement": hex(&e.placement),
                "parts": e.parts.iter().map(|p| hex(p)).collect::<Vec<_>>(),
                "size": e.size, "hash": hex(&e.hash), "expiresAt": e.expires_at,
            })).collect::<Vec<_>>(),
        });
        let temporary = self.path.with_extension("tmp");
        let written = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary)
            .and_then(|mut file| {
                file.write_all(document.to_string().as_bytes())?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&temporary, &self.path));
        written.map_err(|_| IndexError::Write)
    }
}

// Parse the index strictly; any deviation is corruption.
fn parse(bytes: &[u8]) -> Option<Vec<Entry>> {
    tracing::trace!("Parsing the protected placement index");
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value["version"].as_u64() != Some(1) {
        return None;
    }
    let mut entries = Vec::new();
    for entry in value["entries"].as_array()? {
        let fixed = |name: &str| -> Option<Vec<u8>> { unhex(entry[name].as_str()?) };
        let parts = entry["parts"]
            .as_array()?
            .iter()
            .map(|p| unhex(p.as_str()?)?.try_into().ok())
            .collect::<Option<Vec<[u8; 16]>>>()?;
        if parts.is_empty() || parts.len() > MAXIMUM_PARTS {
            return None;
        }
        entries.push(Entry {
            source: Source::parse(entry["source"].as_str()?)?,
            placement: fixed("placement")?.try_into().ok()?,
            parts,
            size: entry["size"].as_u64()?,
            hash: fixed("hash")?.try_into().ok()?,
            expires_at: entry["expiresAt"].as_u64()?,
        });
    }
    (entries.len() <= MAXIMUM_ENTRIES).then_some(entries)
}

/// One placement that should be protected now: still active and holding its content.
pub struct Active {
    /// Its store.
    pub source: Source,
    /// Its identifier.
    pub placement: [u8; 32],
    /// Its current expiry.
    pub expires_at: u64,
}

/// The placements of the node's stores that should be protected at Unix time `now`: pending, unexpired Messaging placements
/// (undelivered messages) and pending, unexpired hosted publications.
pub fn active(
    messaging: Option<&messaging::store::Store>,
    hosted: Option<&hosted_publications::store::Store>,
    now: u64,
) -> Vec<Active> {
    tracing::trace!("Listing the hosted placements that need protection");
    let mut active = Vec::new();
    if let Some(store) = messaging {
        for record in store.records() {
            if record.state == messaging::state::State::Pending && record.expires_at > now {
                active.push(Active {
                    source: Source::Messaging,
                    placement: record.id.0,
                    expires_at: record.expires_at,
                });
            }
        }
    }
    if let Some(store) = hosted {
        for record in store.records() {
            if record.state == hosted_publications::placement::State::Pending
                && record.expires_at > now
            {
                active.push(Active {
                    source: Source::Hosted,
                    placement: record.id.0,
                    expires_at: record.expires_at,
                });
            }
        }
    }
    active
}

/// What one protection pass changed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Synced {
    /// Placements newly protected (or protected again after a renewal).
    pub protected: usize,
    /// Placements whose protection ended.
    pub released: usize,
    /// Placements that could not be protected this pass (book or index full, a write failure); retried next pass.
    pub deferred: usize,
}

/// The stores a protection pass reads backups from.
pub struct Stores<'a> {
    /// The Messaging provider store, if the node provides Messaging.
    pub messaging: Option<&'a messaging::store::Store>,
    /// The host store, if the node hosts publications.
    pub hosted: Option<&'a hosted_publications::store::Store>,
}

impl Stores<'_> {
    // Whether the store holds any record of the placement, in any state.
    fn has_record(&self, source: Source, placement: [u8; 32]) -> bool {
        tracing::trace!("Checking whether a store knows a placement");
        match source {
            Source::Messaging => self
                .messaging
                .is_some_and(|s| s.record(messaging::ids::PlacementId(placement)).is_some()),
            Source::Hosted => self.hosted.is_some_and(|s| {
                s.record(hosted_publications::ids::PlacementId(placement))
                    .is_some()
            }),
        }
    }

    // The backup bytes of one placement, or `None` when the store no longer holds its content.
    fn backup(&self, source: Source, placement: [u8; 32]) -> Option<Vec<u8>> {
        tracing::trace!("Reading the backup of a hosted placement");
        match source {
            Source::Messaging => self
                .messaging?
                .get(messaging::ids::PlacementId(placement))
                .ok()
                .flatten()
                .map(|p| messaging::store::encode_backup(&p)),
            Source::Hosted => self
                .hosted?
                .get(hosted_publications::ids::PlacementId(placement))
                .ok()
                .flatten()
                .map(|p| hosted_publications::store::encode_backup(&p)),
        }
    }
}

/// Bring the protection up to date at Unix time `now`: protect every active placement not yet (or no longer exactly)
/// protected, add any part a crash left out, and release placements that ended. `maximum_object_bytes` is the wanted
/// terms' object bound; each part's sealed size stays within it and within the finite profile.
pub fn sync(
    index: &Index,
    book: &Book,
    sealer: &Sealer,
    stores: &Stores<'_>,
    maximum_object_bytes: u64,
    now: u64,
) -> Synced {
    tracing::trace!("Bringing hosted placement protection up to date");
    let mut synced = Synced::default();
    let part_bytes = usize::try_from(maximum_object_bytes)
        .unwrap_or(usize::MAX)
        .min(crate::composition::node::config::MAXIMUM_OBJECT_BYTES as usize)
        .saturating_sub(OVERHEAD);
    let active = active(stores.messaging, stores.hosted, now);
    for entry in index.entries() {
        let still = active
            .iter()
            .any(|a| a.source == entry.source && a.placement == entry.placement);
        // A placement the store has no record of while its entry is unexpired was lost, not ended: keep it for restore.
        let lost = !stores.has_record(entry.source, entry.placement) && entry.expires_at > now;
        if !still && !lost {
            if release(index, book, &entry).is_ok() {
                synced.released += 1;
            }
            continue;
        }
        // Parts a crash left out of the book are added again from the current placement, when it is unchanged.
        if still
            && entry.parts.iter().any(|id| book.get(*id).is_none())
            && complete(book, sealer, stores, &entry, part_bytes, now).is_err()
        {
            synced.deferred += 1;
        }
    }
    for placement in active {
        let current = index.get(placement.source, placement.placement);
        if current
            .as_ref()
            .is_some_and(|e| e.expires_at == placement.expires_at)
        {
            continue;
        }
        match protect(index, book, sealer, stores, &placement, part_bytes, now) {
            Ok(()) => {
                synced.protected += 1;
                // A renewed placement's older backup is released only after the new one is recorded.
                if let Some(old) = current {
                    for id in &old.parts {
                        let _ = book.remove(*id);
                    }
                }
            }
            Err(()) => synced.deferred += 1,
        }
    }
    if synced.deferred > 0 {
        tracing::warn!(
            deferred = synced.deferred,
            "Some hosted placements could not be protected; the next maintenance pass retries them"
        );
    }
    synced
}

// Protect one placement: record the entry with fresh part identifiers first, then add each sealed part.
fn protect(
    index: &Index,
    book: &Book,
    sealer: &Sealer,
    stores: &Stores<'_>,
    placement: &Active,
    part_bytes: usize,
    now: u64,
) -> Result<(), ()> {
    tracing::trace!("Protecting one hosted placement");
    let backup = stores
        .backup(placement.source, placement.placement)
        .ok_or(())?;
    if part_bytes == 0 {
        return Err(());
    }
    let count = backup.len().div_ceil(part_bytes).max(1);
    if count > MAXIMUM_PARTS {
        return Err(());
    }
    let mut parts = Vec::with_capacity(count);
    for _ in 0..count {
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).map_err(|_| ())?;
        parts.push(id);
    }
    let entry = Entry {
        source: placement.source,
        placement: placement.placement,
        parts,
        size: backup.len() as u64,
        hash: sha256(&backup, backup.len()).map_err(|_| ())?,
        expires_at: placement.expires_at,
    };
    index.put(entry.clone()).map_err(|_| ())?;
    add_parts(book, sealer, &entry, &backup, part_bytes, now)
}

// Add the parts of an entry that the book lacks, from the current backup when it still matches the entry.
fn complete(
    book: &Book,
    sealer: &Sealer,
    stores: &Stores<'_>,
    entry: &Entry,
    part_bytes: usize,
    now: u64,
) -> Result<(), ()> {
    tracing::trace!("Adding the missing parts of a protected placement");
    let backup = stores.backup(entry.source, entry.placement).ok_or(())?;
    if sha256(&backup, backup.len()).map_err(|_| ())? != entry.hash {
        return Err(());
    }
    add_parts(book, sealer, entry, &backup, part_bytes, now)
}

// Seal and add every part the book does not hold yet.
fn add_parts(
    book: &Book,
    sealer: &Sealer,
    entry: &Entry,
    backup: &[u8],
    part_bytes: usize,
    now: u64,
) -> Result<(), ()> {
    tracing::trace!("Adding sealed backup parts to the replica book");
    for (id, part) in entry.parts.iter().zip(backup.chunks(part_bytes)) {
        if book.get(*id).is_some() {
            continue;
        }
        let sealed = sealer.seal(part, id).map_err(|_| ())?;
        let item = Item {
            id: *id,
            size: part.len() as u64,
            sealed_size: sealed.len() as u64,
            plaintext_hash: sha256(part, part.len()).map_err(|_| ())?,
            created_at: now,
            replicas: Vec::new(),
            failed: Vec::new(),
        };
        match book.add(item, &sealed) {
            Ok(()) | Err(BookError::Unknown) => {}
            Err(_) => return Err(()),
        }
    }
    Ok(())
}

// End the protection of one placement: forget the entry, then remove its parts.
fn release(index: &Index, book: &Book, entry: &Entry) -> Result<(), ()> {
    tracing::trace!("Releasing the protection of an ended placement");
    index
        .remove(entry.source, entry.placement)
        .map_err(|_| ())?;
    for id in &entry.parts {
        let _ = book.remove(*id);
    }
    Ok(())
}

/// What one restore pass did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Restored {
    /// Placements put back into their store.
    pub restored: usize,
    /// Lost placements that could not be rebuilt this pass (a part unavailable or damaged); retried next pass.
    pub unavailable: usize,
}

/// Rebuild every lost placement (an unexpired entry whose store has no record of it) at Unix time `now`. Each part comes
/// from the local sealed bytes when they open and match the part's hash, and otherwise from `fetch(item)`, which returns a
/// holder's sealed copy (a paid retrieval). The reassembled backup must match the entry's size and SHA-256 and decode under
/// the store's own rules; the placement is inserted only while its store still has no record of it, so newer local state
/// is never replaced, and an expired placement is never brought back. Nothing is charged or released by the restore itself.
pub fn restore(
    index: &Index,
    book: &Book,
    sealer: &Sealer,
    stores: &Stores<'_>,
    fetch: &dyn Fn(&Item) -> Option<Vec<u8>>,
    now: u64,
) -> Restored {
    tracing::trace!("Restoring lost hosted placements from their protection");
    let mut result = Restored::default();
    for entry in index.entries() {
        if entry.expires_at <= now || stores.has_record(entry.source, entry.placement) {
            continue;
        }
        let rebuilt = reassemble(book, sealer, &entry, fetch)
            .and_then(|backup| insert(stores, &entry, &backup, now));
        match rebuilt {
            Some(()) => result.restored += 1,
            None => result.unavailable += 1,
        }
    }
    if result.restored > 0 {
        tracing::info!(
            restored = result.restored,
            "Restored lost hosted placements from their replicas"
        );
    }
    if result.unavailable > 0 {
        tracing::warn!(
            unavailable = result.unavailable,
            "Some lost hosted placements could not be rebuilt yet; the next maintenance pass retries them"
        );
    }
    result
}

// Reassemble an entry's backup from its parts and check it against the entry.
fn reassemble(
    book: &Book,
    sealer: &Sealer,
    entry: &Entry,
    fetch: &dyn Fn(&Item) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    tracing::trace!("Reassembling a protected backup");
    let mut backup = Vec::with_capacity(usize::try_from(entry.size).ok()?);
    for id in &entry.parts {
        let item = book.get(*id)?;
        let open = |sealed: Vec<u8>| -> Option<Vec<u8>> {
            let part = sealer.open(&sealed, id).ok()?;
            let matches = part.len() as u64 == item.size
                && sha256(&part, part.len()).ok()? == item.plaintext_hash;
            matches.then(|| part.to_vec())
        };
        let part = book
            .sealed(*id)
            .ok()
            .and_then(open)
            .or_else(|| fetch(&item).and_then(open))?;
        backup.extend_from_slice(&part);
    }
    let matches =
        backup.len() as u64 == entry.size && sha256(&backup, backup.len()).ok()? == entry.hash;
    matches.then_some(backup)
}

// Decode and insert a reassembled backup into its store, refusing expired or mismatched placements.
fn insert(stores: &Stores<'_>, entry: &Entry, backup: &[u8], now: u64) -> Option<()> {
    tracing::trace!("Putting a restored placement back into its store");
    match entry.source {
        Source::Messaging => {
            let placement = messaging::store::decode_backup(backup)?;
            let usable =
                placement.record.id.0 == entry.placement && placement.record.expires_at > now;
            usable.then_some(())?;
            stores.messaging?.insert(&placement).ok()
        }
        Source::Hosted => {
            let placement = hosted_publications::store::decode_backup(backup)?;
            let usable =
                placement.record.id.0 == entry.placement && placement.record.expires_at > now;
            usable.then_some(())?;
            stores.hosted?.insert(&placement, now).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{
        identity::api::IdentityId,
        messaging::{
            ids::{MessageId, PayloadHash, PlacementId, Signature},
            metadata::Metadata,
            placement::{Placement, Record},
            state::{Encoding, State},
            store::{Limits, Store},
        },
    };

    // A fresh private directory holding the index and the data key.
    fn dir() -> PathBuf {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let path = std::env::temp_dir().join(format!("ts-protect-{}", u64::from_le_bytes(nonce)));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    // A pending message placement with a real payload hash, expiring at `expires_at`.
    fn message(id: u8, size: usize, expires_at: u64) -> Placement {
        let payload = vec![id; size];
        Placement {
            record: Record {
                id: PlacementId([id; 32]),
                metadata: Metadata {
                    message_id: MessageId([id; 32]),
                    sender_id: IdentityId([1; 32]),
                    recipient_id: IdentityId([2; 32]),
                    sender_created_at: 5,
                    encoding: Encoding::Opaque,
                    payload_size: size as u64,
                    payload_hash: PayloadHash(sha256(&payload, size).unwrap()),
                },
                sender_public_key: [7; 32],
                sender_signature: Signature([8; 64]),
                accepted_at: 10,
                expires_at,
                state: State::Pending,
                payments: 17,
                recovery_price: 0,
                receipt: None,
                removal: None,
            },
            payload,
        }
    }

    // Everything one protection pass needs, over a volatile Messaging store.
    struct World {
        dir: PathBuf,
        index: Index,
        book: Book,
        sealer: Sealer,
        store: Store,
    }

    fn world() -> World {
        let dir = dir();
        World {
            index: Index::open(&dir).unwrap(),
            book: Book::volatile(),
            sealer: Sealer::open_or_create(&dir.join("replica.key")).unwrap(),
            store: Store::volatile(Limits {
                placements: 8,
                payload_bytes: 100_000,
            }),
            dir,
        }
    }

    impl World {
        fn sync(&self, maximum: u64, now: u64) -> Synced {
            let stores = Stores {
                messaging: Some(&self.store),
                hosted: None,
            };
            sync(&self.index, &self.book, &self.sealer, &stores, maximum, now)
        }
    }

    // A small placement becomes one sealed part within the wanted object bound; the entry survives a reopen.
    #[test]
    fn a_small_placement_is_protected_as_one_part() {
        let w = world();
        w.store.insert(&message(1, 20, 1000)).unwrap();
        assert_eq!(
            w.sync(1024, 100),
            Synced {
                protected: 1,
                released: 0,
                deferred: 0
            }
        );
        let entries = w.index.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].parts.len(), 1);
        let item = w.book.get(entries[0].parts[0]).unwrap();
        assert!(item.sealed_size <= 1024);
        assert_eq!(item.size, entries[0].size);
        // Nothing changes on the next pass, and the entry is durable.
        assert_eq!(w.sync(1024, 101), Synced::default());
        assert_eq!(Index::open(&w.dir).unwrap().entries(), entries);
    }

    // A full-size payload is split into ordered parts that each fit the bound; reassembled, they are the exact backup.
    #[test]
    fn a_large_placement_is_split_into_bounded_parts() {
        let w = world();
        w.store.insert(&message(2, 16384, 1000)).unwrap();
        assert_eq!(w.sync(4096, 100).protected, 1);
        let entry = w.index.entries().remove(0);
        assert!(entry.parts.len() >= 5);
        let mut whole = Vec::new();
        for id in &entry.parts {
            let item = w.book.get(*id).unwrap();
            assert!(item.sealed_size <= 4096);
            whole.extend_from_slice(&w.sealer.open(&w.book.sealed(*id).unwrap(), id).unwrap());
        }
        assert_eq!(whole.len() as u64, entry.size);
        assert_eq!(sha256(&whole, whole.len()).unwrap(), entry.hash);
        let restored = messaging::store::decode_backup(&whole).unwrap();
        assert_eq!(restored.payload, vec![2; 16384]);
        // A bound too small for the part limit defers the placement instead of protecting part of it.
        let tiny = world();
        tiny.store.insert(&message(3, 16384, 1000)).unwrap();
        assert_eq!(tiny.sync(OVERHEAD as u64 + 100, 100).deferred, 1);
        assert!(tiny.index.entries().is_empty() && tiny.book.list().is_empty());
    }

    // A crash after the entry was recorded but before its parts were added is completed by the next pass.
    #[test]
    fn parts_missing_after_a_crash_are_added_again() {
        let w = world();
        w.store.insert(&message(4, 3000, 1000)).unwrap();
        w.sync(1024, 100);
        let entry = w.index.entries().remove(0);
        for id in &entry.parts[1..] {
            w.book.remove(*id).unwrap();
        }
        assert_eq!(w.sync(1024, 101).deferred, 0);
        assert!(entry.parts.iter().all(|id| w.book.get(*id).is_some()));
    }

    // A renewal protects the placement again under new parts and drops the old ones; an ended placement loses its protection.
    #[test]
    fn renewed_and_ended_placements_are_reprotected_and_released() {
        let w = world();
        w.store.insert(&message(5, 20, 1000)).unwrap();
        w.sync(1024, 100);
        let first = w.index.entries().remove(0);
        w.store
            .update(PlacementId([5; 32]), &mut |r| {
                r.expires_at = 2000;
                Ok(())
            })
            .unwrap();
        assert_eq!(w.sync(1024, 200).protected, 1);
        let second = w.index.entries().remove(0);
        assert_eq!(second.expires_at, 2000);
        assert_ne!(second.parts, first.parts);
        assert!(w.book.get(first.parts[0]).is_none());
        // Past its expiry the placement is no longer active: its entry and parts go.
        assert_eq!(w.sync(1024, 2000).released, 1);
        assert!(w.index.entries().is_empty() && w.book.list().is_empty());
    }

    // A lost placement keeps its protection and is restored exactly from local sealed parts, or from a holder's copy when a
    // local part is damaged; a tampered copy, an expired entry and an existing record are never restored.
    #[test]
    fn lost_placements_are_restored_from_their_parts() {
        let w = world();
        let original = message(6, 3000, 1000);
        w.store.insert(&original).unwrap();
        w.sync(1024, 100);
        let entry = w.index.entries().remove(0);
        let empty = || {
            Store::volatile(Limits {
                placements: 8,
                payload_bytes: 100_000,
            })
        };
        // The server loses its store: a fresh one has no record, and the pass keeps the entry instead of releasing it.
        let lost = World {
            store: empty(),
            ..w
        };
        assert_eq!(lost.sync(1024, 200).released, 0);
        let restore_into = |store: &Store, fetch: &dyn Fn(&Item) -> Option<Vec<u8>>, now| {
            let stores = Stores {
                messaging: Some(store),
                hosted: None,
            };
            restore(&lost.index, &lost.book, &lost.sealer, &stores, fetch, now)
        };
        let nothing = |_: &Item| None;
        assert_eq!(
            restore_into(&lost.store, &nothing, 200),
            Restored {
                restored: 1,
                unavailable: 0
            }
        );
        let back = lost.store.get(PlacementId([6; 32])).unwrap().unwrap();
        assert_eq!(back.record, original.record);
        assert_eq!(back.payload, original.payload);
        // An existing record is never replaced, so a second pass restores nothing.
        assert_eq!(
            restore_into(&lost.store, &nothing, 201),
            Restored::default()
        );

        // Damage one local part: a tampered holder copy is refused, the genuine holder copy restores it.
        let damaged = entry.parts[0];
        let good = lost.book.sealed(damaged).unwrap();
        let item = lost.book.get(damaged).unwrap();
        lost.book.remove(damaged).unwrap();
        let mut corrupt = good.clone();
        corrupt[OVERHEAD] ^= 1;
        lost.book.add(item, &corrupt).unwrap();
        let tampered = |_: &Item| Some(corrupt.clone());
        assert_eq!(restore_into(&empty(), &tampered, 202).unavailable, 1);
        let holder = |item: &Item| (item.id == damaged).then(|| good.clone());
        let fresh = empty();
        assert_eq!(restore_into(&fresh, &holder, 203).restored, 1);
        assert_eq!(
            fresh.get(PlacementId([6; 32])).unwrap().unwrap().payload,
            original.payload
        );
        // Past the placement's expiry nothing is brought back.
        let late = empty();
        assert_eq!(restore_into(&late, &holder, 1000), Restored::default());
        assert!(late.records().is_empty());
    }

    // A damaged index file is refused rather than silently emptied.
    #[test]
    fn a_damaged_index_is_refused() {
        let d = dir();
        std::fs::write(
            d.join(INDEX_FILE),
            b"{\"version\":1,\"entries\":[{\"source\":\"x\"}]}",
        )
        .unwrap();
        assert_eq!(Index::open(&d).err(), Some(IndexError::Corrupt));
        std::fs::write(d.join(INDEX_FILE), b"not json").unwrap();
        assert_eq!(Index::open(&d).err(), Some(IndexError::Corrupt));
    }
}
