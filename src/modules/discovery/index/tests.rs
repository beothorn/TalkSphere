// Indexer engine tests: atomic paid indexing (DI-05), retained placements versus supersession (DI-06), exact lookups (DI-07 to
// DI-10), listings (DI-11, DI-12) and retention-check entitlement (DI-13 provider side).
use super::*;
use crate::modules::{
    discovery::{
        codec::{
            Claim, ShareId,
            record::tests::{address, share, signer, trust},
        },
        request::{Lookup, TrustCursor},
        terms::tests::{PROVIDER, terms},
    },
    messaging::{
        ports::Signer,
        test_support::{FixedClock, SequenceEntropy},
    },
};

/// The DI fixture time.
pub(crate) const NOW: u64 = 1000;
/// The requester A of the DI fixtures.
pub(crate) const A: IdentityId = IdentityId([0xa0; 32]);

/// A volatile indexer at time 1000 under the DI fixture terms, and its clock.
pub(crate) fn indexer() -> (Indexer, Arc<FixedClock>) {
    indexer_with(store::Limits::default())
}

/// A volatile indexer with explicit store limits.
pub(crate) fn indexer_with(limits: store::Limits) -> (Indexer, Arc<FixedClock>) {
    let clock = Arc::new(FixedClock::at(NOW));
    let indexer = Indexer::new(
        PROVIDER,
        "discovery-standard".into(),
        terms(),
        Store::volatile(limits),
        Cache::new(cache::Limits::default()),
        clock.clone(),
        Arc::new(SequenceEntropy::new(1)),
    );
    (indexer, clock)
}

/// Plan, identify and commit a batch at time 1000.
pub(crate) fn index(
    indexer: &Indexer,
    requester: IdentityId,
    records: &[&Record],
) -> Result<Response, Error> {
    let bytes: Vec<Vec<u8>> = records.iter().map(|r| r.bytes().to_vec()).collect();
    let plan = indexer.plan_index(requester, &bytes, NOW)?;
    let ids = indexer.new_index_ids(plan.records.len())?;
    indexer.commit_index(requester, &ids, &plan, NOW)
}

// An exact lookup with generous limits.
fn lookup<T>(target: T) -> Lookup<T> {
    Lookup {
        target,
        record_limit: 10,
        indexer_limit: 10,
    }
}

// The record bytes of an answer.
fn records(response: Response) -> Vec<Vec<u8>> {
    match response {
        Response::ResolveIdentity(f, _) | Response::FindTrust(f, _) => f.records,
        Response::LocateShare(f, _) => f.records,
        Response::ListTrust { records, .. } => records,
        _ => panic!("an answer with records"),
    }
}

// DI-05: a two-record batch by A, including a record signed by C, costs 8, keeps submitted order, has distinct random IDs and
// stores until min(expiresAt, acceptedAt + 40); a record expiring at 1020 is stored until 1020.
#[test]
fn a_valid_batch_is_accepted_atomically() {
    let (indexer, _) = indexer();
    let c = signer(3);
    let first = address(&signer(1), 1, 990, 1100);
    let second = trust(&c, IdentityId([9; 32]), 1, 990, 5);
    let Response::Index {
        accepted_at,
        placements,
        price,
    } = index(&indexer, A, &[&first, &second]).unwrap()
    else {
        panic!("an index result")
    };
    assert_eq!((accepted_at, price), (1000, 8));
    assert_eq!(
        placements.iter().map(|p| p.record_id).collect::<Vec<_>>(),
        vec![first.id(), second.id()]
    );
    assert_ne!(placements[0].index_id, placements[1].index_id);
    assert!(placements.iter().all(|p| p.stored_until == 1040));
    let short = address(&signer(2), 1, 990, 1020);
    let Response::Index { placements, .. } = index(&indexer, A, &[&short]).unwrap() else {
        panic!("an index result")
    };
    assert_eq!(placements[0].stored_until, 1020);
}

