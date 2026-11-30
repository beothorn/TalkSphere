// Piece store tests (FS-08, FS-09): verified pieces only, resumption across reopening, whole-file hashes and bounds.
use super::*;
use crate::modules::file_sharing::manifest::{
    FileRecord, Manifest, PieceSize,
    build::tests::Scratch,
    codec::tests::{LIMITS, digest, file},
};

/// Test limits.
pub(crate) fn limits() -> Limits {
    Limits {
        shares: 4,
        bytes: 1 << 20,
        manifest: LIMITS,
    }
}

/// The two-piece fixture content.
pub(crate) fn content() -> Vec<u8> {
    (0..16_385u32).map(|i| (i % 251) as u8).collect()
}

/// A manifest of `a.bin` (two pieces) and an empty file.
pub(crate) fn share() -> Manifest {
    Manifest::new(
        PieceSize::new(16_384).unwrap(),
        vec![file(&["a.bin"], &content()), file(&["empty"], b"")],
    )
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

// FS-09: a stored piece survives reopening and only the missing one remains; the complete file assembles and the empty
// file assembles without pieces.
#[test]
fn downloads_resume_and_assemble() {
    let dir = Scratch::new("pieces");
    let (m, data) = (share(), content());
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&m).unwrap();
    assert_eq!(store.missing(m.id()), Ok(vec![(0, 0), (0, 1)]));
    assert_eq!(
        store.record(m.id(), &range(0, 1), &data[..16_384], None),
        Ok(1)
    );
    assert_eq!(
        store.assemble(m.id(), 0, |_| Ok(())),
        Err(Error::NotAvailable)
    );
    drop(store);
    let store = Pieces::open(&dir.0, limits()).unwrap();
    assert_eq!(store.missing(m.id()), Ok(vec![(0, 1)]));
    assert_eq!(
        store.record(m.id(), &range(1, 1), &data[16_384..], None),
        Ok(1)
    );
    assert!(store.missing(m.id()).unwrap().is_empty());
    let mut assembled = Vec::new();
    store
        .assemble(m.id(), 0, |chunk| {
            assembled.extend_from_slice(chunk);
            Ok(())
        })
        .unwrap();
    assert_eq!(assembled, data);
    assert_eq!(store.assemble(m.id(), 1, |_| Ok(())), Ok(()));
}

// FS-08: only matching pieces are kept from a partly wrong or short result, and damaged stored pieces are missing again.
#[test]
fn only_verified_pieces_are_kept() {
    let dir = Scratch::new("pieces-bad");
    let (m, data) = (share(), content());
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&m).unwrap();
    let mut bad = data.clone();
    bad[16_384] ^= 1;
    assert_eq!(
        store.record(m.id(), &range(0, 2), &bad, None),
        Err(Error::Invalid)
    );
    assert_eq!(store.missing(m.id()), Ok(vec![(0, 1)]));
    assert_eq!(
        store.record(m.id(), &range(1, 1), b"", None),
        Err(Error::Invalid)
    );
    assert_eq!(
        store.record(
            m.id(),
            &range(1, 1),
            &[&data[16_384..], &[0]].concat(),
            None
        ),
        Err(Error::Invalid)
    );
    // The matching piece of an over-long answer is still kept, so both pieces are now stored.
    assert_eq!(store.missing(m.id()), Ok(vec![]));
    // Damaged stored bytes are detected when read, and assembling marks the piece missing so it is fetched again.
    let part = std::fs::OpenOptions::new()
        .write(true)
        .open(store.part_path(m.id(), 0))
        .unwrap();
    std::os::unix::fs::FileExt::write_all_at(&part, b"damaged", 0).unwrap();
    assert_eq!(store.piece(m.id(), 0, 0), Err(Error::Storage));
    assert_eq!(
        store.assemble(m.id(), 0, |_| Ok(())),
        Err(Error::NotAvailable)
    );
    assert_eq!(store.missing(m.id()), Ok(vec![(0, 0)]));
    assert_eq!(
        store.record(ShareId([1; 32]), &range(0, 1), &data, None),
        Err(Error::NotAvailable)
    );
}

