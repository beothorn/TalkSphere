// Manifest codec tests: the pinned 70-byte vector (FS-01) and every mutation rejection of FS-03.
use super::*;
use crate::modules::{file_sharing::manifest::path::tests::path, messaging::file_io::hex};

/// Generous test limits.
pub(crate) const LIMITS: Limits = Limits {
    bytes: 32_768,
    files: 16,
};

/// SHA-256 of `bytes`.
pub(crate) fn digest(bytes: &[u8]) -> [u8; 32] {
    hash::sha256(bytes, bytes.len()).unwrap()
}

/// A file record for in-memory content cut into 16384-byte pieces.
pub(crate) fn file(components: &[&str], content: &[u8]) -> FileRecord {
    FileRecord {
        path: path(components),
        size: content.len() as u64,
        pieces: content.chunks(16_384).map(digest).collect(),
        hash: digest(content),
    }
}

// The smallest manifest of the specification: piece size 16384 and one empty file `a`.
fn vector() -> Manifest {
    Manifest::new(PieceSize::new(16_384).unwrap(), vec![file(&["a"], b"")]).unwrap()
}

// FS-01: the 70 bytes and the share ID match the specification exactly, and decoding reads them back.
#[test]
fn the_pinned_vector_is_exact() {
    let manifest = vector();
    assert_eq!(
        hex(manifest.bytes()),
        "4352325345504653010000400000000001000000010000000161000000000000000000000000\
         e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
            .replace(char::is_whitespace, "")
    );
    assert_eq!(manifest.bytes().len(), 70);
    assert_eq!(
        hex(&manifest.id().0),
        "8faf21bb74074d60be59a2b014739ba4fc9bc194bdc40396cf4bdc3c35a1fbd1"
    );
    let decoded = Manifest::decode(manifest.bytes(), LIMITS).unwrap();
    assert_eq!(decoded, manifest);
    assert_eq!(decoded.files()[0].pieces.len(), 0);
}

// A two-file share round trips, and any change to a path, size, content or piece size gives another share ID.
#[test]
fn share_ids_commit_to_everything() {
    let content = vec![7u8; 16_385];
    let share = Manifest::new(
        PieceSize::new(16_384).unwrap(),
        vec![file(&["a.bin"], &content), file(&["empty"], b"")],
    )
    .unwrap();
    assert_eq!(share.files()[0].pieces.len(), 2);
    assert_eq!(Manifest::decode(share.bytes(), LIMITS), Ok(share.clone()));
    let mut other = share.files().to_vec();
    other[1].path = path(&["empty2"]);
    assert_ne!(
        Manifest::new(share.piece_size(), other).unwrap().id(),
        share.id()
    );
    let bigger = Manifest::new(
        PieceSize::new(32_768).unwrap(),
        vec![
            FileRecord {
                pieces: vec![digest(&content)],
                ..file(&["a.bin"], &content)
            },
            file(&["empty"], b""),
        ],
    )
    .unwrap();
    assert_ne!(bigger.id(), share.id());
}

// FS-03: wrong magic or version, bad piece sizes, no files, unsorted or conflicting records, wrong piece counts,
// truncation at every length, trailing bytes and limits are all refused, and nothing is reordered.
#[test]
fn mutated_manifests_are_refused() {
    let good = vector().bytes().to_vec();
    let decode = |bytes: &[u8]| Manifest::decode(bytes, LIMITS);
    for length in 0..good.len() {
        assert!(decode(&good[..length]).is_err(), "{length}");
    }
    assert_eq!(
        decode(&[good.clone(), vec![0]].concat()),
        Err(Error::Invalid)
    );
    for (index, value) in [(0, b'X'), (8, 2), (11, 0x41), (16, 0), (20, 0), (24, 0)] {
        let mut bytes = good.clone();
        bytes[index] = value;
        assert!(decode(&bytes).is_err(), "byte {index}");
    }
    // A component count and a component length far beyond the input are refused without allocation.
    let mut huge = good.clone();
    huge[17..21].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(decode(&huge), Err(Error::Invalid));
    assert_eq!(
        Manifest::decode(
            &good,
            Limits {
                bytes: 69,
                files: 1
            }
        ),
        Err(Error::Limit)
    );
    assert_eq!(
        Manifest::decode(
            &good,
            Limits {
                bytes: 100,
                files: 0
            }
        ),
        Err(Error::Limit)
    );
    let two = |first: &str, second: &str| {
        Manifest::new(
            PieceSize::new(16_384).unwrap(),
            vec![file(&[first], b""), file(&[second], b"")],
        )
    };
    assert!(two("a", "b").is_ok());
    assert_eq!(two("b", "a"), Err(Error::Invalid));
    assert_eq!(two("a", "a"), Err(Error::Invalid));
    // Swapping two valid records in the bytes is refused rather than repaired.
    let ordered = two("a", "b").unwrap();
    let mut swapped = ordered.bytes().to_vec();
    let a = swapped.iter().position(|b| *b == b'a').unwrap();
    let b = swapped.iter().rposition(|b| *b == b'b').unwrap();
    swapped.swap(a, b);
    assert_eq!(decode(&swapped), Err(Error::Invalid));
    assert_eq!(
        Manifest::new(PieceSize::new(16_384).unwrap(), vec![]),
        Err(Error::Invalid)
    );
    let wrong = FileRecord {
        pieces: vec![[0; 32]],
        ..file(&["a"], b"")
    };
    assert_eq!(
        Manifest::new(PieceSize::new(16_384).unwrap(), vec![wrong]),
        Err(Error::Invalid)
    );
}
