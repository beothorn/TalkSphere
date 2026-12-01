// Blob tests: the API-04 sequence, every API-05 refusal, quotas, pinning and cleanup.
use super::*;

// A store in a fresh directory with `limits` and its node quota.
pub(crate) fn store(name: &str, limits: Limits) -> (Blobs, Arc<NodeQuota>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("talksphere-blobs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let node = Arc::new(NodeQuota::default());
    (Blobs::new(&dir, limits, node.clone()).unwrap(), node, dir)
}

// API-04: create 3, write "ab" then "c", finish, read from 1 and at the end, close; an empty blob finishes at once.
#[test]
fn the_blob_lifecycle() {
    let (mut blobs, node, dir) = store("life", Limits::default());
    let h = blobs.create(3).unwrap();
    assert_eq!(blobs.write(&h, 0, b"ab"), Ok(2));
    assert_eq!(blobs.write(&h, 2, b"c"), Ok(1));
    assert_eq!(blobs.finish(&h), Ok(3));
    assert_eq!(blobs.read(&h, 1, 10), Ok((b"bc".to_vec(), true)));
    assert_eq!(blobs.read(&h, 0, 1), Ok((b"a".to_vec(), false)));
    assert_eq!(blobs.read(&h, 3, 1), Ok((Vec::new(), true)));
    assert_eq!(node.used(), 3);
    blobs.close(&h).unwrap();
    assert_eq!(blobs.read(&h, 0, 1).unwrap_err().code, Code::InvalidHandle);
    assert_eq!(node.used(), 0);
    let empty = blobs.create(0).unwrap();
    assert_eq!(blobs.finish(&empty), Ok(0));
    assert_eq!(blobs.read(&empty, 0, 1), Ok((Vec::new(), true)));
    drop(blobs);
    assert!(!dir.exists());
}

// API-05: gaps, overlaps, writes past the length, empty and oversized chunks, bad read lengths, offsets past the end,
// finishing early, reading or pinning an unfinished blob and writing after finishing are refused without change.
#[test]
fn malformed_blob_operations_change_nothing() {
    let (mut blobs, _, _) = store("refuse", Limits::default());
    let h = blobs.create(4).unwrap();
    blobs.write(&h, 0, b"ab").unwrap();
    for (offset, data) in [(3, &b"c"[..]), (1, b"c"), (2, b"cde"), (2, b"")] {
        assert_eq!(
            blobs.write(&h, offset, data).unwrap_err().code,
            Code::InvalidRequest
        );
    }
    let big = blobs.create(70_000).unwrap();
    assert!(blobs.write(&big, 0, &vec![0; 65_537]).is_err());
    assert_eq!(blobs.write(&big, 0, &vec![0; 65_536]), Ok(65_536));
    assert!(blobs.finish(&h).is_err());
    assert!(blobs.read(&h, 0, 1).is_err() && blobs.pin(&h).is_err());
    blobs.write(&h, 2, b"cd").unwrap();
    blobs.finish(&h).unwrap();
    assert!(blobs.write(&h, 4, b"e").is_err());
    for (offset, length) in [(0, 0), (0, 65_537), (5, 1)] {
        assert_eq!(
            blobs.read(&h, offset, length).unwrap_err().code,
            Code::InvalidRequest
        );
    }
    assert_eq!(blobs.read(&h, 0, 4), Ok((b"abcd".to_vec(), true)));
    assert_eq!(
        blobs.write("../etc", 0, b"x").unwrap_err().code,
        Code::InvalidHandle
    );
}

// Quotas: a blob above the limit, more blobs than allowed, the session total and the node total give resource_limit; a
// closed blob gives its reservation back.
#[test]
fn quotas_are_enforced() {
    let limits = Limits {
        maximum_blob_bytes: 100_000,
        session_blob_bytes: 150_000,
        node_blob_bytes: 200_000,
        blobs: 3,
        ..Limits::default()
    };
    let (mut first, node, _) = store("quota-a", limits);
    assert_eq!(first.create(100_001).unwrap_err().code, Code::ResourceLimit);
    let a = first.create(100_000).unwrap();
    assert_eq!(first.create(60_000).unwrap_err().code, Code::ResourceLimit);
    let dir = std::env::temp_dir().join(format!("talksphere-blobs-quota-b-{}", std::process::id()));
    let mut second = Blobs::new(&dir, limits, node.clone()).unwrap();
    assert_eq!(
        second.create(100_001).unwrap_err().code,
        Code::ResourceLimit
    );
    let b = second.create(100_000).unwrap();
    assert_eq!(second.create(1).unwrap_err().code, Code::ResourceLimit);
    first.close(&a).unwrap();
    assert!(second.create(1).is_ok());
    assert_eq!(second.read(&a, 0, 1).unwrap_err().code, Code::InvalidHandle);
    let (mut few, _, _) = store("quota-c", limits);
    for _ in 0..3 {
        few.create(0).unwrap();
    }
    assert_eq!(few.create(0).unwrap_err().code, Code::ResourceLimit);
    drop(second);
    assert_eq!(node.used(), 0);
    let _ = b;
}

// API-06: a pinned blob cannot be closed until every pin is released; published outputs are finished and read-only.
#[test]
fn pinned_and_published_blobs() {
    let (mut blobs, _, _) = store("pin", Limits::default());
    let h = blobs.publish(b"output").unwrap();
    assert_eq!(blobs.pin(&h), Ok(b"output".to_vec()));
    blobs.pin(&h).unwrap();
    assert_eq!(blobs.close(&h).unwrap_err().code, Code::Conflict);
    blobs.unpin(&h);
    assert_eq!(blobs.close(&h).unwrap_err().code, Code::Conflict);
    blobs.unpin(&h);
    assert!(blobs.write(&h, 6, b"x").is_err());
    assert_eq!(blobs.reserved(), 6);
    blobs.close(&h).unwrap();
    blobs.unpin("unknown");
}
