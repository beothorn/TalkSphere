// Request tests: round trips, forbidden fields, limits and every FS-07 range rejection.
use super::*;
use crate::modules::file_sharing::{
    manifest::{Manifest, PieceSize, codec::tests::file},
    terms::tests::terms,
};

// The FS-02 share: a 16385-byte `a.bin` and an empty file.
fn share() -> Manifest {
    Manifest::new(
        PieceSize::new(16_384).unwrap(),
        vec![file(&["a.bin"], &[1; 16_385]), file(&["empty"], b"")],
    )
    .unwrap()
}

// A range.
fn range(file_index: u32, first_piece: u32, piece_count: u32) -> Range {
    Range {
        file_index,
        first_piece,
        piece_count,
    }
}

// One example per operation.
fn examples() -> Vec<Request> {
    let id = ShareId([3; 32]);
    vec![
        Request::Manifest {
            share_id: id,
            maximum_manifest_bytes: 70,
        },
        Request::Download {
            share_id: id,
            range: range(0, 0, 2),
        },
        Request::Catalog {
            after: None,
            limit: 2,
        },
        Request::Catalog {
            after: Some(id),
            limit: 1,
        },
    ]
}

// Every operation round trips through its value form.
#[test]
fn requests_round_trip() {
    for request in examples() {
        assert_eq!(Request::parse(&request.value()), Ok(request));
    }
}

// A field of another operation, a short ID, a wrong type or an unknown operation is rejected; extensions are ignored.
#[test]
fn malformed_requests_are_rejected() {
    let with = |request: &Request, name: &str, value: Value| {
        let Value::Object(mut fields) = request.value() else {
            unreachable!()
        };
        fields.retain(|(n, _)| n != name);
        fields.push((name.into(), value));
        Request::parse(&Value::Object(fields))
    };
    let all = examples();
    assert_eq!(
        with(&all[0], "fileIndex", Value::Uint32(0)),
        Err(Error::Invalid)
    );
    assert_eq!(
        with(&all[1], "limit", Value::Uint32(1)),
        Err(Error::Invalid)
    );
    assert_eq!(
        with(&all[2], "shareId", Value::Bytes(vec![1; 32])),
        Err(Error::Invalid)
    );
    assert_eq!(
        with(&all[0], "shareId", Value::Bytes(vec![1; 31])),
        Err(Error::Invalid)
    );
    assert_eq!(
        with(&all[1], "fileIndex", Value::Uint64(0)),
        Err(Error::Invalid)
    );
    assert_eq!(
        with(&all[0], "operation", Value::String("probe".into())),
        Err(Error::Invalid)
    );
    assert!(with(&all[0], "x-extension", Value::Bool(true)).is_ok());
    assert_eq!(Request::parse(&Value::Uint32(1)), Err(Error::Invalid));
}

// The manifest bound and catalog page follow the offering: 69 and above the limit are refused (FS-05).
#[test]
fn limits_follow_the_offering() {
    let t = terms();
    let manifest = |maximum_manifest_bytes| {
        Request::Manifest {
            share_id: ShareId([0; 32]),
            maximum_manifest_bytes,
        }
        .check_limits(&t)
    };
    assert_eq!(manifest(70), Ok(()));
    assert_eq!(manifest(32_768), Ok(()));
    assert_eq!(manifest(69), Err(Error::Invalid));
    assert_eq!(manifest(32_769), Err(Error::Invalid));
    let catalog = |limit| Request::Catalog { after: None, limit }.check_limits(&t);
    assert_eq!(catalog(10), Ok(()));
    assert_eq!(catalog(0), Err(Error::Invalid));
    assert_eq!(catalog(11), Err(Error::Invalid));
}

// FS-06 and FS-07: the full file is 16385 bytes and the last piece one byte; invalid indexes, counts, overflow, the bound
// and empty files are refused.
#[test]
fn ranges_are_exact_and_checked() {
    let (m, t) = (share(), terms());
    assert_eq!(range(0, 0, 2).bytes(&m, &t), Ok(16_385));
    assert_eq!(range(0, 0, 1).bytes(&m, &t), Ok(16_384));
    assert_eq!(range(0, 1, 1).bytes(&m, &t), Ok(1));
    for bad in [
        range(2, 0, 1),
        range(0, 2, 1),
        range(0, 0, 0),
        range(0, 1, 2),
        range(0, 1, u32::MAX),
        range(0, u32::MAX, u32::MAX),
        range(1, 0, 1),
        range(u32::MAX, 0, 1),
    ] {
        assert_eq!(bad.bytes(&m, &t), Err(Error::Invalid), "{bad:?}");
    }
    let narrow = Terms {
        maximum_download_bytes: 16_384,
        ..t
    };
    assert_eq!(range(0, 0, 2).bytes(&m, &narrow), Err(Error::Invalid));
    assert_eq!(range(0, 0, 1).bytes(&m, &narrow), Ok(16_384));
}
