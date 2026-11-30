//! Real filesystem durability and protection tests for the independent Services adapter.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
// Allocate a unique absent path without sharing locks or state across tests.
fn path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "talksphere-services-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ))
}
// Keep the same bounded configuration for fresh writer and reopened observations.
fn limits() -> Limits {
    Limits {
        handlers: 16,
        operations: 16,
        bodies: 16,
        nodes: 16,
        quotes: 16,
        state_bytes: 4096,
    }
}
// Acknowledged images survive reopen, cannot be read by a competing writer and reject insecure paths.
#[test]
fn real_store_and_protection() {
    let p = path();
    assert!(FileStore::open(&p, limits(), false).is_err());
    assert!(!p.exists());
    let mut s = FileStore::open(&p, limits(), true).unwrap();
    assert_eq!(s.load(), Ok(None));
    assert!(FileStore::open(&p, limits(), false).is_err());
    let r = Record {
        identity: crate::modules::identity::api::IdentityId([1; 32]),
        payload: b"complete".to_vec(),
    };
    s.commit(&r).unwrap();
    drop(s);
    let mut s = FileStore::open(&p, limits(), false).unwrap();
    assert_eq!(s.load(), Ok(Some(r)));
    drop(s);
    std::fs::write(p.join("services.bin"), b"bad").unwrap();
    assert!(
        FileStore::open(&p, limits(), false)
            .unwrap()
            .load()
            .is_err()
    );
    std::fs::remove_dir_all(&p).unwrap();
    let target = path();
    std::fs::create_dir(&target).unwrap();
    let link = path();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(FileStore::open(&link, limits(), false).is_err());
    std::fs::remove_file(link).unwrap();
    std::fs::remove_dir(target).unwrap();
}
// Each simulated failure resolves to a complete permitted old/new image without promoting abandoned staging.
#[test]
fn commit_cut_matrix() {
    for cut in 1..=5 {
        let p = path();
        let old = Record {
            identity: crate::modules::identity::api::IdentityId([1; 32]),
            payload: vec![1],
        };
        let new = Record {
            payload: vec![2],
            ..old.clone()
        };
        let mut s = FileStore::open(&p, limits(), true).unwrap();
        s.commit(&old).unwrap();
        s.fault = Some(cut);
        assert_eq!(
            s.commit(&new),
            Err(if cut >= 4 {
                Error::Unknown
            } else {
                Error::Storage
            })
        );
        s.fault = None;
        assert_eq!(s.load(), Ok(Some(if cut >= 4 { new } else { old })));
        drop(s);
        std::fs::remove_dir_all(p).unwrap();
    }
}
// Existing world-readable files, hard links and unsafe parent traversal are denied.
#[test]
fn unsafe_metadata() {
    use std::os::unix::fs::PermissionsExt;
    let p = path();
    let mut s = FileStore::open(&p, limits(), true).unwrap();
    s.commit(&Record {
        identity: crate::modules::identity::api::IdentityId([1; 32]),
        payload: vec![],
    })
    .unwrap();
    std::fs::set_permissions(
        p.join("services.bin"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    assert_eq!(s.load(), Err(Error::Denied));
    drop(s);
    std::fs::remove_dir_all(&p).unwrap();
    assert!(FileStore::open(std::path::Path::new("../unsafe-services"), limits(), false).is_err());
}

// Chunk files present in the store directory.
fn chunk_files(p: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(p)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with(CHUNK_PREFIX))
        .collect();
    names.sort();
    names
}

// A coordinator-like image with a large unchanged body: rewriting it with a changed header writes only the chunks around
// the change, superseded chunks are removed, and the image reopens exactly.
#[test]
fn rewrites_store_only_changed_chunks() {
    let p = path();
    let limits = Limits {
        state_bytes: 8 << 20,
        ..limits()
    };
    let mut s = FileStore::open(&p, limits, true).unwrap();
    let mut state = 7u64;
    let body: Vec<u8> = (0..4_194_304)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    let record = |phase: u8| Record {
        identity: crate::modules::identity::api::IdentityId([1; 32]),
        payload: [&[phase; 64][..], &body, &[phase; 64]].concat(),
    };
    s.commit(&record(1)).unwrap();
    let first = chunk_files(&p);
    assert!(first.len() > 20);
    s.commit(&record(2)).unwrap();
    let second = chunk_files(&p);
    let fresh = second.iter().filter(|n| !first.contains(n)).count();
    assert!(fresh <= 3, "{fresh} new chunks");
    assert_eq!(second.len(), first.len());
    drop(s);
    let mut s = FileStore::open(&p, limits, false).unwrap();
    assert_eq!(s.load(), Ok(Some(record(2))));
    drop(s);
    std::fs::remove_dir_all(&p).unwrap();
}

// An image written by an earlier version (the whole framed image in services.bin) still loads and is replaced by the
// chunked form on the next commit; a damaged or missing chunk is refused, and leftover chunk files are removed at open.
#[test]
fn legacy_images_damage_and_leftovers() {
    let p = path();
    let mut s = FileStore::open(&p, limits(), true).unwrap();
    let r = Record {
        identity: crate::modules::identity::api::IdentityId([1; 32]),
        payload: b"legacy image".to_vec(),
    };
    drop(s);
    let legacy = record_codec::encode(&r, limits()).unwrap();
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(p.join("services.bin"))
            .unwrap();
        std::io::Write::write_all(&mut f, &legacy).unwrap();
    }
    s = FileStore::open(&p, limits(), false).unwrap();
    assert_eq!(s.load(), Ok(Some(r.clone())));
    s.commit(&r).unwrap();
    assert!(
        std::fs::read(p.join("services.bin"))
            .unwrap()
            .starts_with(INDEX_MAGIC)
    );
    let chunk = chunk_files(&p).remove(0);
    drop(s);
    // A stray chunk and an interrupted chunk write are removed when the store opens.
    for stray in ["c-00", "c-11.pending"] {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(p.join(stray))
            .unwrap();
    }
    s = FileStore::open(&p, limits(), false).unwrap();
    assert_eq!(chunk_files(&p), vec![chunk.clone()]);
    assert_eq!(s.load(), Ok(Some(r)));
    drop(s);
    std::fs::write(p.join(&chunk), b"damaged").unwrap();
    assert_eq!(
        FileStore::open(&p, limits(), false).unwrap().load(),
        Err(Error::Invalid)
    );
    std::fs::remove_file(p.join(&chunk)).unwrap();
    assert_eq!(
        FileStore::open(&p, limits(), false).unwrap().load(),
        Err(Error::Storage)
    );
    std::fs::remove_dir_all(&p).unwrap();
}

// Index parsing is exact: wrong magic, truncation, trailing bytes and impossible chunk lengths are invalid.
#[test]
fn indexes_parse_exactly() {
    let chunk = b"abc".as_slice();
    let hash = <[u8; 32]>::from(Sha256::digest(chunk));
    let index = encode_index(&[(hash, chunk)], chunk);
    assert_eq!(parse_index(&index).unwrap().0, vec![(hash, 3)]);
    assert_eq!(
        parse_index(&index[..index.len() - 1]).err(),
        Some(Error::Invalid)
    );
    assert_eq!(
        parse_index(&[&index[..], &[0]].concat()).err(),
        Some(Error::Invalid)
    );
    assert_eq!(parse_index(b"TSSVIDX0").err(), Some(Error::Invalid));
    let mut zero = index.clone();
    zero[44..48].copy_from_slice(&0u32.to_be_bytes());
    assert_eq!(parse_index(&zero).err(), Some(Error::Invalid));
}
