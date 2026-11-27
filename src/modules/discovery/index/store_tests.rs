// Placement store tests: native durability across reopen, damaged files, idempotent and conflicting inserts, every bound and
// reclamation.
use super::*;
use crate::modules::discovery::codec::record::tests::{address, signer};

// A fresh owner-only test directory.
fn dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "talksphere-discovery-store-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    path
}

// A one-placement batch of `record` by requester `requester` with placement identifier `id`.
fn batch(id: u8, requester: u8, record: Record) -> Batch {
    Batch {
        requester: IdentityId([requester; 32]),
        accepted_at: 1000,
        offering: "discovery-standard".into(),
        issuer: IdentityId([2; 32]),
        price: 5,
        entries: vec![Entry {
            index_id: IndexId([id; 32]),
            record,
            stored_until: 1040,
        }],
    }
}

// DI-05 restart: an accepted batch survives reopening with its exact bytes, and evidence is re-read from disk, so a deleted
// batch file is reported as unavailable rather than answered from memory.
#[test]
fn native_batches_survive_reopen_and_loss_is_detected() {
    let path = dir("reopen");
    let record = address(&signer(1), 1, 990, 1100);
    let store = Store::open(&path, Limits::default()).unwrap();
    store.insert(&batch(1, 9, record.clone())).unwrap();
    drop(store);
    let reopened = Store::open(&path, Limits::default()).unwrap();
    let placement = reopened.placement(IndexId([1; 32])).unwrap();
    assert_eq!(placement.record, record);
    assert_eq!(placement.requester, IdentityId([9; 32]));
    assert_eq!(
        reopened.retained_bytes(IndexId([1; 32])),
        Ok(record.bytes().to_vec())
    );
    for entry in std::fs::read_dir(&path).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    assert_eq!(
        reopened.retained_bytes(IndexId([1; 32])),
        Err(Error::RecordUnavailable)
    );
    assert_eq!(
        reopened.retained_bytes(IndexId([2; 32])),
        Err(Error::NotAvailable)
    );
    let _ = std::fs::remove_dir_all(&path);
}

// A damaged batch file is refused on open instead of being repaired, and an interrupted temporary file is discarded.
#[test]
fn damaged_files_are_refused() {
    let path = dir("damaged");
    let store = Store::open(&path, Limits::default()).unwrap();
    store
        .insert(&batch(1, 9, address(&signer(1), 1, 990, 1100)))
        .unwrap();
    drop(store);
    std::fs::write(path.join("leftover.tmp"), b"partial").unwrap();
    assert!(Store::open(&path, Limits::default()).is_ok());
    assert!(!path.join("leftover.tmp").exists());
    let file = std::fs::read_dir(&path)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\"version\":1", "\"version\":2");
    std::fs::write(&file, text).unwrap();
    assert_eq!(
        Store::open(&path, Limits::default()).err(),
        Some(Error::Storage)
    );
    let _ = std::fs::remove_dir_all(&path);
}

// The same batch inserted twice is one batch; a different batch reusing an identifier conflicts; a failed write adds nothing.
#[test]
fn inserts_are_idempotent_and_atomic() {
    let store = Store::volatile(Limits::default());
    let first = batch(1, 9, address(&signer(1), 1, 990, 1100));
    store.insert(&first).unwrap();
    store.insert(&first).unwrap();
    assert_eq!(store.active(1000).len(), 1);
    let reused = batch(1, 9, address(&signer(1), 2, 990, 1100));
    assert_eq!(store.insert(&reused), Err(Error::Conflict));
    store.fail_writes(true);
    assert_eq!(
        store.insert(&batch(2, 9, address(&signer(2), 1, 990, 1100))),
        Err(Error::Storage)
    );
    assert!(store.placement(IndexId([2; 32])).is_none());
    assert_eq!(
        store.insert(&Batch {
            entries: vec![],
            ..first
        }),
        Err(Error::Invalid)
    );
}

// Total, per-requester, per-signer and per-key bounds refuse a batch that would exceed them.
#[test]
fn every_bound_is_enforced() {
    let bounded = |limits: Limits| {
        let store = Store::volatile(limits);
        store
            .insert(&batch(1, 9, address(&signer(1), 1, 990, 1100)))
            .unwrap();
        store
    };
    let one = |field: fn(&mut Limits)| {
        let mut limits = Limits::default();
        field(&mut limits);
        limits
    };
    let other_signer = address(&signer(2), 1, 990, 1100);
    let same_signer = address(&signer(1), 2, 990, 1100);
    assert_eq!(
        bounded(one(|l| l.placements = 1)).admit(IdentityId([8; 32]), &[&other_signer]),
        Err(Error::Limit)
    );
    assert_eq!(
        bounded(one(|l| l.per_requester = 1)).admit(IdentityId([9; 32]), &[&other_signer]),
        Err(Error::Limit)
    );
    assert!(
        bounded(one(|l| l.per_requester = 1))
            .admit(IdentityId([8; 32]), &[&other_signer])
            .is_ok()
    );
    assert_eq!(
        bounded(one(|l| l.per_signer = 1)).admit(IdentityId([8; 32]), &[&same_signer]),
        Err(Error::Limit)
    );
    assert_eq!(
        bounded(one(|l| l.per_key = 1)).admit(IdentityId([8; 32]), &[&same_signer]),
        Err(Error::Limit)
    );
    let tiny = other_signer.bytes().len() as u64;
    let small = Limits {
        bytes: tiny,
        ..Limits::default()
    };
    assert_eq!(
        bounded(small).admit(IdentityId([8; 32]), &[&other_signer]),
        Err(Error::Limit)
    );
}

// Batches are reclaimed only when every placement has ended, on disk and in memory.
#[test]
fn ended_batches_are_reclaimed() {
    let path = dir("reclaim");
    let store = Store::open(&path, Limits::default()).unwrap();
    store
        .insert(&batch(1, 9, address(&signer(1), 1, 990, 1100)))
        .unwrap();
    assert_eq!(store.reclaim(1039), Ok(0));
    assert_eq!(store.active(1039).len(), 1);
    assert_eq!(store.reclaim(1040), Ok(1));
    assert!(store.placement(IndexId([1; 32])).is_none());
    assert_eq!(std::fs::read_dir(&path).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&path);
}
