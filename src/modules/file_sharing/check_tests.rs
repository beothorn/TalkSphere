// Local check tests (FS-08, FS-11, FS-12) over answers of a real engine and every violated property.
use super::*;
use crate::modules::{
    discovery::codec::{Claim, Record, record::tests::signer},
    file_sharing::{
        host::engine::tests::engine, manifest::build::tests::Scratch, terms::tests::terms,
    },
};

// A fixture engine hosting two shares; returns the engine's directory guards, engine and share IDs.
fn fixture(
    name: &str,
) -> (
    Scratch,
    Vec<Scratch>,
    crate::modules::file_sharing::host::Engine,
    Vec<ShareId>,
) {
    let dir = Scratch::new(name);
    let sources: Vec<Scratch> = (0..2u8)
        .map(|n| {
            let s = Scratch::new(&format!("{name}-src{n}"));
            let content: Vec<u8> = (0..16_385u32)
                .map(|i| ((i % 251) as u8).wrapping_add(n))
                .collect();
            std::fs::write(s.0.join("f"), content).unwrap();
            s
        })
        .collect();
    let (engine, mut ids, _) = engine(&dir, &sources.iter().collect::<Vec<_>>());
    ids.sort();
    (dir, sources, engine, ids)
}

// Run a request and return the request and its response.
fn run(
    engine: &crate::modules::file_sharing::host::Engine,
    request: Request,
) -> (Request, Response) {
    let response = engine.answer(&request).unwrap();
    (request, response)
}

// FS-12: correct results of each operation pass.
#[test]
fn correct_results_pass() {
    let (_d, _s, engine, ids) = fixture("c-pass");
    let t = terms();
    let (m_request, m_response) = run(
        &engine,
        Request::Manifest {
            share_id: ids[0],
            maximum_manifest_bytes: 4096,
        },
    );
    assert_eq!(manifest(&m_request, &m_response, &t, 16), Check::Pass);
    let m = engine.store().manifest(ids[0]).unwrap();
    let (d_request, d_response) = run(
        &engine,
        Request::Download {
            share_id: ids[0],
            range: Range {
                file_index: 0,
                first_piece: 0,
                piece_count: 2,
            },
        },
    );
    assert_eq!(download(&d_request, &d_response, &m, &t), Check::Pass);
    let (c_request, c_response) = run(
        &engine,
        Request::Catalog {
            after: None,
            limit: 2,
        },
    );
    assert_eq!(
        catalog(&c_request, &c_response, &t, engine.local()),
        Check::Pass
    );
}

// FS-08 and FS-12: a corrupted byte, swapped pieces, wrong metadata, length, price or manifest fail; missing requirements
// are inconclusive.
#[test]
fn violated_retrievals_fail() {
    let (_d, _s, engine, ids) = fixture("c-retrieval");
    let t = terms();
    let m = engine.store().manifest(ids[0]).unwrap();
    let range = Range {
        file_index: 0,
        first_piece: 0,
        piece_count: 2,
    };
    let (request, response) = run(
        &engine,
        Request::Download {
            share_id: ids[0],
            range,
        },
    );
    let Response::Download { data, price, .. } = response.clone() else {
        unreachable!()
    };
    let with = |data: Vec<u8>, range: Range, price: u64, share_id: ShareId| Response::Download {
        proof: None,
        share_id,
        range,
        data,
        price,
    };
    let mut corrupt = data.clone();
    corrupt[3] ^= 1;
    let mut swapped = data[16_384..].to_vec();
    swapped.extend(&data[..16_384]);
    for bad in [
        with(corrupt, range, price, ids[0]),
        with(swapped, range, price, ids[0]),
        with(data[..100].to_vec(), range, price, ids[0]),
        with(
            data.clone(),
            Range {
                first_piece: 1,
                ..range
            },
            price,
            ids[0],
        ),
        with(data.clone(), range, price + 1, ids[0]),
        with(data.clone(), range, price, ids[1]),
        Response::Catalog {
            catalog_at: 1000,
            records: vec![],
            more: false,
            price,
        },
    ] {
        assert_eq!(download(&request, &bad, &m, &t), Check::Fail);
    }
    let other = engine.store().manifest(ids[1]).unwrap();
    assert_eq!(
        download(&request, &response, &other, &t),
        Check::Inconclusive
    );
    assert_eq!(
        download(
            &Request::Catalog {
                after: None,
                limit: 1
            },
            &response,
            &m,
            &t
        ),
        Check::Inconclusive
    );
    let (request, response) = run(
        &engine,
        Request::Manifest {
            share_id: ids[0],
            maximum_manifest_bytes: 4096,
        },
    );
    let Response::Manifest {
        manifest: bytes,
        price,
        ..
    } = response
    else {
        unreachable!()
    };
    let mut changed = bytes.clone();
    *changed.last_mut().unwrap() ^= 1;
    for bad in [
        Response::Manifest {
            share_id: ids[0],
            manifest: changed,
            price,
        },
        Response::Manifest {
            share_id: ids[1],
            manifest: bytes.clone(),
            price,
        },
        Response::Manifest {
            share_id: ids[0],
            manifest: bytes.clone(),
            price: price + 1,
        },
        Response::Manifest {
            share_id: ids[0],
            manifest: vec![],
            price,
        },
    ] {
        assert_eq!(manifest(&request, &bad, &t, 16), Check::Fail);
    }
    let good = Response::Manifest {
        share_id: ids[0],
        manifest: bytes.clone(),
        price,
    };
    assert_eq!(manifest(&request, &good, &t, 0), Check::Inconclusive);
    let short = Request::Manifest {
        share_id: ids[0],
        maximum_manifest_bytes: 69,
    };
    assert_eq!(manifest(&short, &good, &t, 16), Check::Inconclusive);
    // A correctly hashed but non-canonical value is a failure: the hash of arbitrary bytes equals no valid manifest.
    let junk = b"CR2SEPFSjunk".repeat(8);
    let junk_id = ShareId(hash::sha256(&junk, junk.len()).unwrap());
    let junk_request = Request::Manifest {
        share_id: junk_id,
        maximum_manifest_bytes: 4096,
    };
    let junk_price = t.manifest_price(junk.len() as u64).unwrap();
    assert_eq!(
        manifest(
            &junk_request,
            &Response::Manifest {
                share_id: junk_id,
                manifest: junk,
                price: junk_price
            },
            &t,
            16
        ),
        Check::Fail
    );
}

