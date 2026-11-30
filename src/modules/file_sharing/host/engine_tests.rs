// Engine tests: manifest quotes (FS-05), piece downloads (FS-06, FS-07), catalog paging (FS-10, FS-11) and unavailable shares
// (FS-04).
use super::*;
use crate::modules::{
    discovery::codec::{Body, Record, record::tests::signer},
    file_sharing::{
        manifest::{
            Manifest, PieceSize,
            build::{self, tests::Scratch},
            codec::tests::LIMITS,
        },
        request::Range,
        terms::tests::terms,
    },
    messaging::test_support::FixedClock,
};

/// An engine at time 1000 hosting each given directory tree; returns the share IDs.
pub(crate) fn engine(
    dir: &Scratch,
    sources: &[&Scratch],
) -> (Engine, Vec<ShareId>, Arc<FixedClock>) {
    let clock = Arc::new(FixedClock::at(1000));
    let store = Store::open(
        &dir.0.join("shares"),
        crate::modules::file_sharing::host::store::tests::limits(),
    )
    .unwrap();
    let ids = sources
        .iter()
        .map(|source| {
            let built = build::build(&source.0, PieceSize::new(16_384).unwrap(), LIMITS).unwrap();
            store
                .import(&built.manifest, |i| {
                    built.tree.open(&built.manifest.files()[i].path)
                })
                .unwrap()
        })
        .collect();
    let catalog = Catalog::open(&dir.0.join("records"), 100, &terms()).unwrap();
    let engine = Engine::new(terms(), store, catalog, Arc::new(signer(2)), clock.clone());
    (engine, ids, clock)
}

// A one-file directory with the given content.
fn source(name: &str, content: &[u8]) -> Scratch {
    let dir = Scratch::new(name);
    std::fs::write(dir.0.join("f"), content).unwrap();
    dir
}

// A manifest request.
fn manifest_request(share_id: ShareId, maximum_manifest_bytes: u64) -> Request {
    Request::Manifest {
        share_id,
        maximum_manifest_bytes,
    }
}

// FS-05: the quote states the exact length and price, the result is the exact manifest, and short bounds are refused.
#[test]
fn manifests_are_quoted_exactly() {
    let (dir, src) = (
        Scratch::new("e-manifest"),
        source("e-manifest-src", b"hello"),
    );
    let (engine, ids, _) = engine(&dir, &[&src]);
    let length = engine.store().manifest(ids[0]).unwrap().bytes().len() as u64;
    let request = manifest_request(ids[0], length);
    assert_eq!(
        engine.quote(&request),
        Ok(Quote {
            factor: Some(("manifestBytes", length)),
            price: terms().manifest_price(length).unwrap()
        })
    );
    let Response::Manifest {
        manifest, share_id, ..
    } = engine.answer(&request).unwrap()
    else {
        panic!("manifest")
    };
    assert_eq!(share_id, ids[0]);
    assert_eq!(Manifest::decode(&manifest, LIMITS).unwrap().id(), ids[0]);
    assert_eq!(
        engine.quote(&manifest_request(ids[0], length - 1)),
        Err(Error::Limit)
    );
    assert_eq!(
        engine.quote(&manifest_request(ids[0], 69)),
        Err(Error::Invalid)
    );
}

// FS-04, FS-06 and FS-07: pieces come back exactly with their quoted bytes; unhosted shares and bad ranges are refused.
#[test]
fn downloads_return_exact_pieces() {
    let content: Vec<u8> = (0..16_385u32).map(|i| (i % 7) as u8).collect();
    let (dir, src) = (
        Scratch::new("e-download"),
        source("e-download-src", &content),
    );
    let (engine, ids, _) = engine(&dir, &[&src]);
    let download = |first_piece, piece_count| Request::Download {
        share_id: ids[0],
        range: Range {
            file_index: 0,
            first_piece,
            piece_count,
        },
    };
    assert_eq!(
        engine.quote(&download(0, 2)),
        Ok(Quote {
            factor: Some(("downloadBytes", 16_385)),
            price: 2
        })
    );
    let Response::Download { data, price, .. } = engine.answer(&download(1, 1)).unwrap() else {
        panic!("download")
    };
    assert_eq!((data, price), (content[16_384..].to_vec(), 1));
    assert_eq!(engine.quote(&download(2, 1)), Err(Error::Invalid));
    let unknown = Request::Download {
        share_id: ShareId([9; 32]),
        range: Range {
            file_index: 0,
            first_piece: 0,
            piece_count: 1,
        },
    };
    assert_eq!(engine.quote(&unknown), Err(Error::ShareUnavailable));
    assert_eq!(
        engine.quote(&manifest_request(ShareId([9; 32]), 100)),
        Err(Error::ShareUnavailable)
    );
    // After withdrawal later requests are refused.
    engine.withdraw(ids[0]).unwrap();
    assert_eq!(engine.answer(&download(0, 1)), Err(Error::ShareUnavailable));
}