// A whole file whose piece hashes match but whose file hash does not is never reported complete.
#[test]
fn a_wrong_file_hash_is_not_complete() {
    let dir = Scratch::new("pieces-hash");
    let data = content();
    let wrong = Manifest::new(
        PieceSize::new(16_384).unwrap(),
        vec![FileRecord {
            hash: digest(b"other"),
            ..file(&["a.bin"], &data)
        }],
    )
    .unwrap();
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&wrong).unwrap();
    store.record(wrong.id(), &range(0, 2), &data, None).unwrap();
    assert_eq!(
        store.assemble(wrong.id(), 0, |_| Ok(())),
        Err(Error::Invalid)
    );
}

// Pieces are never shared between manifests, and bounds and removal apply.
#[test]
fn shares_are_separate_and_bounded() {
    let dir = Scratch::new("pieces-sep");
    let (m, data) = (share(), content());
    let other = Manifest::new(
        PieceSize::new(16_384).unwrap(),
        vec![file(&["b.bin"], &data)],
    )
    .unwrap();
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&m).unwrap();
    store.begin(&other).unwrap();
    store.record(m.id(), &range(0, 2), &data, None).unwrap();
    assert_eq!(store.missing(other.id()).unwrap().len(), 2);
    assert_eq!(store.remove(m.id()), Ok(true));
    assert_eq!(store.remove(m.id()), Ok(false));
    assert_eq!(store.shares(), vec![other.id()]);
    let small = Pieces::open(
        &Scratch::new("pieces-small").0,
        Limits {
            shares: 0,
            ..limits()
        },
    )
    .unwrap();
    assert_eq!(small.begin(&m).err(), Some(Error::Limit));
}

// A crash after a range's bytes were written but before its hashes were: the pieces read as missing after reopening and are
// fetched again, never trusted.
#[test]
fn bytes_without_recorded_hashes_are_missing() {
    let dir = Scratch::new("pieces-torn");
    let (m, data) = (share(), content());
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&m).unwrap();
    std::fs::write(store.part_path(m.id(), 0), &data).unwrap();
    drop(store);
    let store = Pieces::open(&dir.0, limits()).unwrap();
    assert_eq!(store.missing_count(m.id()), Ok(2));
    // A recorded hash that is not the manifest's (a torn or foreign write) is not trusted either.
    let hashes = dir.0.join(hex(&m.id().0)).join("0.hashes");
    std::fs::write(&hashes, [7u8; 64]).unwrap();
    drop(store);
    let store = Pieces::open(&dir.0, limits()).unwrap();
    assert_eq!(store.missing_count(m.id()), Ok(2));
    assert_eq!(store.record(m.id(), &range(0, 2), &data, None), Ok(2));
    assert_eq!(store.record(m.id(), &range(0, 2), &data, None), Ok(0));
    assert_eq!(store.missing_count(m.id()), Ok(0));
}

// Missing pieces are listed as runs in file and piece order, bounded by the requested count.
#[test]
fn gaps_list_runs_of_missing_pieces() {
    let dir = Scratch::new("pieces-gaps");
    let data: Vec<u8> = (0..5 * 16_384u32).map(|i| (i % 253) as u8).collect();
    let m = Manifest::new(
        PieceSize::new(16_384).unwrap(),
        vec![file(&["a"], &data), file(&["b"], &data[..16_384])],
    )
    .unwrap();
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&m).unwrap();
    store
        .record(m.id(), &range(2, 1), &data[2 * 16_384..3 * 16_384], None)
        .unwrap();
    let gap = |file, first, count| Gap { file, first, count };
    assert_eq!(
        store.gaps(m.id(), usize::MAX),
        Ok(vec![gap(0, 0, 2), gap(0, 3, 2), gap(1, 0, 1)])
    );
    assert_eq!(store.gaps(m.id(), 1), Ok(vec![gap(0, 0, 2)]));
    assert_eq!(store.missing_count(m.id()), Ok(5));
    assert_eq!(store.gaps(ShareId([9; 32]), 1), Err(Error::NotAvailable));
}

