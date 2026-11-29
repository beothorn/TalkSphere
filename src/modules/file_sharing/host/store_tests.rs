// Host store tests (FS-04, FS-14): only complete verified shares are advertised, reopening, damage, bounds and withdrawal.
use super::*;
use crate::modules::file_sharing::manifest::{
    Manifest, PieceSize,
    build::{
        self,
        tests::{Scratch, fixture},
    },
    codec::tests::LIMITS,
};

/// Limits used by tests.
pub(crate) fn limits() -> Limits {
    Limits {
        shares: 4,
        bytes: 1 << 20,
        manifest: LIMITS,
    }
}

/// A store in `dir` hosting the FS fixture tree; returns the share ID and the content of `a.bin`.
pub(crate) fn hosted(dir: &Scratch, source: &Scratch) -> (Store, ShareId, Vec<u8>) {
    let content = fixture(source);
    let built = build::build(&source.0, PieceSize::new(16_384).unwrap(), LIMITS).unwrap();
    let store = Store::open(&dir.0, limits()).unwrap();
    let id = import(&store, &built);
    (store, id, content)
}

// Import a built share.
fn import(store: &Store, built: &build::Built) -> ShareId {
    store
        .import(&built.manifest, |i| {
            built.tree.open(&built.manifest.files()[i].path)
        })
        .unwrap()
}

// A range of the first file.
fn range(first_piece: u32, piece_count: u32) -> Range {
    Range {
        file_index: 0,
        first_piece,
        piece_count,
    }
}

// FS-04: a complete import is advertised, survives reopening, serves exact verified bytes, and a repeated import is inert.
#[test]
fn complete_shares_are_hosted_and_reopened() {
    let (dir, source) = (Scratch::new("store"), Scratch::new("store-src"));
    let (store, id, content) = hosted(&dir, &source);
    assert_eq!(store.shares(), vec![id]);
    assert_eq!(store.bytes(), 16_385);
    assert_eq!(store.read(id, &range(0, 2), 16_385), Ok(content.clone()));
    assert_eq!(
        store.read(id, &range(1, 1), 1),
        Ok(content[16_384..].to_vec())
    );
    drop(store);
    let reopened = Store::open(&dir.0, limits()).unwrap();
    assert_eq!(reopened.manifest(id).unwrap().id(), id);
    let built = build::build(&source.0, PieceSize::new(16_384).unwrap(), LIMITS).unwrap();
    assert_eq!(import(&reopened, &built), id);
    assert_eq!(reopened.shares().len(), 1);
    assert_eq!(
        reopened.read(ShareId([1; 32]), &range(0, 1), 1),
        Err(Error::ShareUnavailable)
    );
}

// A source that differs from the manifest in content or length is refused and nothing is advertised or left behind.
#[test]
fn mismatching_sources_are_never_advertised() {
    let (dir, source) = (Scratch::new("mismatch"), Scratch::new("mismatch-src"));
    fixture(&source);
    let built = build::build(&source.0, PieceSize::new(16_384).unwrap(), LIMITS).unwrap();
    let store = Store::open(&dir.0, limits()).unwrap();
    for change in [vec![0u8; 16_385], vec![0u8; 16_384], {
        let mut longer = std::fs::read(source.0.join("a.bin")).unwrap();
        longer.push(0);
        longer
    }] {
        std::fs::write(source.0.join("a.bin"), change).unwrap();
        let result = store.import(&built.manifest, |i| {
            built.tree.open(&built.manifest.files()[i].path)
        });
        assert_eq!(result, Err(Error::Invalid));
        assert!(store.shares().is_empty());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
    }
    let missing = store.import(&built.manifest, |_| Err(Error::Storage));
    assert_eq!(missing, Err(Error::Storage));
}

// Damaged stored bytes fail reads rather than return wrong data, and a damaged share is refused at open.
#[test]
fn damaged_storage_never_returns_wrong_bytes() {
    let (dir, source) = (Scratch::new("damage"), Scratch::new("damage-src"));
    let (store, id, _) = hosted(&dir, &source);
    let file = dir.0.join(hex(&id.0)).join("file-0");
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[16_384] ^= 1;
    std::fs::write(&file, &bytes).unwrap();
    assert!(store.read(id, &range(0, 1), 16_384).is_ok());
    assert_eq!(store.read(id, &range(1, 1), 1), Err(Error::Storage));
    std::fs::write(&file, &bytes[..100]).unwrap();
    assert_eq!(store.read(id, &range(0, 1), 16_384), Err(Error::Storage));
    assert_eq!(Store::open(&dir.0, limits()).err(), Some(Error::Storage));
}

// Withdrawal removes a share for later requests, and leftover temporary directories are discarded at open.
#[test]
fn withdrawal_removes_the_share() {
    let (dir, source) = (Scratch::new("withdraw"), Scratch::new("withdraw-src"));
    let (store, id, _) = hosted(&dir, &source);
    assert_eq!(store.withdraw(ShareId([4; 32])), Ok(false));
    assert_eq!(store.withdraw(id), Ok(true));
    assert!(store.manifest(id).is_none());
    assert_eq!(
        store.read(id, &range(0, 1), 16_384),
        Err(Error::ShareUnavailable)
    );
    std::fs::create_dir(dir.0.join(".tmp-abc")).unwrap();
    assert!(Store::open(&dir.0, limits()).unwrap().shares().is_empty());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
}

// Share count, byte, manifest-size and file-count bounds refuse an import.
#[test]
fn bounds_refuse_imports() {
    let source = Scratch::new("bounds-src");
    fixture(&source);
    let built = build::build(&source.0, PieceSize::new(16_384).unwrap(), LIMITS).unwrap();
    for limits in [
        Limits {
            shares: 0,
            ..limits()
        },
        Limits {
            bytes: 16_384,
            ..limits()
        },
        Limits {
            manifest: ManifestLimits {
                bytes: 100,
                files: 16,
            },
            ..limits()
        },
        Limits {
            manifest: ManifestLimits {
                bytes: 32_768,
                files: 1,
            },
            ..limits()
        },
    ] {
        let dir = Scratch::new("bounds");
        let store = Store::open(&dir.0, limits).unwrap();
        let result = store.import(&built.manifest, |i| {
            built.tree.open(&built.manifest.files()[i].path)
        });
        assert_eq!(result, Err(Error::Limit), "{limits:?}");
    }
    let one: &Manifest = &built.manifest;
    assert_eq!(one.files().len(), 2);
}