// FS-10: pages are ordered by share ID after an exclusive cursor, records are current positive host claims, `more` is exact,
// an empty page costs the same, and a withdrawn share disappears.
#[test]
fn catalogs_page_signed_records() {
    let sources: Vec<Scratch> = (0..3u8)
        .map(|n| source(&format!("e-catalog-src{n}"), &[n; 3]))
        .collect();
    let dir = Scratch::new("e-catalog");
    let (engine, mut ids, _) = engine(&dir, &sources.iter().collect::<Vec<_>>());
    ids.sort();
    let page = |after, limit| engine.answer(&Request::Catalog { after, limit }).unwrap();
    let decoded = |response: Response| match response {
        Response::Catalog {
            records,
            more,
            catalog_at,
            price,
        } => {
            assert_eq!((catalog_at, price), (1000, 3));
            let shares: Vec<ShareId> = records
                .iter()
                .map(|bytes| {
                    let record = Record::decode(bytes, 1).unwrap();
                    assert_eq!(record.signer(), engine.local());
                    match record.claim().body {
                        Body::Share {
                            share_id,
                            available: true,
                        } => share_id,
                        _ => panic!("positive share"),
                    }
                })
                .collect();
            (shares, more)
        }
        _ => panic!("catalog"),
    };
    assert_eq!(decoded(page(None, 2)), (ids[..2].to_vec(), true));
    assert_eq!(decoded(page(Some(ids[1]), 2)), (vec![ids[2]], false));
    assert_eq!(decoded(page(Some(ids[2]), 2)), (vec![], false));
    let (removed, negative) = engine.withdraw(ids[0]).unwrap();
    assert!(removed);
    assert!(matches!(
        Record::decode(&negative.unwrap(), 1).unwrap().claim().body,
        Body::Share {
            available: false,
            ..
        }
    ));
    assert_eq!(decoded(page(None, 10)).0, ids[1..].to_vec());
    assert_eq!(engine.record(ids[0]), Err(Error::ShareUnavailable));
}

/// An engine at time 1000 hosting each given tree as a version 2 share, with its version 1 and version 2 terms.
pub(crate) fn engine_v2(
    dir: &Scratch,
    sources: &[&Scratch],
) -> (
    Engine,
    Vec<ShareId>,
    crate::modules::file_sharing::terms::Terms,
) {
    use crate::modules::file_sharing::{manifest::codec::TREE_VERSION, terms::Terms};
    let store = Store::open(
        &dir.0.join("shares"),
        crate::modules::file_sharing::host::store::tests::limits(),
    )
    .unwrap();
    let ids = sources
        .iter()
        .map(|source| {
            let built = build::build_version(
                &source.0,
                PieceSize::new(16_384).unwrap(),
                LIMITS,
                TREE_VERSION,
            )
            .unwrap();
            store
                .import(&built.manifest, |i| {
                    built.tree.open(&built.manifest.files()[i].path)
                })
                .unwrap()
        })
        .collect();
    let catalog = Catalog::open(&dir.0.join("records"), 100, &terms()).unwrap();
    let engine = Engine::new(
        terms(),
        store,
        catalog,
        Arc::new(signer(2)),
        Arc::new(FixedClock::at(1000)),
    );
    let v2 = Terms {
        version: crate::modules::file_sharing::terms::TREE_VERSION,
        ..terms()
    };
    (engine, ids, v2)
}

// FS-17, FS-18: a version 2 share is served only through version 2 terms, where its downloads carry a proof that checks
// against the manifest; through version 1 terms it is share_unavailable, and catalogs list only their own version's shares.
#[test]
fn versions_are_served_apart() {
    let (dir, src) = (
        Scratch::new("engine-v2"),
        source("engine-v2-src", &[7u8; 40_000]),
    );
    let (engine, ids, v2) = engine_v2(&dir, &[&src]);
    let download = Request::Download {
        share_id: ids[0],
        range: Range {
            file_index: 0,
            first_piece: 1,
            piece_count: 1,
        },
    };
    assert_eq!(engine.quote(&download), Err(Error::ShareUnavailable));
    assert_eq!(engine.answer(&download), Err(Error::ShareUnavailable));
    let response = engine.answer_for(&v2, &download).unwrap();
    let manifest = engine.store().manifest(ids[0]).unwrap();
    assert_eq!(
        crate::modules::file_sharing::check::download(&download, &response, &manifest, &v2),
        crate::modules::services::handler::Check::Pass
    );
    let Response::Download { proof, .. } = &response else {
        panic!("not a download");
    };
    assert!(proof.as_ref().is_some_and(|p| !p.is_empty()));
    let catalog = |terms| {
        let Response::Catalog { records, .. } = engine
            .answer_for(
                terms,
                &Request::Catalog {
                    after: None,
                    limit: 8,
                },
            )
            .unwrap()
        else {
            panic!("not a catalog");
        };
        records.len()
    };
    assert_eq!((catalog(&v2), catalog(&terms())), (1, 0));
}
