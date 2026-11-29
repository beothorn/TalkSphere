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
    assert_eq!(store.record(m.id(), &range(0, 1), &data[..16_384]), Ok(1));
    assert_eq!(
        store.assemble(m.id(), 0, |_| Ok(())),
        Err(Error::NotAvailable)
    );
    drop(store);
    let store = Pieces::open(&dir.0, limits()).unwrap();
    assert_eq!(store.missing(m.id()), Ok(vec![(0, 1)]));
    assert_eq!(store.record(m.id(), &range(1, 1), &data[16_384..]), Ok(1));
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
        store.record(m.id(), &range(0, 2), &bad),
        Err(Error::Invalid)
    );
    assert_eq!(store.missing(m.id()), Ok(vec![(0, 1)]));
    assert_eq!(store.record(m.id(), &range(1, 1), b""), Err(Error::Invalid));
    assert_eq!(
        store.record(m.id(), &range(1, 1), &[&data[16_384..], &[0]].concat()),
        Err(Error::Invalid)
    );
    // The matching piece of an over-long answer is still kept, so both pieces are now stored.
    assert_eq!(store.missing(m.id()), Ok(vec![]));
    std::fs::write(store.piece_path(m.id(), 0, 0), b"damaged").unwrap();
    assert_eq!(store.piece(m.id(), 0, 0), Err(Error::Storage));
    assert_eq!(store.missing(m.id()), Ok(vec![(0, 0)]));
    assert_eq!(
        store.record(ShareId([1; 32]), &range(0, 1), &data),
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
    store.record(wrong.id(), &range(0, 2), &data).unwrap();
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
    store.record(m.id(), &range(0, 2), &data).unwrap();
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
