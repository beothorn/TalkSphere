// Local check tests (DI-14), index result validation and the retention-check outcome (DI-13 requester side).
use super::*;
use crate::modules::{
    discovery::{
        codec::{
            Claim, ShareId,
            record::tests::{address, share, signer, trust},
        },
        index::tests::{A, NOW, index, indexer},
        response::PlacementEntry,
        terms::tests::terms,
    },
    identity::api::IdentityId,
    messaging::ports::Signer,
};

// The requester window equal to the DI offering's.
fn window() -> Window {
    Window::from(&terms())
}

// Check a result at time 1000 under the DI terms.
fn check(request: &Request, response: &Response) -> Check {
    verify(request, response, &terms(), window(), NOW)
}

// A lookup with generous limits.
fn lookup<T>(target: T) -> Lookup<T> {
    Lookup {
        target,
        record_limit: 10,
        indexer_limit: 10,
    }
}

// Replace the records of an exact lookup result.
fn with_records(response: &Response, records: Vec<Vec<u8>>) -> Response {
    let mut response = response.clone();
    match &mut response {
        Response::ResolveIdentity(f, _) | Response::FindTrust(f, _) => f.records = records,
        Response::LocateShare(f, _) => f.records = records,
        Response::ListTrust { records: r, .. } => *r = records,
        _ => unreachable!(),
    }
    response
}

// DI-14 pass: correct answers of every lookup and listing pass, including empty ones and tied equivocations.
#[test]
fn honest_answers_pass() {
    let (indexer, _) = indexer();
    let (a, h, e) = (signer(1), signer(2), signer(3));
    let s = ShareId([4; 32]);
    let top = address(&a, 2, 995, 1100);
    let twin = Record::sign(
        &a,
        Claim {
            expires_at: 1099,
            ..top.claim().clone()
        },
    )
    .unwrap();
    index(
        &indexer,
        A,
        &[
            &top,
            &twin,
            &share(&h, s, 1, 990, true),
            &trust(&e, a.identity(), 1, 990, 0),
        ],
    )
    .unwrap();
    indexer.remember(address(&h, 1, 990, 1100));
    indexer.note_indexer(h.identity(), true);
    let requests = [
        Request::ResolveIdentity(lookup(a.identity())),
        Request::ResolveIdentity(lookup(IdentityId([9; 32]))),
        Request::LocateShare(lookup(s)),
        Request::FindTrust(lookup(a.identity())),
        Request::ListIdentities {
            after: None,
            limit: 2,
        },
        Request::ListIdentities {
            after: None,
            limit: 100,
        },
        Request::ListTrust {
            after: None,
            limit: 5,
        },
    ];
    for request in requests {
        let response = indexer.answer(&request, NOW).unwrap();
        assert_eq!(check(&request, &response), Check::Pass, "{request:?}");
    }
}

// DI-14 fail: a wrong price, echoed selector or operation, a reordered tie, a superseded or expired record, a record of another
// subject, too many records, a malformed record or candidate, and an inconsistent `more` all fail.
#[test]
fn contradicted_properties_fail() {
    let (indexer, _) = indexer();
    let a = signer(1);
    let top = address(&a, 2, 995, 1100);
    let twin = Record::sign(
        &a,
        Claim {
            expires_at: 1099,
            ..top.claim().clone()
        },
    )
    .unwrap();
    let old = address(&a, 1, 990, 1100);
    index(&indexer, A, &[&top, &twin]).unwrap();
    let request = Request::ResolveIdentity(lookup(a.identity()));
    let good = indexer.answer(&request, NOW).unwrap();
    let Response::ResolveIdentity(found, _) = &good else {
        unreachable!()
    };
    let mut reversed = found.records.clone();
    reversed.reverse();
    let expired = address(&a, 3, 800, 900);
    let stranger = address(&signer(2), 1, 990, 1100);
    let mut damaged = found.records[0].clone();
    *damaged.last_mut().unwrap() ^= 1;
    for records in [
        reversed,
        vec![found.records[0].clone(), old.bytes().to_vec()],
        vec![expired.bytes().to_vec()],
        vec![stranger.bytes().to_vec()],
        vec![damaged],
        vec![found.records[0].clone(); 2],
    ] {
        assert_eq!(check(&request, &with_records(&good, records)), Check::Fail);
    }
    let Response::ResolveIdentity(f, _) = good.clone() else {
        unreachable!()
    };
    assert_eq!(
        check(&request, &Response::ResolveIdentity(f.clone(), 2)),
        Check::Fail
    );
    let other = Found {
        target: IdentityId([9; 32]),
        ..f.clone()
    };
    assert_eq!(
        check(&request, &Response::ResolveIdentity(other, 1)),
        Check::Fail
    );
    assert_eq!(
        check(&request, &Response::FindTrust(f.clone(), 1)),
        Check::Fail
    );
    let tight = Request::ResolveIdentity(Lookup {
        record_limit: 1,
        ..lookup(a.identity())
    });
    assert_eq!(check(&tight, &good), Check::Fail);
    let bad_candidate = Found {
        indexers: vec![Candidate {
            identity: IdentityId([9; 32]),
            address_record: top.bytes().to_vec(),
        }],
        ..f
    };
    assert_eq!(
        check(&request, &Response::ResolveIdentity(bad_candidate, 1)),
        Check::Fail
    );
    let list = Request::ListIdentities {
        after: None,
        limit: 5,
    };
    let short_more = Response::ListIdentities {
        identities: vec![a.identity()],
        more: true,
        price: 2,
    };
    assert_eq!(check(&list, &short_more), Check::Fail);
    let unordered = Response::ListIdentities {
        identities: vec![IdentityId([2; 32]), IdentityId([1; 32])],
        more: false,
        price: 2,
    };
    assert_eq!(check(&list, &unordered), Check::Fail);
    let cursor = Request::ListIdentities {
        after: Some(IdentityId([5; 32])),
        limit: 5,
    };
    let behind = Response::ListIdentities {
        identities: vec![IdentityId([5; 32])],
        more: false,
        price: 2,
    };
    assert_eq!(check(&cursor, &behind), Check::Fail);
}

