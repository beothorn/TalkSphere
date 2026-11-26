//! A bounded, owner-only, atomically replaced JSON list scoped to one local identity: the storage every client catalog uses.
//!
//! Callers: the placement, inbox and follow catalogs. The file is `{"version":1,"owner":ID,"entries":[...]}`. A file for a
//! different identity, an oversized or malformed file, or one with more entries than allowed is refused as `Corrupt` and never
//! rewritten, so damage stays inspectable. Every change is written to a private temporary file, synced and renamed over the
//! old one before memory changes, so a failed write leaves both unchanged. Entries are parsed by the caller's strict parser.
use crate::modules::identity::{api::IdentityId, text};
use serde_json::{Value, json};
use std::{
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Why a catalog failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogError {
    /// The file is unreadable, oversized, malformed or belongs to another identity.
    Corrupt,
    /// The file could not be written; nothing changed.
    Write,
    /// The catalog already holds its most entries.
    Full,
}

/// A durable list of `T`, at most `maximum` entries and `maximum_file_bytes` on disk.
pub struct Durable<T> {
    path: PathBuf,
    owner: IdentityId,
    maximum: usize,
    maximum_file_bytes: u64,
    encode: fn(&T) -> Value,
    entries: Mutex<Vec<T>>,
}

impl<T: Clone> Durable<T> {
    /// Open the list at `path` for `owner`, empty when the file is absent. `decode` parses one entry strictly and `encode`
    /// writes it back.
    /// # Errors
    /// `Corrupt` for a present file that is unreadable, oversized, malformed, over `maximum` or for another owner.
    pub fn open(
        path: &Path,
        owner: IdentityId,
        maximum: usize,
        maximum_file_bytes: u64,
        encode: fn(&T) -> Value,
        decode: fn(&Value) -> Option<T>,
    ) -> Result<Self, CatalogError> {
        tracing::trace!("Opening a durable client catalog");
        let entries = match std::fs::metadata(path) {
            Ok(meta) if meta.len() > maximum_file_bytes => return Err(CatalogError::Corrupt),
            Ok(_) => {
                let bytes = std::fs::read(path).map_err(|_| CatalogError::Corrupt)?;
                parse(&bytes, owner, maximum, decode).ok_or(CatalogError::Corrupt)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Err(CatalogError::Corrupt),
        };
        Ok(Self {
            path: path.to_path_buf(),
            owner,
            maximum,
            maximum_file_bytes,
            encode,
            entries: Mutex::new(entries),
        })
    }

    /// Every entry, in order.
    pub fn list(&self) -> Vec<T> {
        tracing::trace!("Listing a client catalog");
        self.lock().clone()
    }

    /// Apply `change` to a copy of the entries and persist the result; memory changes only after the write succeeded.
    /// `change` returns whatever the caller needs back.
    /// # Errors
    /// `Full` when the result exceeds the entry or file bound, `Write` when persisting fails, or the error `change` returns.
    pub fn update<R>(
        &self,
        change: impl FnOnce(&mut Vec<T>) -> Result<R, CatalogError>,
    ) -> Result<R, CatalogError> {
        tracing::trace!("Updating a client catalog");
        let mut entries = self.lock();
        let mut next = entries.clone();
        let result = change(&mut next)?;
        if next.len() > self.maximum {
            return Err(CatalogError::Full);
        }
        self.persist(&next)?;
        *entries = next;
        Ok(result)
    }

    // The entries, recovering from a poisoned lock because memory only changes after a successful write.
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<T>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    // Write the whole list to a private temporary file, sync it and rename it over the old one.
    fn persist(&self, entries: &[T]) -> Result<(), CatalogError> {
        tracing::trace!("Persisting a client catalog");
        let document = json!({
            "version": 1,
            "owner": text::format(self.owner),
            "entries": entries.iter().map(self.encode).collect::<Vec<_>>(),
        });
        let bytes = document.to_string().into_bytes();
        if bytes.len() as u64 > self.maximum_file_bytes {
            return Err(CatalogError::Full);
        }
        if let Some(parent) = self.path.parent() {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)
                .map_err(|_| CatalogError::Write)?;
        }
        let temporary = self.path.with_extension("tmp");
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary)
            .and_then(|mut file| {
                file.write_all(&bytes)?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&temporary, &self.path))
            .map_err(|_| CatalogError::Write)
    }
}

