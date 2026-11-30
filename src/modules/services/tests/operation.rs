//! Versioned invocation-record recovery rejects contradictions independently of live state transitions.
use super::{
    Error, codec,
    contract::{Limits, OperationKey},
    handler::{Blob, Completion},
    operation::{self, Operation, Phase},
    pricing::Price,
    value::{Budget, Value},
};
use crate::modules::{identity::api::IdentityId, ledger::terms::Terms};
use std::collections::BTreeMap;
// Construct a literal accepted binding without deriving expected states from the decoder.
fn record() -> Operation {
    let a = IdentityId([1; 32]);
    let b = IdentityId([2; 32]);
    let key = OperationKey {
        requester: a,
        connection: [8; 32],
        stream: 1,
    };
    Operation {
        key,
        service: "org.example.echo".into(),
        version: 1,
        terms: Terms {
            requester: a,
            provider: b,
            issuer: b,
            maximum: 7,
            fixed: true,
            accepted: vec![1],
            transfer: None,
            fee: None,
            spending_bound: 7,
        },
        definition: vec![1],
        metadata: Value::String("input".into()),
        pricing: Price::Fixed(7),
        check: None,
        input_bytes: 128,
        factors: Value::Object(vec![]),
        phase: Phase::Accepted,
        input: None,
        completion: None,
        finalized: None,
        handler: None,
    }
}
// Recovered phases cannot invent missing input, validated completion or preparation tokens.
#[test]
fn phase_prerequisites() {
    let l = Limits::default();
    let op = record();
    let records = BTreeMap::from([(op.key, op.clone())]);
    let bytes = operation::encode(&records, &Default::default(), l).unwrap();
    assert_eq!(
        operation::decode(&bytes, IdentityId([2; 32]), l)
            .unwrap()
            .records[&op.key]
            .phase,
        Phase::Accepted
    );
    for phase in [
        Phase::Executing,
        Phase::Staged,
        Phase::Prepared,
        Phase::Commit,
        Phase::Committed,
    ] {
        let mut bad = op.clone();
        bad.phase = phase;
        assert!(
            operation::decode(
                &operation::encode(&BTreeMap::from([(bad.key, bad)]), &Default::default(), l)
                    .unwrap(),
                IdentityId([2; 32]),
                l
            )
            .is_err()
        );
    }
    let mut bad = op.clone();
    bad.phase = Phase::Staged;
    bad.input = Some(Value::String("input".into()));
    bad.completion = Some(Completion {
        output: Value::String("input".into()),
        result: Blob::new(vec![1], 1).unwrap(),
        price: 8,
        effect: Blob::new(vec![1], 1).unwrap(),
    });
    assert!(
        operation::decode(
            &operation::encode(&BTreeMap::from([(bad.key, bad)]), &Default::default(), l).unwrap(),
            IdentityId([2; 32]),
            l
        )
        .is_err()
    );
    let budget = Budget {
        depth: 31,
        nodes: l.nodes,
        bytes: l.state_bytes,
    };
    let mut value = codec::decode(&bytes, budget, l.state_bytes).unwrap();
    if let Value::Array(root) = &mut value {
        root[0] = Value::Uint32(3);
    }
    let future = codec::encode(&value, budget, l.state_bytes).unwrap();
    assert!(matches!(
        operation::decode(&future, IdentityId([2; 32]), l),
        Err(Error::Unsupported)
    ));
    let mut value = codec::decode(&bytes, budget, l.state_bytes).unwrap();
    if let Value::Array(root) = &mut value
        && let Value::Array(entries) = &mut root[1]
    {
        entries.push(entries[0].clone());
    }
    assert!(matches!(
        operation::decode(
            &codec::encode(&value, budget, l.state_bytes).unwrap(),
            IdentityId([2; 32]),
            l
        ),
        Err(Error::Invalid)
    ));
}

// Completed and pending history remains byte-for-byte retained when lower reopen quotas cannot hold it.
#[test]
fn retained_capacity_refuses_without_eviction() {
    let mut first = record();
    first.input = Some(Value::Array(vec![
        Value::Bytes(vec![1]),
        Value::Bytes(vec![]),
    ]));
    first.phase = Phase::Reserved;
    let mut second = record();
    second.key.stream = 2;
    let records = BTreeMap::from([(first.key, first.clone()), (second.key, second)]);
    let bytes = operation::encode(&records, &Default::default(), Limits::default()).unwrap();
    let local = IdentityId([2; 32]);
    for limits in [
        Limits {
            operations: 1,
            ..Limits::default()
        },
        Limits {
            bodies: 1,
            ..Limits::default()
        },
        Limits {
            state_bytes: bytes.len() - 1,
            ..Limits::default()
        },
    ] {
        assert!(matches!(
            operation::decode(&bytes, local, limits),
            Err(Error::Limit)
        ));
        assert_eq!(
            operation::encode(&records, &Default::default(), limits),
            Err(Error::Limit)
        );
    }
    let restored = operation::decode(&bytes, local, Limits::default())
        .unwrap()
        .records;
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[&first.key].input, first.input);
    assert_eq!(
        operation::encode(&restored, &Default::default(), Limits::default()).unwrap(),
        bytes
    );
}

// Retired keys make a version 3 image that round-trips exactly; an empty list stays version 2, and duplicates, a key that is
// also live, or a version 3 image with no retired key are refused.
#[test]
fn retired_keys_round_trip_in_version_3_images() {
    use std::collections::VecDeque;
    let l = Limits::default();
    let key = |stream| OperationKey {
        requester: IdentityId([1; 32]),
        connection: [3; 32],
        stream,
    };
    let retired: VecDeque<_> = [(key(5), Phase::Committed), (key(6), Phase::Aborted)]
        .into_iter()
        .collect();
    let bytes = operation::encode(&BTreeMap::new(), &retired, l).unwrap();
    let image = operation::decode(&bytes, IdentityId([2; 32]), l).unwrap();
    assert_eq!(image.retired, retired);
    assert_eq!(
        operation::encode(&image.records, &image.retired, l).unwrap(),
        bytes
    );
    let empty = operation::encode(&BTreeMap::new(), &VecDeque::new(), l).unwrap();
    let budget = super::value::Budget {
        depth: 31,
        nodes: l.nodes,
        bytes: l.state_bytes,
    };
    assert!(matches!(
        codec::decode(&empty, budget, l.state_bytes).unwrap(),
        Value::Array(root) if root[0] == Value::Uint32(2)
    ));
    let raw = |keys: Vec<Value>| {
        codec::encode(
            &Value::Array(vec![
                Value::Uint32(3),
                Value::Array(vec![]),
                Value::Array(keys),
            ]),
            budget,
            l.state_bytes,
        )
        .unwrap()
    };
    let one = Value::Array(vec![
        Value::Bytes(vec![1; 32]),
        Value::Bytes(vec![3; 32]),
        Value::Uint32(5),
        Value::Bool(true),
    ]);
    assert!(matches!(
        operation::decode(&raw(vec![one.clone(), one.clone()]), IdentityId([2; 32]), l),
        Err(Error::Invalid)
    ));
    assert!(matches!(
        operation::decode(&raw(vec![]), IdentityId([2; 32]), l),
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        operation::decode(&raw(vec![Value::Uint32(1)]), IdentityId([2; 32]), l),
        Err(Error::Invalid)
    ));
    let tight = Limits { operations: 1, ..l };
    assert!(matches!(
        operation::encode(&BTreeMap::new(), &retired, tight),
        Err(Error::Limit)
    ));
}