// DI-05 failures: a duplicate record ID, one bad signature, too many records or bytes, a record that is not current and a
// failed durable write leave no placement at all.
#[test]
fn an_invalid_batch_leaves_nothing() {
    let (indexer, _) = indexer();
    let good = address(&signer(1), 1, 990, 1100);
    let mut damaged = good.bytes().to_vec();
    *damaged.last_mut().unwrap() ^= 1;
    let expired = address(&signer(2), 1, 800, 900);
    for batch in [
        vec![good.bytes().to_vec(), good.bytes().to_vec()],
        vec![good.bytes().to_vec(), damaged],
        vec![good.bytes().to_vec(); 101],
        vec![expired.bytes().to_vec()],
        vec![],
    ] {
        assert!(indexer.plan_index(A, &batch, NOW).is_err());
    }
    let plan = indexer
        .plan_index(A, &[good.bytes().to_vec()], NOW)
        .unwrap();
    let ids = indexer.new_index_ids(1).unwrap();
    indexer.store().fail_writes(true);
    assert_eq!(
        indexer.commit_index(A, &ids, &plan, NOW),
        Err(Error::Storage)
    );
    assert!(indexer.store().active(NOW).is_empty());
    indexer.store().fail_writes(false);
    // Committing again after the failure succeeds once, and a repeated commit is recognized without a second placement.
    let first = indexer.commit_index(A, &ids, &plan, NOW).unwrap();
    assert_eq!(indexer.commit_index(A, &ids, &plan, NOW), Ok(first));
    assert_eq!(indexer.store().active(NOW).len(), 1);
    // A decision time at which the record is no longer current refuses the commit.
    let other = indexer.new_index_ids(1).unwrap();
    assert_eq!(
        indexer.commit_index(A, &other, &plan, 1100),
        Err(Error::Invalid)
    );
}

// DI-06: a newer record supersedes an older one for lookup, while the older placement keeps its exact bytes until storedUntil,
// and paying twice for the same bytes creates two independent placements.
#[test]
fn placements_survive_supersession() {
    let (indexer, _) = indexer();
    let a = signer(1);
    let old = address(&a, 1, 990, 1100);
    let new = address(&a, 2, 990, 1100);
    let Response::Index { placements, .. } = index(&indexer, A, &[&old]).unwrap() else {
        panic!("an index result")
    };
    index(&indexer, A, &[&new]).unwrap();
    let answer = indexer
        .answer(&Request::ResolveIdentity(lookup(a.identity())), NOW)
        .unwrap();
    assert_eq!(records(answer), vec![new.bytes().to_vec()]);
    let p = placements[0];
    assert_eq!(
        indexer.evidence(A, p.index_id, p.record_id, NOW),
        Ok(old.bytes().to_vec())
    );
    index(&indexer, A, &[&old]).unwrap();
    assert_eq!(indexer.store().active(NOW).len(), 3);
}

// DI-07: resolve returns only the latest record, all tied latest records in record-ID order, and refuses a record limit that
// would hide part of a tie.
#[test]
fn identity_lookups_expose_equivocation() {
    let (indexer, _) = indexer();
    let a = signer(1);
    let records_of = |limit| {
        indexer.answer(
            &Request::ResolveIdentity(Lookup {
                target: a.identity(),
                record_limit: limit,
                indexer_limit: 1,
            }),
            NOW,
        )
    };
    index(
        &indexer,
        A,
        &[&address(&a, 1, 999, 1100), &address(&a, 2, 990, 1100)],
    )
    .unwrap();
    let top = address(&a, 2, 995, 1100);
    index(&indexer, A, &[&top]).unwrap();
    assert_eq!(records(records_of(1).unwrap()), vec![top.bytes().to_vec()]);
    let twin = Record::sign(
        &a,
        Claim {
            expires_at: 1099,
            ..top.claim().clone()
        },
    )
    .unwrap();
    index(&indexer, A, &[&twin]).unwrap();
    let mut expected = [top.clone(), twin];
    expected.sort_by_key(Record::id);
    assert_eq!(
        records(records_of(2).unwrap()),
        expected
            .iter()
            .map(|r| r.bytes().to_vec())
            .collect::<Vec<_>>()
    );
    assert_eq!(records_of(1), Err(Error::Limit));
    // An identity with no current record is a paid empty answer.
    let empty = indexer
        .answer(&Request::ResolveIdentity(lookup(IdentityId([5; 32]))), NOW)
        .unwrap();
    assert_eq!(empty.price(), 1);
    assert!(records(empty).is_empty());
}