// DI-14 share and trust specifics: a group of only withdrawals, groups out of distance order, a trust page out of order or a
// non-trust record in a trust page fail.
#[test]
fn share_and_trust_orders_are_enforced() {
    let s = ShareId([4; 32]);
    let (g, k) = (signer(2), signer(3));
    let request = Request::LocateShare(lookup(s));
    let key = keys::share_key(s);
    let mut hosts = [
        (
            keys::distance(g.identity(), key),
            share(&g, s, 1, 990, true),
        ),
        (
            keys::distance(k.identity(), key),
            share(&k, s, 1, 990, true),
        ),
    ];
    hosts.sort_by_key(|(d, _)| *d);
    let answer = |records: Vec<&Record>| {
        Response::LocateShare(
            Found {
                target: s,
                records: records.iter().map(|r| r.bytes().to_vec()).collect(),
                indexers: vec![],
            },
            1,
        )
    };
    assert_eq!(
        check(&request, &answer(vec![&hosts[0].1, &hosts[1].1])),
        Check::Pass
    );
    assert_eq!(
        check(&request, &answer(vec![&hosts[1].1, &hosts[0].1])),
        Check::Fail
    );
    let withdrawn = share(&g, s, 2, 990, false);
    assert_eq!(check(&request, &answer(vec![&withdrawn])), Check::Fail);
    let (e1, e2) = (signer(5), signer(6));
    let mut trusts = [
        trust(&e1, IdentityId([1; 32]), 1, 990, 1),
        trust(&e2, IdentityId([1; 32]), 1, 990, 2),
    ];
    trusts.sort_by_key(|r| r.signer());
    let page = |records: &[&Record]| Response::ListTrust {
        records: records.iter().map(|r| r.bytes().to_vec()).collect(),
        more: false,
        price: 2,
    };
    let list = Request::ListTrust {
        after: None,
        limit: 5,
    };
    assert_eq!(check(&list, &page(&[&trusts[0], &trusts[1]])), Check::Pass);
    assert_eq!(check(&list, &page(&[&trusts[1], &trusts[0]])), Check::Fail);
    assert_eq!(check(&list, &page(&[&withdrawn])), Check::Fail);
}

// An invalid original request cannot be judged, so the outcome is inconclusive rather than a failure.
#[test]
fn unusable_requests_are_inconclusive() {
    let request = Request::ResolveIdentity(Lookup {
        record_limit: 0,
        ..lookup(IdentityId([1; 32]))
    });
    let response = Response::ListIdentities {
        identities: vec![],
        more: false,
        price: 1,
    };
    assert_eq!(check(&request, &response), Check::Inconclusive);
}

// An index result passes when it matches the submitted records exactly and fails on a wrong price, order or storage end.
#[test]
fn index_results_are_validated() {
    let (indexer, _) = indexer();
    let first = address(&signer(1), 1, 990, 1100);
    let second = address(&signer(2), 1, 990, 1020);
    let records = vec![first.bytes().to_vec(), second.bytes().to_vec()];
    let good = index(&indexer, A, &[&first, &second]).unwrap();
    assert_eq!(verify_index(&records, &good, &terms()), Check::Pass);
    let Response::Index {
        accepted_at,
        mut placements,
        price,
    } = good
    else {
        unreachable!()
    };
    assert_eq!(
        verify_index(
            &records,
            &Response::Index {
                accepted_at,
                placements: placements.clone(),
                price: 7
            },
            &terms()
        ),
        Check::Fail
    );
    placements.swap(0, 1);
    assert_eq!(
        verify_index(
            &records,
            &Response::Index {
                accepted_at,
                placements: placements.clone(),
                price
            },
            &terms()
        ),
        Check::Fail
    );
    placements.swap(0, 1);
    placements[1] = PlacementEntry {
        stored_until: 1040,
        ..placements[1]
    };
    assert_eq!(
        verify_index(
            &records,
            &Response::Index {
                accepted_at,
                placements,
                price
            },
            &terms()
        ),
        Check::Fail
    );
    assert_eq!(
        verify_index(
            &[vec![1]],
            &Response::Index {
                accepted_at,
                placements: vec![],
                price
            },
            &terms()
        ),
        Check::Inconclusive
    );
}

// DI-13 requester side: exact timely bytes pass; different bytes or a timely unavailable report fail; a missing or late
// response is inconclusive.
#[test]
fn retention_outcomes_are_exact() {
    let record = address(&signer(1), 1, 990, 1100);
    let other = address(&signer(1), 2, 990, 1100);
    let (bytes, id) = (record.bytes(), record.id());
    assert_eq!(retention(bytes, id, Some(bytes), false, true), Check::Pass);
    assert_eq!(
        retention(bytes, id, Some(other.bytes()), false, true),
        Check::Fail
    );
    assert_eq!(retention(bytes, id, None, true, true), Check::Fail);
    assert_eq!(retention(bytes, id, None, false, true), Check::Inconclusive);
    assert_eq!(
        retention(bytes, id, Some(bytes), false, false),
        Check::Inconclusive
    );
    assert_eq!(retention(bytes, id, None, true, false), Check::Inconclusive);
    assert_eq!(
        retention(bytes, other.id(), Some(bytes), false, true),
        Check::Fail
    );
    assert!(signer(1).identity() == record.signer());
}
