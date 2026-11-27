//! The client's durable Discovery state: placements this node paid indexers to retain, the indexers it remembers, and the
//! greatest version of its own address record it ever signed.
//!
//! Callers: the Discovery commands and the requester contract, whose included retention check may only name a placement
//! recorded here (the [`Placements`] port). The remembered indexers persist bootstrap knowledge across restarts. The
//! published version is written before a new own record is signed, so a restart can never reuse or lower a
//! `(sequence, issuedAt)` pair (CR2SE Discovery section 2). Record bytes are public signed statements; nothing secret is
//! stored here.
use super::durable::{CatalogError, Durable};
use crate::{
    composition::node::control::protocol::{hex, unhex},
    modules::{
        discovery::{codec::RecordId, index::store::IndexId, service::client::Placements},
        identity::{api::IdentityId, text},
        services::{self, contract::OperationKey},
    },
};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// Most placements remembered.
pub const MAXIMUM_PLACEMENTS: usize = 1024;
/// Most indexers remembered.
pub const MAXIMUM_INDEXERS: usize = 64;
/// Largest placement or indexer file.
const MAXIMUM_FILE_BYTES: u64 = 4 * 1_048_576;

/// One placement this node paid an indexer to retain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indexed {
    /// The indexer.
    pub provider: IdentityId,
    /// Its placement identifier.
    pub index_id: IndexId,
    /// The record's ID.
    pub record_id: RecordId,
    /// The exact record bytes that were indexed: the retention check's private expectation.
    pub record: Vec<u8>,
    /// End of the indexer's commitment.
    pub stored_until: u64,
    /// The outcome of the included check once run: `pass`, `fail` or `inconclusive`.
    pub checked: Option<String>,
}

/// One remembered indexer and a current address record it signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remembered {
    /// The indexer identity.
    pub identity: IdentityId,
    /// Its exact encoded address record.
    pub address: Vec<u8>,
}

/// The durable Discovery client state of one identity.
pub struct Discovery {
    placements: Durable<Indexed>,
    indexers: Durable<Remembered>,
    published: Durable<(u64, u64)>,
}

impl Discovery {
    /// Open the three files under `dir` for `owner`.
    /// # Errors
    /// As [`Durable::open`].
    pub fn open(dir: &Path, owner: IdentityId) -> Result<Self, CatalogError> {
        tracing::trace!("Opening the client Discovery catalogs");
        Ok(Self {
            placements: Durable::open(
                &dir.join("placements.json"),
                owner,
                MAXIMUM_PLACEMENTS,
                MAXIMUM_FILE_BYTES,
                encode_indexed,
                decode_indexed,
            )?,
            indexers: Durable::open(
                &dir.join("indexers.json"),
                owner,
                MAXIMUM_INDEXERS,
                MAXIMUM_FILE_BYTES,
                |r: &Remembered| json!({"identity": text::format(r.identity), "address": hex(&r.address)}),
                |v| {
                    Some(Remembered {
                        identity: text::parse(v["identity"].as_str()?).ok()?,
                        address: unhex(v["address"].as_str()?)?,
                    })
                },
            )?,
            published: Durable::open(
                &dir.join("published.json"),
                owner,
                1,
                4096,
                |(sequence, issued): &(u64, u64)| json!({"sequence": sequence, "issuedAt": issued}),
                |v| Some((v["sequence"].as_u64()?, v["issuedAt"].as_u64()?)),
            )?,
        })
    }

    /// Every remembered placement, in the order recorded.
    pub fn placements(&self) -> Vec<Indexed> {
        self.placements.list()
    }

    /// Record new placements; one already recorded is kept as it is.
    /// # Errors
    /// `Full` or `Write`; nothing changes on failure.
    pub fn record(&self, new: Vec<Indexed>) -> Result<(), CatalogError> {
        tracing::trace!("Recording Discovery placements");
        self.placements.update(|entries| {
            for placement in new {
                let known = entries
                    .iter()
                    .any(|e| e.provider == placement.provider && e.index_id == placement.index_id);
                if !known {
                    entries.push(placement);
                }
            }
            Ok(())
        })
    }