// DI-08: a withdrawn host is omitted, a tied positive and negative pair is returned as a conflict, groups are ordered by distance
// from the share key, a first group too large is refused and a later group that does not fit is omitted whole.
#[test]
fn share_lookups_return_complete_host_groups() {
    let (indexer, _) = indexer();
    let s = ShareId([4; 32]);
    let (h, g, k) = (signer(1), signer(2), signer(3));
    index(
        &indexer,
        A,
        &[&share(&h, s, 1, 990, true), &share(&h, s, 2, 990, false)],
    )
    .unwrap();
    let locate = |limit| {
        indexer.answer(
            &Request::LocateShare(Lookup {
                target: s,
                record_limit: limit,
                indexer_limit: 1,
            }),
            NOW,
        )
    };
    assert!(records(locate(10).unwrap()).is_empty());
    let g_yes = share(&g, s, 1, 990, true);
    let g_no = share(&g, s, 1, 990, false);
    let k_yes = share(&k, s, 1, 990, true);
    index(&indexer, A, &[&g_yes, &g_no, &k_yes]).unwrap();
    let key = crate::modules::discovery::keys::share_key(s);
    let mut groups = [
        (
            crate::modules::discovery::keys::distance(g.identity(), key),
            {
                let mut pair = [g_yes.clone(), g_no.clone()];
                pair.sort_by_key(Record::id);
                pair.to_vec()
            },
        ),
        (
            crate::modules::discovery::keys::distance(k.identity(), key),
            vec![k_yes.clone()],
        ),
    ];
    groups.sort_by_key(|(d, _)| *d);
    let expected: Vec<Vec<u8>> = groups
        .iter()
        .flat_map(|(_, g)| g.iter().map(|r| r.bytes().to_vec()))
        .collect();
    assert_eq!(records(locate(3).unwrap()), expected);
    // Only complete groups fit: the first group's size returns exactly it, one less than both omits the second whole, and a
    // limit below the first group is refused when that group is the tied pair.
    let first = groups[0].1.len() as u32;
    assert_eq!(
        records(locate(first).unwrap()),
        expected[..first as usize].to_vec()
    );
    assert_eq!(
        records(locate(2).unwrap()).len(),
        if first == 2 { 2 } else { 1 }
    );
    if first == 2 {
        assert_eq!(locate(1), Err(Error::Limit));
    } else {
        assert_eq!(records(locate(1).unwrap()), expected[..1].to_vec());
    }
}

// DI-09: only the exact subject's latest records, ordered by evaluator then record ID, in complete groups; zero scores stay;
// an absent subject is an empty paid answer.
#[test]
fn trust_lookups_never_combine_scores() {
    let (indexer, _) = indexer();
    let subject = IdentityId([7; 32]);
    let (e1, e2) = (signer(1), signer(2));
    let zero = trust(&e1, subject, 1, 990, 0);
    let high = trust(&e2, subject, 1, 990, 1_000_000_000);
    let other = trust(&e2, IdentityId([8; 32]), 1, 990, 5);
    index(&indexer, A, &[&zero, &high, &other]).unwrap();
    let mut expected = [(e1.identity(), &zero), (e2.identity(), &high)];
    expected.sort_by_key(|(e, _)| *e);
    let answer = indexer
        .answer(&Request::FindTrust(lookup(subject)), NOW)
        .unwrap();
    assert_eq!(answer.price(), 1);
    assert_eq!(
        records(answer),
        expected
            .iter()
            .map(|(_, r)| r.bytes().to_vec())
            .collect::<Vec<_>>()
    );
    let absent = indexer
        .answer(&Request::FindTrust(lookup(IdentityId([1; 32]))), NOW)
        .unwrap();
    assert!(records(absent).is_empty());
}

// DI-10: candidate indexers are believed indexers with current address records, ordered by distance from the key, with an
// equivocating candidate's two records together; a limit of one refuses that group and a limit of two omits the next one.
#[test]
fn candidates_are_complete_groups_by_distance() {
    let (indexer, _) = indexer();
    let (c, d) = (signer(1), signer(2));
    let c1 = address(&c, 1, 990, 1100);
    let c2 = Record::sign(
        &c,
        Claim {
            expires_at: 1099,
            ..c1.claim().clone()
        },
    )
    .unwrap();
    let d1 = address(&d, 1, 990, 1100);
    for record in [&c1, &c2, &d1] {
        indexer.remember((*record).clone());
    }
    indexer.note_indexer(c.identity(), true);
    indexer.note_indexer(d.identity(), true);
    // Target the key equal to C's ID so C is nearest.
    let candidates = |limit| match indexer.answer(
        &Request::ResolveIdentity(Lookup {
            target: c.identity(),
            record_limit: 10,
            indexer_limit: limit,
        }),
        NOW,
    )? {
        Response::ResolveIdentity(f, _) => Ok(f.indexers),
        _ => unreachable!(),
    };
    let all = candidates(3).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all[..2].iter().all(|e| e.identity == c.identity()));
    let ids: Vec<RecordId> = all[..2]
        .iter()
        .map(|e| Record::decode(&e.address_record, 16).unwrap().id())
        .collect();
    let mut tied = [c1.id(), c2.id()];
    tied.sort();
    assert_eq!(ids, tied);
    assert_eq!(all[2].identity, d.identity());
    assert_eq!(candidates(1), Err(Error::Limit));
    assert_eq!(candidates(2).unwrap().len(), 2);
    // An identity no longer believed to offer Discovery is not a candidate.
    indexer.note_indexer(d.identity(), false);
    assert_eq!(candidates(3).unwrap().len(), 2);
}

