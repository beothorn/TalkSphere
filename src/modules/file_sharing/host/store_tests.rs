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

// The sources of a built fixture tree, for hosting it in place.
fn sources(source: &Scratch, built: &build::Built) -> Vec<Source> {
    built
        .manifest
        .files()
        .iter()
        .zip(&built.stamps)
        .map(|(record, stamp)| Source {
            path: record
                .path
                .components()
                .iter()
                .fold(source.0.clone(), |p, c| p.join(c)),
            stamp: *stamp,
        })
        .collect()
}

// A share hosted in place serves its files where they are, copies nothing, takes no byte capacity and survives reopening.
#[test]
fn shares_are_served_in_place() {
    let (dir, source) = (
        Scratch::new("store-in-place"),
        Scratch::new("store-in-place-src"),
    );
    let content = fixture(&source);
    let built = build::build(&source.0, PieceSize::new(16_384).unwrap(), LIMITS).unwrap();
    let store = Store::open(
        &dir.0,
        Limits {
            bytes: 1,
            ..limits()
        },
    )
    .unwrap();
    let id = store
        .import_in_place(
            &built.manifest,
            sources(&source, &built),
            &built.piece_hashes,
        )
        .unwrap();
    assert!(store.in_place(id));
    assert_eq!(store.bytes(), 0);
    assert_eq!(store.read(id, &range(0, 2), 16_385), Ok(content.clone()));
    assert!(!dir.0.join(hex(&id.0)).join("file-0").exists());
    drop(store);
    let store = Store::open(
        &dir.0,
        Limits {
            bytes: 1,
            ..limits()
        },
    )
    .unwrap();
    assert_eq!(
        store.read(id, &range(1, 1), 1),
        Ok(content[16_384..].to_vec())
    );
    // Repeating the import changes nothing; a wrong number of sources or a wrong stamp is refused.
    assert_eq!(
        store.import_in_place(
            &built.manifest,
            sources(&source, &built),
            &built.piece_hashes
        ),
        Ok(id)
    );
    let mut wrong = sources(&source, &built);
    wrong[0].stamp.inode ^= 1;
    let other = Manifest::new(
        PieceSize::new(16_384).unwrap(),
        vec![built.manifest.files()[1].clone()],
    )
    .unwrap();
    assert_eq!(
        store.import_in_place(&other, wrong.clone(), &[]),
        Err(Error::Invalid)
    );
    assert_eq!(
        store.import_in_place(&built.manifest, wrong, &[]),
        Err(Error::Invalid)
    );
}

// A file hosted in place that is modified, replaced by a link or deleted makes the read fail and the share withdrawn, and a
// change while the node is stopped withdraws it at the next open; nothing is ever served differently.
#[test]
fn changed_in_place_files_withdraw_the_share() {
    for change in ["modify", "link", "delete", "offline"] {
        let (dir, source) = (
            Scratch::new(&format!("store-change-{change}")),
            Scratch::new(&format!("store-change-src-{change}")),
        );
        fixture(&source);
        let built = build::build(&source.0, PieceSize::new(16_384).unwrap(), LIMITS).unwrap();
        let store = Store::open(&dir.0, limits()).unwrap();
        let id = store
            .import_in_place(
                &built.manifest,
                sources(&source, &built),
                &built.piece_hashes,
            )
            .unwrap();
        let file = source.0.join("a.bin");
        match change {
            "modify" | "offline" => {
                std::thread::sleep(std::time::Duration::from_millis(20));
                std::fs::write(&file, vec![9u8; 16_385]).unwrap();
            }
            "link" => {
                std::fs::rename(&file, source.0.join("moved")).unwrap();
                std::os::unix::fs::symlink(source.0.join("moved"), &file).unwrap();
            }
            _ => std::fs::remove_file(&file).unwrap(),
        }
        if change == "offline" {
            drop(store);
            let store = Store::open(&dir.0, limits()).unwrap();
            assert!(store.shares().is_empty(), "{change}");
            assert!(!dir.0.join(hex(&id.0)).exists(), "{change}");
            continue;
        }
        assert_eq!(
            store.read(id, &range(0, 1), 16_384),
            Err(Error::Storage),
            "{change}"
        );
        assert!(store.shares().is_empty(), "{change}");
    }
}