    /// Record the outcome of a placement's included check.
    /// # Errors
    /// `Write`; nothing changes on failure.
    pub fn checked(
        &self,
        provider: IdentityId,
        index_id: IndexId,
        outcome: &str,
    ) -> Result<(), CatalogError> {
        self.placements.update(|entries| {
            for e in entries
                .iter_mut()
                .filter(|e| e.provider == provider && e.index_id == index_id)
            {
                e.checked = Some(outcome.to_string());
            }
            Ok(())
        })
    }

    /// Every remembered indexer.
    pub fn indexers(&self) -> Vec<Remembered> {
        self.indexers.list()
    }

    /// Remember indexers, replacing an identity's older record; beyond the bound the oldest is dropped.
    /// # Errors
    /// `Write`; nothing changes on failure.
    pub fn remember(&self, found: Vec<Remembered>) -> Result<(), CatalogError> {
        tracing::trace!("Remembering Discovery indexers");
        self.indexers.update(|entries| {
            for r in found {
                entries.retain(|e| e.identity != r.identity);
                entries.push(r);
                if entries.len() > MAXIMUM_INDEXERS {
                    entries.remove(0);
                }
            }
            Ok(())
        })
    }

    /// The greatest own-record version ever signed.
    pub fn published(&self) -> Option<(u64, u64)> {
        self.published.list().first().copied()
    }

    /// Choose and durably record the next own-record version at time `now`: issued now, with a sequence one above the last;
    /// a clock that went back keeps the last issue time so the pair still grows.
    /// # Errors
    /// `Full` when the sequence would wrap; `Write` when it cannot be recorded, in which case nothing may be signed.
    pub fn next_version(&self, now: u64) -> Result<(u64, u64), CatalogError> {
        tracing::trace!("Reserving the next own address record version");
        self.published.update(|entries| {
            let next = match entries.first() {
                None => (1, now),
                Some((sequence, issued)) => (
                    sequence.checked_add(1).ok_or(CatalogError::Full)?,
                    now.max(*issued),
                ),
            };
            *entries = vec![next];
            Ok(next)
        })
    }
}

impl Placements for Discovery {
    // A retention check may only name an active placement this node recorded at that provider.
    fn held(
        &self,
        _: OperationKey,
        provider: IdentityId,
        index_id: IndexId,
        record_id: RecordId,
    ) -> Result<(), services::Error> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let held = self.placements.list().iter().any(|e| {
            e.provider == provider
                && e.index_id == index_id
                && e.record_id == record_id
                && now < e.stored_until
        });
        if held {
            Ok(())
        } else {
            Err(services::Error::Denied)
        }
    }
}

// JSON form of one placement.
fn encode_indexed(e: &Indexed) -> Value {
    json!({
        "provider": text::format(e.provider), "indexId": hex(&e.index_id.0), "recordId": hex(&e.record_id.0),
        "record": hex(&e.record), "storedUntil": e.stored_until, "checked": e.checked,
    })
}