// FS-11: records of another signer, negative, expired, issued too far ahead, long-lived, damaged, duplicated or unordered
// records, a violated cursor or limit, an inconsistent `more` and a wrong price fail.
#[test]
fn violated_catalogs_fail() {
    let (_d, _s, engine, ids) = fixture("c-catalog");
    let t = terms();
    let (request, response) = run(
        &engine,
        Request::Catalog {
            after: None,
            limit: 2,
        },
    );
    let Response::Catalog { records, .. } = response else {
        unreachable!()
    };
    let page = |records: Vec<Vec<u8>>, more: bool| Response::Catalog {
        catalog_at: 1000,
        records,
        more,
        price: 3,
    };
    let signed = |seed: u8, share: ShareId, issued: u64, expires: u64, available: bool| {
        Record::sign(
            &signer(seed),
            Claim {
                sequence: 1,
                issued_at: issued,
                expires_at: expires,
                body: Body::Share {
                    share_id: share,
                    available,
                },
            },
        )
        .unwrap()
        .bytes()
        .to_vec()
    };
    for bad in [
        vec![signed(7, ids[0], 990, 1100, true)],
        vec![signed(2, ids[0], 990, 1100, false)],
        vec![signed(2, ids[0], 800, 999, true)],
        vec![signed(2, ids[0], 1006, 1100, true)],
        vec![signed(2, ids[0], 990, 1191, true)],
        vec![b"x".to_vec()],
        vec![records[1].clone(), records[0].clone()],
        vec![records[0].clone(), records[0].clone()],
        vec![records[0].clone(), records[1].clone(), records[0].clone()],
    ] {
        assert_eq!(
            catalog(&request, &page(bad, false), &t, engine.local()),
            Check::Fail
        );
    }
    assert_eq!(
        catalog(&request, &page(records.clone(), false), &t, engine.local()),
        Check::Pass
    );
    assert_eq!(
        catalog(
            &request,
            &page(vec![records[0].clone()], true),
            &t,
            engine.local()
        ),
        Check::Fail
    );
    let cursor = Request::Catalog {
        after: Some(ids[0]),
        limit: 2,
    };
    assert_eq!(
        catalog(
            &cursor,
            &page(vec![records[0].clone()], false),
            &t,
            engine.local()
        ),
        Check::Fail
    );
    let wrong_price = Response::Catalog {
        catalog_at: 1000,
        records: vec![],
        more: false,
        price: 2,
    };
    assert_eq!(
        catalog(&request, &wrong_price, &t, engine.local()),
        Check::Fail
    );
    assert_eq!(
        catalog(&request, &page(records, false), &t, IdentityId([9; 32])),
        Check::Fail
    );
    let bad_limit = Request::Catalog {
        after: None,
        limit: 0,
    };
    assert_eq!(
        catalog(&bad_limit, &page(vec![], false), &t, engine.local()),
        Check::Inconclusive
    );
}