// A store written by an earlier version, one file per piece, is migrated on open: verified pieces move into the sparse
// layout, a wrong one is dropped, and the old files are deleted.
#[test]
fn one_file_per_piece_stores_are_migrated() {
    let dir = Scratch::new("pieces-legacy");
    let (m, data) = (share(), content());
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&m).unwrap();
    drop(store);
    let share_dir = dir.0.join(hex(&m.id().0));
    std::fs::write(share_dir.join("0-0.piece"), &data[..16_384]).unwrap();
    std::fs::write(share_dir.join("0-1.piece"), b"wrong").unwrap();
    let store = Pieces::open(&dir.0, limits()).unwrap();
    assert_eq!(store.missing(m.id()), Ok(vec![(0, 1)]));
    assert!(!share_dir.join("0-0.piece").exists() && !share_dir.join("0-1.piece").exists());
    assert_eq!(store.piece(m.id(), 0, 0), Ok(data[..16_384].to_vec()));
}

// Piece flags across word boundaries: set, clear, count and runs.
#[test]
fn piece_flags_track_runs_across_words() {
    let mut bits = Bits::new(130);
    assert_eq!(bits.missing(), 130);
    for i in 0..128 {
        bits.set(i, true);
    }
    bits.set(200, true);
    assert!(!bits.get(200));
    assert_eq!(bits.gaps().collect::<Vec<_>>(), vec![(128, 2)]);
    bits.set(5, false);
    assert_eq!(bits.gaps().collect::<Vec<_>>(), vec![(5, 1), (128, 2)]);
    assert_eq!(bits.missing(), 3);
    assert_eq!(Bits::new(0).gaps().count(), 0);
}

// FS-16, FS-17: a version 2 range is stored only with a proof that checks against the file's root; a missing, wrong or
// misplaced proof stores nothing; proven pieces from separate ranges assemble the exact file, also after reopening.
#[test]
fn version_2_ranges_need_their_proofs() {
    use crate::modules::file_sharing::manifest::tree::{self, Tree};
    let dir = Scratch::new("pieces-v2");
    let data = tree::tests::file_t();
    let hashes = tree::tests::pieces_t();
    let tree = Tree::build(&hashes);
    let m = Manifest::new_v2(
        PieceSize::new(16_384).unwrap(),
        vec![FileRecord {
            pieces: vec![],
            root: Some(tree.root()),
            ..file(&["t"], &data)
        }],
    )
    .unwrap();
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&m).unwrap();
    let first = &data[..2 * 16_384];
    let proof = |a: u32, n: u32| tree.proof(a, n).unwrap().concat();
    assert_eq!(
        store.record(m.id(), &range(0, 2), first, None),
        Err(Error::Invalid)
    );
    assert_eq!(
        store.record(m.id(), &range(0, 2), first, Some(&proof(2, 2))),
        Err(Error::Invalid)
    );
    let mut flipped = proof(0, 2);
    flipped[0] ^= 1;
    assert_eq!(
        store.record(m.id(), &range(0, 2), first, Some(&flipped)),
        Err(Error::Invalid)
    );
    assert_eq!(store.missing_count(m.id()), Ok(5));
    assert_eq!(
        store.record(m.id(), &range(0, 2), first, Some(&proof(0, 2))),
        Ok(2)
    );
    drop(store);
    let store = Pieces::open(&dir.0, limits()).unwrap();
    assert_eq!(store.missing_count(m.id()), Ok(3));
    assert_eq!(
        store.record(
            m.id(),
            &range(2, 3),
            &data[2 * 16_384..],
            Some(&proof(2, 3))
        ),
        Ok(3)
    );
    let mut assembled = Vec::new();
    store
        .assemble(m.id(), 0, |chunk| {
            assembled.extend_from_slice(chunk);
            Ok(())
        })
        .unwrap();
    assert_eq!(assembled, data);
}
