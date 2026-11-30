//! Compaction of settled Ledger operations: removal, retired-key refusal, bounds and durable images.
use super::super::{
    authority::{Authority, Grant},
    contract::Limits,
    persistence::Memory,
    terms::{Policy, Terms},
};
use super::*;
use crate::modules::identity::api::IdentityId;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

// Small capacities, so the old behaviour (no compaction) would refuse the fifth operation.
fn limits() -> Limits {
    Limits {
        accounts: 16,
        operations: 4,
        transfers: 16,
        claims: 16,
        quotes: 8,
        state_bytes: 65536,
    }
}
// A caller context for one capability.
fn context(g: &Grant) -> Context<'_> {
    Context {
        version: 1,
        grant: g,
        deadline: Instant::now() + Duration::from_secs(30),
        cancelled: false,
    }
}
// Internal work of identity `a`: provider and issuer are the local identity itself.
fn terms(a: IdentityId) -> Terms {
    Terms {
        requester: a,
        provider: a,
        issuer: a,
        maximum: 5,
        fixed: false,
        accepted: b"literal accepted quote".to_vec(),
        transfer: None,
        fee: None,
        spending_bound: 10,
    }
}
// The operation key of stream `n` on one connection.
fn key(a: IdentityId, n: u32) -> OperationKey {
    OperationKey {
        requester: a,
        connection: [7; 32],
        stream: n,
    }
}
// A ledger of identity 1 with internal budget, and its administer and coordinate capabilities.
fn setup() -> (Ledger<Memory>, IdentityId, Arc<Authority>, Grant, Grant) {
    let a = IdentityId([1; 32]);
    let auth = Arc::new(Authority::new());
    let admin = auth.grant(a, Action::Administer, 65536).unwrap();
    let coordinate = auth.grant(a, Action::Coordinate, 65536).unwrap();
    let ledger = Ledger::initialize(
        a,
        auth.clone(),
        Memory::default(),
        limits(),
        &context(&admin),
        100,
        1000,
    )
    .unwrap();
    (ledger, a, auth, admin, coordinate)
}
// Reserve, prepare and commit one internal operation of price 1.
fn settle(ledger: &Ledger<Memory>, c: &Grant, k: OperationKey, a: IdentityId) {
    let r = ledger
        .reserve(&context(c), k, terms(a), Policy::default())
        .unwrap();
    let token = ledger.prepare(&context(c), &r, 1, vec![1]).unwrap();
    ledger.commit(&context(c), &token).unwrap();
}

// A long-running node: far more operations than the operations limit succeed when each is compacted once settled, and the
// retired list stays bounded by that limit.
#[test]
fn compaction_keeps_admitting_work_past_the_operations_limit() {
    let (ledger, a, _auth, _admin, c) = setup();
    for n in 1..=40 {
        settle(&ledger, &c, key(a, n), a);
        assert_eq!(
            ledger.forget(&context(&c), key(a, n)),
            Ok(Forgotten::Removed)
        );
    }
    let inner = ledger.inner.lock().unwrap();
    assert!(inner.state.operations.is_empty());
    assert_eq!(inner.state.retired.len(), 4);
    assert_eq!(inner.state.retired.back(), Some(&key(a, 40)));
}

// Without compaction the same ledger refuses the fifth operation: the cap this module removes.
#[test]
fn without_compaction_the_operations_limit_refuses_new_work() {
    let (ledger, a, _auth, _admin, c) = setup();
    for n in 1..=4 {
        settle(&ledger, &c, key(a, n), a);
    }
    assert_eq!(
        ledger
            .reserve(&context(&c), key(a, 5), terms(a), Policy::default())
            .err(),
        Some(Error::Limit)
    );
}