// DI-11: known identities from records and observations page in byte order with an exclusive cursor and the immediate `more`
// rule, costing 2 even when empty.
#[test]
fn identities_page_with_an_exclusive_cursor() {
    let (indexer, _) = indexer();
    let a = signer(1);
    let subject = IdentityId([0xee; 32]);
    index(&indexer, A, &[&trust(&a, subject, 1, 990, 1)]).unwrap();
    indexer.observe(IdentityId([0x01; 32]));
    let mut known = [a.identity(), subject, IdentityId([0x01; 32])];
    known.sort();
    let list = |after, limit| match indexer
        .answer(&Request::ListIdentities { after, limit }, NOW)
        .unwrap()
    {
        Response::ListIdentities {
            identities,
            more,
            price,
        } => (identities, more, price),
        _ => unreachable!(),
    };
    assert_eq!(list(None, 2), (known[..2].to_vec(), true, 2));
    assert_eq!(list(Some(known[1]), 2), (vec![known[2]], false, 2));
    assert_eq!(list(Some(known[2]), 2), (vec![], false, 2));
}

// DI-12: tied trust records span pages through the full three-part cursor without omission or duplicate, and are never filtered
// by score.
#[test]
fn trust_lists_page_through_ties() {
    let (indexer, _) = indexer();
    let e = signer(1);
    let subject = IdentityId([2; 32]);
    let r1 = trust(&e, subject, 1, 990, 0);
    let r2 = trust(&e, subject, 1, 990, 1_000_000_000);
    let later = trust(&e, IdentityId([3; 32]), 1, 990, 7);
    index(&indexer, A, &[&r1, &r2, &later]).unwrap();
    let mut seen = Vec::new();
    let mut after: Option<TrustCursor> = None;
    loop {
        let Response::ListTrust { records, more, .. } = indexer
            .answer(&Request::ListTrust { after, limit: 1 }, NOW)
            .unwrap()
        else {
            unreachable!()
        };
        let record = Record::decode(&records[0], 16).unwrap();
        let crate::modules::discovery::codec::Body::Trust { subject, .. } = record.claim().body
        else {
            unreachable!()
        };
        after = Some(TrustCursor {
            evaluator: record.signer(),
            subject,
            record: record.id(),
        });
        seen.push(record.id());
        if !more {
            break;
        }
    }
    let mut tied = [r1.id(), r2.id()];
    tied.sort();
    let expected_subject_order = subject < IdentityId([3; 32]);
    assert!(expected_subject_order);
    assert_eq!(seen, vec![tied[0], tied[1], later.id()]);
}

// DI-13 provider side: only the owner, with the matching record ID, before storedUntil, is entitled; lost bytes are reported as
// RecordUnavailable, distinct from an unknown placement.
#[test]
fn retention_evidence_requires_entitlement() {
    let (indexer, _) = indexer();
    let record = address(&signer(1), 1, 990, 1100);
    let Response::Index { placements, .. } = index(&indexer, A, &[&record]).unwrap() else {
        unreachable!()
    };
    let p = placements[0];
    assert_eq!(
        indexer.evidence(A, p.index_id, p.record_id, NOW),
        Ok(record.bytes().to_vec())
    );
    let b = IdentityId([0xb0; 32]);
    for (who, id, record_id, at) in [
        (b, p.index_id, p.record_id, NOW),
        (A, p.index_id, RecordId([0; 32]), NOW),
        (A, p.index_id, p.record_id, 1040),
        (A, IndexId([0; 32]), p.record_id, NOW),
    ] {
        assert_eq!(
            indexer.evidence(who, id, record_id, at),
            Err(Error::NotAvailable)
        );
    }
    indexer.store().lose(p.index_id);
    assert_eq!(
        indexer.evidence(A, p.index_id, p.record_id, NOW),
        Err(Error::RecordUnavailable)
    );
}