// Sources round-trip their durable form, including paths that are not UTF-8; malformed forms are refused.
#[test]
fn sources_round_trip() {
    use std::os::unix::ffi::OsStrExt;
    let source = Source {
        path: PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/a")),
        stamp: Stamp {
            device: 1,
            inode: 2,
            size: 3,
            modified: (4, -5),
            changed: (6, 7),
        },
    };
    assert_eq!(
        decode_sources(&encode_sources(std::slice::from_ref(&source))),
        Ok(vec![source])
    );
    assert_eq!(decode_sources(b"{}"), Err(Error::Storage));
    assert_eq!(decode_sources(br#"[{"path":"zz"}]"#), Err(Error::Storage));
}

// A version 2 share hosted either way keeps one piece tree per file, serves verified reads and gives the same range proofs
// as the in-memory tree; piece hashes that do not give the manifest's roots are refused.
#[test]
fn version_2_shares_keep_trees_and_serve_proofs() {
    use crate::modules::file_sharing::manifest::{codec::TREE_VERSION, tree};
    for in_place in [false, true] {
        let (dir, source) = (
            Scratch::new(&format!("store-v2-{in_place}")),
            Scratch::new(&format!("store-v2-src-{in_place}")),
        );
        let content = fixture(&source);
        let built = build::build_version(
            &source.0,
            PieceSize::new(16_384).unwrap(),
            LIMITS,
            TREE_VERSION,
        )
        .unwrap();
        let store = Store::open(&dir.0, limits()).unwrap();
        let id = if in_place {
            assert_eq!(
                store.import_in_place(&built.manifest, sources(&source, &built), &[vec![], vec![]]),
                Err(Error::Invalid)
            );
            store
                .import_in_place(
                    &built.manifest,
                    sources(&source, &built),
                    &built.piece_hashes,
                )
                .unwrap()
        } else {
            import(&store, &built)
        };
        assert_eq!(store.read(id, &range(0, 2), 16_385), Ok(content.clone()));
        let expected = tree::Tree::build(&built.piece_hashes[0]);
        assert_eq!(
            store.proof(id, &range(1, 1)),
            Ok(expected.proof(1, 1).unwrap().concat())
        );
        assert_eq!(store.proof(id, &range(0, 2)), Ok(vec![]));
        assert_eq!(store.proof(id, &range(1, 2)), Err(Error::Invalid));
        drop(store);
        let store = Store::open(&dir.0, limits()).unwrap();
        assert_eq!(
            store.read(id, &range(1, 1), 1),
            Ok(content[16_384..].to_vec())
        );
        // A damaged tree makes reads fail rather than serve unverified bytes.
        let tree_path = dir.0.join(hex(&id.0)).join("tree-0");
        let mut bytes = std::fs::read(&tree_path).unwrap();
        bytes[0] ^= 1;
        std::fs::write(&tree_path, bytes).unwrap();
        assert_eq!(
            store.read(id, &range(0, 1), 16_384),
            Err(Error::Storage),
            "in place {in_place}"
        );
    }
}

// Version 1 shares have no tree, so asking for a proof is refused.
#[test]
fn version_1_shares_have_no_proofs() {
    let (dir, source) = (
        Scratch::new("store-v1-proof"),
        Scratch::new("store-v1-proof-src"),
    );
    let (store, id, _) = hosted(&dir, &source);
    assert_eq!(store.proof(id, &range(0, 1)), Err(Error::Invalid));
    assert_eq!(
        store.proof(ShareId([3; 32]), &range(0, 1)),
        Err(Error::ShareUnavailable)
    );
}