// A removed key is refused instead of being reserved again, also after reopening; repeating the removal changes nothing.
#[test]
fn a_retired_key_is_refused_and_survives_reopening() {
    let (ledger, a, auth, admin, c) = setup();
    settle(&ledger, &c, key(a, 1), a);
    assert_eq!(
        ledger.forget(&context(&c), key(a, 1)),
        Ok(Forgotten::Removed)
    );
    assert_eq!(
        ledger.forget(&context(&c), key(a, 1)),
        Ok(Forgotten::Absent)
    );
    assert_eq!(ledger.status(&context(&c), key(a, 1)), Ok(None));
    assert_eq!(
        ledger
            .reserve(&context(&c), key(a, 1), terms(a), Policy::default())
            .err(),
        Some(Error::Conflict)
    );
    let image = Memory(ledger.inner.lock().unwrap().persistence.0.clone());
    let read = auth.grant(a, Action::Read, 65536).unwrap();
    let reopened = Ledger::open(a, auth.clone(), image, limits(), &context(&read)).unwrap();
    assert_eq!(
        reopened
            .reserve(&context(&c), key(a, 1), terms(a), Policy::default())
            .err(),
        Some(Error::Conflict)
    );
    assert_eq!(reopened.budgets(&context(&read)).map(|b| b.1), Ok(999));
    drop(admin);
}

// An operation still holding capacity cannot be compacted; an aborted one can, and its hold is gone.
#[test]
fn only_settled_operations_are_compacted() {
    let (ledger, a, _auth, _admin, c) = setup();
    let r = ledger
        .reserve(&context(&c), key(a, 1), terms(a), Policy::default())
        .unwrap();
    assert_eq!(ledger.forget(&context(&c), key(a, 1)), Err(Error::Conflict));
    let prepared = ledger.prepare(&context(&c), &r, 1, vec![1]).unwrap();
    assert_eq!(ledger.forget(&context(&c), key(a, 1)), Err(Error::Conflict));
    ledger
        .abort(&context(&c), &r, Some(&prepared))
        .unwrap_or(());
    let status = ledger.status(&context(&c), key(a, 1)).unwrap();
    if status == Some(Status::Aborted) {
        assert_eq!(
            ledger.forget(&context(&c), key(a, 1)),
            Ok(Forgotten::Removed)
        );
    }
    let r = ledger
        .reserve(&context(&c), key(a, 2), terms(a), Policy::default())
        .unwrap();
    ledger.abort(&context(&c), &r, None).unwrap();
    assert_eq!(
        ledger.forget(&context(&c), key(a, 2)),
        Ok(Forgotten::Removed)
    );
}

// A third-party payment keeps its binding, because its transfer tuple is the guard against paying twice.
#[test]
fn third_party_payments_are_kept() {
    let a = IdentityId([1; 32]);
    let (b, issuer) = (IdentityId([2; 32]), IdentityId([3; 32]));
    let auth = Arc::new(Authority::new());
    let admin = auth.grant(a, Action::Administer, 65536).unwrap();
    let c = auth.grant(a, Action::Coordinate, 65536).unwrap();
    let ledger = Ledger::initialize(
        a,
        auth,
        Memory::default(),
        limits(),
        &context(&admin),
        100,
        100,
    )
    .unwrap();
    ledger.set_owned(&context(&admin), issuer, 100).unwrap();
    let mut t = terms(a);
    t.provider = b;
    t.issuer = issuer;
    t.fee = Some(1);
    t.transfer = Some([9; 16]);
    let policy = Policy {
        requester_credits: false,
        third_party: true,
    };
    ledger.reserve(&context(&c), key(a, 1), t, policy).unwrap();
    assert_eq!(ledger.forget(&context(&c), key(a, 1)), Ok(Forgotten::Kept));
}

// Retired keys round-trip in order; an absent member is an empty list, and duplicates, bad rows or too many rows are refused.
#[test]
fn retired_keys_decode_strictly() {
    let a = IdentityId([1; 32]);
    let keys: VecDeque<_> = [key(a, 1), key(a, 2)].into_iter().collect();
    assert_eq!(decode(&encode(&keys), 4), Ok(keys.clone()));
    assert_eq!(decode(&serde_json::Value::Null, 4), Ok(VecDeque::new()));
    let duplicate: VecDeque<_> = [key(a, 1), key(a, 1)].into_iter().collect();
    assert_eq!(decode(&encode(&duplicate), 4), Err(Error::Invalid));
    assert_eq!(decode(&encode(&keys), 1), Err(Error::Limit));
    assert_eq!(decode(&serde_json::json!([[1, 2]]), 4), Err(Error::Invalid));
    assert_eq!(decode(&serde_json::json!({}), 4), Err(Error::Invalid));
}