// Parse one stored placement strictly.
fn decode_indexed(v: &Value) -> Option<Indexed> {
    let fixed = |name: &str| -> Option<[u8; 32]> { unhex(v[name].as_str()?)?.try_into().ok() };
    Some(Indexed {
        provider: text::parse(v["provider"].as_str()?).ok()?,
        index_id: IndexId(fixed("indexId")?),
        record_id: RecordId(fixed("recordId")?),
        record: unhex(v["record"].as_str()?)?,
        stored_until: v["storedUntil"].as_u64()?,
        checked: match &v["checked"] {
            Value::Null => None,
            Value::String(s) if matches!(s.as_str(), "pass" | "fail" | "inconclusive") => {
                Some(s.clone())
            }
            _ => return None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // A fresh owner-only test directory.
    fn dir(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "talksphere-client-discovery-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    // One placement at provider 2, stored until 2^40 so it stays active.
    fn placement(id: u8) -> Indexed {
        Indexed {
            provider: IdentityId([2; 32]),
            index_id: IndexId([id; 32]),
            record_id: RecordId([9; 32]),
            record: vec![1, 2, 3],
            stored_until: 1 << 40,
            checked: None,
        }
    }

    // Placements, indexers and the published version survive reopening; duplicates are recorded once.
    #[test]
    fn catalogs_persist_and_deduplicate() {
        let path = dir("persist");
        let owner = IdentityId([1; 32]);
        let catalog = Discovery::open(&path, owner).unwrap();
        catalog.record(vec![placement(1), placement(1)]).unwrap();
        catalog
            .checked(IdentityId([2; 32]), IndexId([1; 32]), "pass")
            .unwrap();
        catalog
            .remember(vec![Remembered {
                identity: IdentityId([3; 32]),
                address: vec![7],
            }])
            .unwrap();
        assert_eq!(catalog.next_version(100), Ok((1, 100)));
        drop(catalog);
        let reopened = Discovery::open(&path, owner).unwrap();
        assert_eq!(reopened.placements().len(), 1);
        assert_eq!(reopened.placements()[0].checked.as_deref(), Some("pass"));
        assert_eq!(reopened.indexers().len(), 1);
        assert_eq!(reopened.published(), Some((1, 100)));
        let _ = std::fs::remove_dir_all(&path);
    }

    // The own-record version always grows, even when the clock goes back, and is recorded before it is returned.
    #[test]
    fn own_versions_never_repeat() {
        let path = dir("versions");
        let catalog = Discovery::open(&path, IdentityId([1; 32])).unwrap();
        assert_eq!(catalog.next_version(100), Ok((1, 100)));
        assert_eq!(catalog.next_version(90), Ok((2, 100)));
        assert_eq!(catalog.next_version(200), Ok((3, 200)));
        let reopened = Discovery::open(&path, IdentityId([1; 32])).unwrap();
        assert_eq!(reopened.next_version(150), Ok((4, 200)));
        let _ = std::fs::remove_dir_all(&path);
    }

    // Only recorded, matching, active placements may be checked.
    #[test]
    fn only_held_placements_may_be_checked() {
        let path = dir("held");
        let catalog = Discovery::open(&path, IdentityId([1; 32])).unwrap();
        catalog
            .record(vec![
                placement(1),
                Indexed {
                    stored_until: 1,
                    ..placement(2)
                },
            ])
            .unwrap();
        let key = OperationKey {
            requester: IdentityId([1; 32]),
            connection: [0; 32],
            stream: 1,
        };
        let p = IdentityId([2; 32]);
        assert!(
            catalog
                .held(key, p, IndexId([1; 32]), RecordId([9; 32]))
                .is_ok()
        );
        assert!(
            catalog
                .held(key, p, IndexId([1; 32]), RecordId([8; 32]))
                .is_err()
        );
        assert!(
            catalog
                .held(
                    key,
                    IdentityId([5; 32]),
                    IndexId([1; 32]),
                    RecordId([9; 32])
                )
                .is_err()
        );
        assert!(
            catalog
                .held(key, p, IndexId([2; 32]), RecordId([9; 32]))
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&path);
    }

    // The remembered indexers are bounded, replacing an identity's older record and dropping the oldest beyond the bound.
    #[test]
    fn remembered_indexers_are_bounded() {
        let path = dir("bounded");
        let catalog = Discovery::open(&path, IdentityId([1; 32])).unwrap();
        for n in 0..=MAXIMUM_INDEXERS as u8 {
            catalog
                .remember(vec![Remembered {
                    identity: IdentityId([n; 32]),
                    address: vec![n],
                }])
                .unwrap();
        }
        catalog
            .remember(vec![Remembered {
                identity: IdentityId([5; 32]),
                address: vec![0xff],
            }])
            .unwrap();
        let all = catalog.indexers();
        assert_eq!(all.len(), MAXIMUM_INDEXERS);
        assert!(!all.iter().any(|r| r.identity == IdentityId([0; 32])));
        assert_eq!(all.last().unwrap().address, vec![0xff]);
        let _ = std::fs::remove_dir_all(&path);
    }
}