// Parse a stored catalog strictly for `owner`.
fn parse<T>(
    bytes: &[u8],
    owner: IdentityId,
    maximum: usize,
    decode: fn(&Value) -> Option<T>,
) -> Option<Vec<T>> {
    tracing::trace!("Parsing a client catalog file");
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    if object.len() != 3 || value["version"].as_u64() != Some(1) {
        return None;
    }
    if text::parse(value["owner"].as_str()?).ok()? != owner {
        return None;
    }
    let list = value["entries"].as_array()?;
    if list.len() > maximum {
        return None;
    }
    list.iter().map(decode).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // A fresh path for one catalog file.
    pub(crate) fn path() -> PathBuf {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        std::env::temp_dir()
            .join(format!("ts-client-{}", u64::from_le_bytes(nonce)))
            .join("catalog.json")
    }

    fn open(path: &Path, owner: u8) -> Result<Durable<u64>, CatalogError> {
        Durable::open(
            path,
            IdentityId([owner; 32]),
            3,
            4096,
            |n| json!(n),
            Value::as_u64,
        )
    }

    // Entries survive a reopen in an owner-only file; a full catalog and a failed change leave everything unchanged.
    #[test]
    fn entries_persist_and_bounds_hold() {
        use std::os::unix::fs::PermissionsExt;
        let file = path();
        let catalog = open(&file, 1).unwrap();
        catalog
            .update(|e| {
                e.extend([1, 2]);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            catalog.update(|e| {
                e.extend([3, 4]);
                Ok(())
            }),
            Err(CatalogError::Full)
        );
        assert_eq!(
            catalog.update(|_| Err::<(), _>(CatalogError::Corrupt)),
            Err(CatalogError::Corrupt)
        );
        assert_eq!(catalog.list(), vec![1, 2]);
        drop(catalog);
        assert_eq!(open(&file, 1).unwrap().list(), vec![1, 2]);
    }

    // A file for another identity, a malformed file, a bad entry and an oversized file are refused, never rewritten.
    #[test]
    fn foreign_and_damaged_files_are_refused() {
        let file = path();
        open(&file, 1)
            .unwrap()
            .update(|e| {
                e.push(7);
                Ok(())
            })
            .unwrap();
        assert_eq!(open(&file, 2).err(), Some(CatalogError::Corrupt));
        let before = std::fs::read(&file).unwrap();
        std::fs::write(&file, br#"{"version":1,"owner":"x","entries":[]}"#).unwrap();
        assert_eq!(open(&file, 1).err(), Some(CatalogError::Corrupt));
        let owner = text::format(IdentityId([1; 32]));
        std::fs::write(
            &file,
            format!(r#"{{"version":1,"owner":"{owner}","entries":["a"]}}"#),
        )
        .unwrap();
        assert_eq!(open(&file, 1).err(), Some(CatalogError::Corrupt));
        std::fs::write(&file, vec![b' '; 5000]).unwrap();
        assert_eq!(open(&file, 1).err(), Some(CatalogError::Corrupt));
        assert_ne!(std::fs::read(&file).unwrap(), before);
    }

    // A write that cannot happen fails without changing memory.
    #[test]
    fn write_failures_change_nothing() {
        let catalog: Durable<u64> = Durable::open(
            Path::new("/proc/forbidden/catalog.json"),
            IdentityId([1; 32]),
            3,
            4096,
            |n| json!(n),
            Value::as_u64,
        )
        .unwrap();
        assert_eq!(
            catalog.update(|e| {
                e.push(1);
                Ok(())
            }),
            Err(CatalogError::Write)
        );
        assert!(catalog.list().is_empty());
    }
}
