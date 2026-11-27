// Iterative lookup tests (DI-15) over a modelled network of real indexers: referrals are followed nearest first, each query is
// separately priced and bounded, cycles and duplicates are ignored, and budgets stop the lookup.
use super::*;
use crate::modules::{
    discovery::{
        codec::record::tests::{address, signer},
        index::Indexer,
        index::tests::{A, NOW, index, indexer},
        terms::tests::terms,
    },
    messaging::ports::Signer,
};

// A modelled network: each identity's indexer answers directly, a listed identity is unreachable, and every query is recorded.
struct Network {
    indexers: BTreeMap<IdentityId, Indexer>,
    unreachable: BTreeSet<IdentityId>,
    asked: Vec<(IdentityId, u64)>,
    tamper: BTreeSet<IdentityId>,
}

impl Hop for Network {
    // Answer from the candidate's own indexer, charging its exact price when it fits the bound.
    fn query(
        &mut self,
        candidate: &Candidate,
        request: &Request,
        maximum: u64,
    ) -> Result<(Response, Terms, u64), Error> {
        self.asked.push((candidate.identity, maximum));
        if self.unreachable.contains(&candidate.identity) {
            return Err(Error::Unavailable);
        }
        let indexer = self
            .indexers
            .get(&candidate.identity)
            .ok_or(Error::NotAvailable)?;
        let price = request.price(indexer.terms())?;
        if price > maximum {
            return Err(Error::Insufficient);
        }
        let mut response = indexer.answer(request, NOW)?;
        if self.tamper.contains(&candidate.identity)
            && let Response::ResolveIdentity(f, _) = &mut response
        {
            f.records.reverse();
            f.records
                .push(address(&signer(99), 1, 990, 1100).bytes().to_vec());
        }
        Ok((response, *indexer.terms(), price))
    }
}

// Three indexers X → Y → Z refer to each other (Z also back to X, a cycle); only Z holds the target's address record.
fn network() -> (Network, Vec<IdentityId>, Record) {
    let ids: Vec<_> = (1..=3).map(signer).collect();
    let target = signer(50);
    let record = address(&target, 1, 990, 1100);
    let mut indexers = BTreeMap::new();
    for (position, s) in ids.iter().enumerate() {
        let (ix, _) = indexer();
        let next = &ids[(position + 1) % ids.len()];
        ix.remember(address(next, 1, 990, 1100));
        ix.note_indexer(next.identity(), true);
        if position == 2 {
            index(&ix, A, &[&record]).unwrap();
        }
        indexers.insert(s.identity(), ix);
    }
    (
        Network {
            indexers,
            unreachable: BTreeSet::new(),
            asked: Vec::new(),
            tamper: BTreeSet::new(),
        },
        ids.iter().map(|s| s.identity()).collect(),
        record,
    )
}

// Bootstrap at X only.
fn from(ids: &[IdentityId]) -> Vec<Candidate> {
    vec![Candidate {
        identity: ids[0],
        address: None,
    }]
}

// The target is found by following referrals X → Y → Z, each a separately bounded query at its own price of 1.
#[test]
fn referrals_are_followed_to_the_record() {
    let (mut net, ids, record) = network();
    let outcome = run(
        Target::Identity(record.signer()),
        from(&ids),
        Limits::default(),
        Window::from(&terms()),
        NOW,
        &mut net,
    );
    assert_eq!(outcome.stop, Stop::Enough);
    assert_eq!(outcome.records, vec![record]);
    assert_eq!(outcome.spent, 3);
    assert_eq!(net.asked.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ids);
    assert_eq!(
        net.asked.iter().map(|(_, max)| *max).collect::<Vec<_>>(),
        vec![64, 63, 62]
    );
}

// A cycle ends the lookup once every identity was queried once; an empty answer claims nothing global.
#[test]
fn cycles_end_with_an_exhausted_frontier() {
    let (mut net, ids, _) = network();
    let missing = IdentityId([0x77; 32]);
    let outcome = run(
        Target::Identity(missing),
        from(&ids),
        Limits::default(),
        Window::from(&terms()),
        NOW,
        &mut net,
    );
    assert_eq!(outcome.stop, Stop::Exhausted);
    assert!(outcome.records.is_empty());
    assert_eq!(net.asked.len(), 3);
}

// The query and credit budgets stop the lookup, and the remaining credit bound is passed to every query.
#[test]
fn budgets_stop_the_lookup() {
    let (mut net, ids, record) = network();
    let limits = Limits {
        queries: 2,
        ..Limits::default()
    };
    let outcome = run(
        Target::Identity(record.signer()),
        from(&ids),
        limits,
        Window::from(&terms()),
        NOW,
        &mut net,
    );
    assert_eq!((outcome.stop, outcome.spent), (Stop::Queries, 2));
    let (mut net, ids, record) = network();
    let limits = Limits {
        credits: 2,
        ..Limits::default()
    };
    let outcome = run(
        Target::Identity(record.signer()),
        from(&ids),
        limits,
        Window::from(&terms()),
        NOW,
        &mut net,
    );
    assert_eq!((outcome.stop, outcome.spent), (Stop::Credits, 2));
    assert!(outcome.records.is_empty());
}

// An unreachable referral and a tampered answer contribute nothing; the tampered answer is still paid for.
#[test]
fn failures_and_bad_answers_are_skipped() {
    let (mut net, ids, record) = network();
    net.unreachable.insert(ids[1]);
    let outcome = run(
        Target::Identity(record.signer()),
        from(&ids),
        Limits::default(),
        Window::from(&terms()),
        NOW,
        &mut net,
    );
    assert_eq!(outcome.stop, Stop::Exhausted);
    assert!(matches!(
        outcome.visits[1].1,
        Visit::Failed(Error::Unavailable)
    ));
    let (mut net, ids, record) = network();
    net.tamper.insert(ids[2]);
    let outcome = run(
        Target::Identity(record.signer()),
        from(&ids),
        Limits::default(),
        Window::from(&terms()),
        NOW,
        &mut net,
    );
    assert!(outcome.records.is_empty());
    assert!(matches!(outcome.visits[2].1, Visit::Rejected { price: 1 }));
}

// Referrals from one source and the frontier are capped, and a bootstrap list with duplicates queries each identity once.
#[test]
fn frontier_and_referrals_are_capped() {
    let (mut net, ids, record) = network();
    let limits = Limits {
        per_source: 0,
        ..Limits::default()
    };
    let outcome = run(
        Target::Identity(record.signer()),
        from(&ids),
        limits,
        Window::from(&terms()),
        NOW,
        &mut net,
    );
    assert_eq!((outcome.stop, net.asked.len()), (Stop::Exhausted, 1));
    let (mut net, ids, record) = network();
    let twice = vec![from(&ids)[0].clone(), from(&ids)[0].clone()];
    let limits = Limits {
        frontier: 1,
        ..Limits::default()
    };
    let outcome = run(
        Target::Identity(record.signer()),
        twice,
        limits,
        Window::from(&terms()),
        NOW,
        &mut net,
    );
    assert_eq!(outcome.records, vec![record]);
    assert_eq!(net.asked.len(), 3);
}
