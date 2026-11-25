//! Feed provider adapter, client and local-check tests through the Services handler contract: PF-05 to PF-11.
use super::{
    check::Outcome,
    client::{Client, expectations_value},
    codec::{self, ReadOutput},
    provider::FeedProvider,
    standard::Catalogue,
};
use crate::modules::{
    hosted_publications::journal::Journal,
    identity::api::IdentityId,
    messaging::{ports::Signer, test_support::SequenceEntropy},
    public_feeds::{
        error::Error as FeedError,
        message::{Attachment, Message, tests::wide},
        selector::{Cursor, ReadRequest, Selector},
        signing::tests::VectorPublisher,
        store::{Feed, FeedStore, tests::message},
        terms::{Limits, Terms, tests::offering, tests::offering_with},
    },
    services::{
        Error,
        contract::OperationKey,
        handler::{Blob, Check, Invocation, Peer, Provider as _, Requester as _, Status},
        pricing::Price,
        value::{Budget, Value},
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicUsize, Ordering},
};

pub(crate) const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};
/// The ordered members of one logical object, as an edit target.
type Fields = Vec<(String, Value)>;

const READER: IdentityId = IdentityId([5; 32]);

/// The publisher's identity (the specification's RFC 8032 key), which is the host of the feed.
pub(crate) fn host() -> IdentityId {
    VectorPublisher::new().identity()
}

fn key(n: u8) -> OperationKey {
    OperationKey {
        requester: READER,
        connection: [n; 32],
        stream: u32::from(n),
    }
}

fn peer(n: u8) -> Peer {
    Peer {
        local: host(),
        remote: READER,
        key: key(n),
    }
}

// A feed that counts how often it is read, to show invalid requests never reach it.
struct Counting {
    inner: FeedStore,
    reads: AtomicUsize,
}

impl Feed for Counting {
    fn snapshot(&self) -> Result<Vec<Arc<Message>>, FeedError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.inner.snapshot()
    }
}

struct Rig {
    feed: Arc<Counting>,
    provider: FeedProvider,
    journal_dir: std::path::PathBuf,
}

// The acceptance feed: m1=(100,id1), m2=(100,id2), m3=(101,id3).
fn rig() -> Rig {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let journal_dir = std::env::temp_dir().join(format!(
        "ts-feed-journal-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let feed = Arc::new(Counting {
        inner: FeedStore::volatile(host(), wide(), 64),
        reads: AtomicUsize::new(0),
    });
    for (id, at) in [(1, 100), (2, 100), (3, 101)] {
        feed.inner
            .insert(message(id, at, &format!("m{id}")))
            .unwrap();
    }
    let provider = provider_over(feed.clone(), &journal_dir);
    Rig {
        feed,
        provider,
        journal_dir,
    }
}

fn provider_over(feed: Arc<Counting>, dir: &std::path::Path) -> FeedProvider {
    FeedProvider::new(
        host(),
        feed,
        Journal::open(dir, 64).unwrap(),
        Arc::new(SequenceEntropy::new(7)),
        BUDGET,
        65536,
    )
    .unwrap()
}

fn invocation_for(n: u8, offering: crate::modules::board::offering::Offering) -> Invocation {
    let definition = Catalogue::new(Default::default())
        .unwrap()
        .definition(&offering)
        .unwrap();
    let accepted = Blob::new(b"accepted".to_vec(), 64).unwrap();
    Invocation {
        key: key(n),
        requester: READER,
        provider: host(),
        accepted: accepted.clone(),
        maximum: 3,
        publisher: host(),
        issuer: offering.issuer,
        offering,
        definition,
        quote: accepted,
        factors: Value::Object(vec![]),
        pricing: Price::Fixed(3),
    }
}

fn invocation(n: u8) -> Invocation {
    invocation_for(n, offering())
}

// Run a read through assess, execute, prepare and commit and return its staged completion.
fn run_with(
    rig: &Rig,
    n: u8,
    request: &ReadRequest,
    offer: crate::modules::board::offering::Offering,
) -> Result<crate::modules::services::handler::Completion, Error> {
    let input = codec::request_value(request);
    rig.provider.assess(peer(n), &offer, &input)?;
    let completion = rig.provider.execute(&invocation_for(n, offer), &input)?;
    let token = rig.provider.prepare(key(n), &completion.effect)?;
    rig.provider.commit(key(n), &token)?;
    Ok(completion)
}

fn run(rig: &Rig, n: u8, request: &ReadRequest) -> Result<ReadOutput, Error> {
    run_with(rig, n, request, offering()).map(|c| codec::parse_output(&c.output).unwrap())
}

fn ids(output: &ReadOutput) -> Vec<u8> {
    output
        .messages
        .iter()
        .map(|m| m.content.message_id[0])
        .collect()
}

fn since(from: u64, limit: u32) -> ReadRequest {
    ReadRequest {
        selector: Selector::Since {
            from_inclusive: from,
        },
        cursor: None,
        limit,
    }
}

// PF-05: latest with limit 2 returns [m3, m2] with the echoed selector, more and price 3; the exclusive cursor after m2 returns [m1] without more.
#[test]
fn latest_pages_are_returned_newest_first_at_the_fixed_price() {
    let rig = rig();
    let first = run(&rig, 1, &ReadRequest::latest(2)).unwrap();
    assert_eq!(
        (
            ids(&first),
            first.selector.as_str(),
            first.more,
            first.price
        ),
        (vec![3, 2], "latest", true, 3)
    );
    let cursor = ReadRequest {
        cursor: Some(Cursor::after(&first.messages[1])),
        ..ReadRequest::latest(2)
    };
    let second = run(&rig, 2, &cursor).unwrap();
    assert_eq!(
        (ids(&second), second.more, second.price),
        (vec![1], false, 3)
    );
    assert!(matches!(rig.provider.status(key(1)), Ok(Status::Committed)));
}

// PF-06: since 101 and the intervals [100,101) and [101,102) select the right messages with the echoed selector at price 3.
#[test]
fn since_and_interval_are_answered_with_their_selector() {
    let rig = rig();
    let a = run(&rig, 1, &since(101, 10)).unwrap();
    assert_eq!(
        (ids(&a), a.selector.as_str(), a.price),
        (vec![3], "since", 3)
    );
    let interval = |from, to| ReadRequest {
        selector: Selector::Interval {
            from_inclusive: from,
            to_exclusive: to,
        },
        cursor: None,
        limit: 10,
    };
    let b = run(&rig, 2, &interval(100, 101)).unwrap();
    assert_eq!((ids(&b), b.selector.as_str()), (vec![2, 1], "interval"));
    assert_eq!(ids(&run(&rig, 3, &interval(101, 102)).unwrap()), vec![3]);
}

// PF-07: every invalid request is refused at assessment and at execution without reading the feed, staging anything or charging.
#[test]
fn invalid_requests_are_refused_before_any_access() {
    let rig = rig();
    let Value::Object(base) = codec::request_value(&ReadRequest::latest(2)) else {
        unreachable!()
    };
    let with = |edit: &dyn Fn(&mut Fields)| {
        let mut fields = base.clone();
        edit(&mut fields);
        Value::Object(fields)
    };
    let set = |f: &mut Vec<(String, Value)>, name: &str, v: Value| {
        f.retain(|(n, _)| n != name);
        f.push((name.into(), v));
    };
    let cases: Vec<Value> = vec![
        with(&|f| set(f, "selector", Value::String("oldest".into()))),
        with(&|f| set(f, "fromInclusive", Value::Uint64(1))),
        with(&|f| set(f, "toExclusive", Value::Uint64(1))),
        with(&|f| {
            set(f, "selector", Value::String("since".into()));
        }),
        with(&|f| {
            set(f, "selector", Value::String("since".into()));
            set(f, "fromInclusive", Value::Uint64(1));
            set(f, "toExclusive", Value::Uint64(2));
        }),
        with(&|f| {
            set(f, "selector", Value::String("interval".into()));
            set(f, "fromInclusive", Value::Uint64(5));
            set(f, "toExclusive", Value::Uint64(5));
        }),
        with(&|f| {
            set(f, "selector", Value::String("interval".into()));
            set(f, "fromInclusive", Value::Uint64(1));
        }),
        with(&|f| set(f, "beforePublishedAt", Value::Uint64(1))),
        with(&|f| set(f, "beforeMessageId", Value::Bytes(vec![1; 32]))),
        with(&|f| {
            set(f, "beforePublishedAt", Value::Uint64(1));
            set(f, "beforeMessageId", Value::Bytes(vec![1; 31]));
        }),
        with(&|f| set(f, "limit", Value::Uint32(0))),
        with(&|f| set(f, "limit", Value::Uint32(11))),
    ];
    for (i, input) in cases.iter().enumerate() {
        assert!(
            rig.provider.assess(peer(1), &offering(), input).is_err(),
            "case {i}"
        );
        assert!(
            rig.provider.execute(&invocation(1), input).is_err(),
            "case {i}"
        );
    }
    assert_eq!(
        rig.feed.reads.load(Ordering::SeqCst),
        0,
        "the feed is never read for an invalid request"
    );
    assert!(matches!(rig.provider.status(key(1)), Ok(Status::Absent)));
    // The offering maximum (10) and 1 are accepted.
    assert!(run(&rig, 2, &ReadRequest::latest(10)).is_ok());
    assert!(run(&rig, 3, &ReadRequest::latest(1)).is_ok());
}

// PF-09: a read that matches nothing is a successful, charged, empty page without more; each explicit read sees the current feed.
#[test]
fn empty_results_are_charged_successes_and_retries_are_new_reads() {
    let rig = rig();
    let done = run_with(&rig, 1, &since(500, 2), offering()).unwrap();
    let out = codec::parse_output(&done.output).unwrap();
    assert_eq!(
        (out.messages.len(), out.more, out.price, done.price),
        (0, false, 3, 3)
    );
    rig.feed.inner.insert(message(9, 600, "late")).unwrap();
    assert_eq!(ids(&run(&rig, 2, &since(500, 2)).unwrap()), vec![9]);
}

// PF-08: through the provider the cap is by canonical bytes: the newest 200-byte message is returned alone when the cap is 300 and the offering with a message cap above the response cap is refused.
#[test]
fn the_byte_cap_stops_at_the_first_non_fitting_message() {
    let rig = rig();
    let overhead = 112;
    rig.feed
        .inner
        .insert(message(7, 700, &"a".repeat(200 - overhead)))
        .unwrap();
    rig.feed
        .inner
        .insert(message(6, 699, &"b".repeat(160 - overhead)))
        .unwrap();
    rig.feed
        .inner
        .insert(message(5, 698, &"c".repeat(120 - overhead)))
        .unwrap();
    let tight = offering_with(|o| {
        o["info"]["maximumMessageBytes"] = 200.into();
        o["info"]["maximumResponseBytes"] = 300.into();
    });
    let out = codec::parse_output(
        &run_with(&rig, 1, &ReadRequest::latest(10), tight)
            .unwrap()
            .output,
    )
    .unwrap();
    assert_eq!((ids(&out), out.more), (vec![7], true));
    let invalid = offering_with(|o| {
        o["info"]["maximumMessageBytes"] = 400.into();
        o["info"]["maximumResponseBytes"] = 300.into();
    });
    let input = codec::request_value(&ReadRequest::latest(1));
    assert!(rig.provider.assess(peer(2), &invalid, &input).is_err());
}

// Only the publisher's own provided offering is served to an authenticated reader; another local identity and a mismatched requester are denied.
#[test]
fn only_the_publishers_own_offering_is_served() {
    let rig = rig();
    let input = codec::request_value(&ReadRequest::latest(1));
    let mut other = peer(1);
    other.local = IdentityId([8; 32]);
    assert_eq!(
        rig.provider.assess(other, &offering(), &input).err(),
        Some(Error::Denied)
    );
    let mut spoofed = peer(1);
    spoofed.remote = IdentityId([6; 32]);
    assert_eq!(
        rig.provider.assess(spoofed, &offering(), &input).err(),
        Some(Error::Denied)
    );
    let mut wanted = offering();
    wanted.direction = crate::modules::board::offering::Direction::Wanted;
    assert_eq!(
        rig.provider.assess(peer(1), &wanted, &input).err(),
        Some(Error::Denied)
    );
}

// PF-13: a staged read is pinned against later publication, survives a restart through its journaled request, answers a lost reply from the committed state and
// is released by an abort.
#[test]
fn staging_survives_a_restart() {
    let rig = rig();
    let input = codec::request_value(&ReadRequest::latest(2));
    let staged = rig.provider.execute(&invocation(1), &input).unwrap();
    rig.feed.inner.insert(message(8, 900, "newer")).unwrap();
    // The pinned snapshot is what commits, not the newer feed.
    assert_eq!(
        rig.provider.completion(key(1)).unwrap().result.bytes(),
        staged.result.bytes()
    );
    drop(rig.provider);
    let again = provider_over(rig.feed.clone(), &rig.journal_dir);
    assert!(matches!(again.status(key(1)), Ok(Status::Prepared(_))));
    // The feed changed, so the rebuilt result differs and the coordinator's comparison refuses it instead of substituting content.
    let rebuilt = again.completion(key(1)).unwrap();
    assert_ne!(rebuilt.result.bytes(), staged.result.bytes());
    assert_eq!(
        again
            .validate_local_result(&invocation(1), &input, &staged)
            .err(),
        Some(Error::Conflict)
    );
    // An unchanged feed rebuilds exactly the staged bytes.
    let token = again.prepare(key(1), &rebuilt.effect).unwrap();
    again.abort(key(1), Some(&token)).unwrap();
    assert!(matches!(again.status(key(1)), Ok(Status::Aborted)));
    assert_eq!(again.commit(key(1), &token).err(), Some(Error::Conflict));
    let second = again.execute(&invocation(2), &input).unwrap();
    drop(again);
    let reopened = provider_over(rig.feed.clone(), &rig.journal_dir);
    assert_eq!(
        reopened.completion(key(2)).unwrap().result.bytes(),
        second.result.bytes()
    );
    assert_eq!(
        reopened.validate_local_result(&invocation(2), &input, &second),
        Ok(true)
    );
    let token = reopened.prepare(key(2), &second.effect).unwrap();
    assert_eq!(reopened.commit(key(2), &token), Ok(()));
    assert_eq!(reopened.commit(key(2), &token), Ok(()));
    assert!(matches!(reopened.status(key(2)), Ok(Status::Committed)));
    assert_eq!(reopened.abort(key(2), None).err(), Some(Error::Conflict));
    let _ = std::fs::remove_dir_all(&rig.journal_dir);
}

// The reader's client: the price is the offering's fixed read price, a pricing factor is refused and economics reject bad terms.
#[test]
fn the_client_prices_the_fixed_read() {
    let catalogue = Catalogue::new(Default::default()).unwrap();
    let definition = catalogue.definition(&offering()).unwrap();
    let client = Client::new(definition, &catalogue, BUDGET).unwrap();
    assert_eq!(
        client.pricing(&offering(), &Value::Object(vec![])).unwrap(),
        Price::Fixed(3)
    );
    assert!(
        client
            .pricing(
                &offering(),
                &Value::Object(vec![("x".into(), Value::Bool(true))])
            )
            .is_err()
    );
    assert!(client.terms(&offering()).is_ok());
    let bad = offering_with(|o| o["pricing"]["readPrice"] = 0.into());
    assert!(client.terms(&bad).is_err());
    assert!(
        Client::new(
            client.definition().clone(),
            &catalogue,
            Budget {
                depth: 0,
                nodes: 1,
                bytes: 1
            }
        )
        .is_err()
    );
}

fn client() -> Client {
    let catalogue = Catalogue::new(Default::default()).unwrap();
    let definition = catalogue.definition(&offering()).unwrap();
    Client::new(definition, &catalogue, BUDGET).unwrap()
}

fn accepted() -> Blob {
    Blob::new(b"accepted".to_vec(), 64).unwrap()
}

// PF-11: validate_result accepts the honest complete page and refuses a truncated or modified one, so a bad page cannot authorize settlement.
#[test]
fn a_result_must_pass_the_complete_check_before_settlement() {
    let rig = rig();
    let request = ReadRequest::latest(2);
    let input = codec::request_value(&request);
    let honest = rig.provider.execute(&invocation(1), &input).unwrap().output;
    let client = client();
    assert_eq!(
        client.validate_result(&invocation(1), &input, &honest),
        Ok(())
    );
    // The body of the first message truncated: the signed bytes no longer match.
    let mut truncated = codec::parse_output(&honest).unwrap();
    truncated.messages[0].content.body.pop();
    assert!(
        client
            .validate_result(&invocation(1), &input, &codec::output_value(&truncated))
            .is_err()
    );
    // An attachment cut short.
    let mut message = message(4, 300, "pic");
    message.content.attachments =
        vec![Attachment::new("image/png", None, None, vec![1, 2, 3]).unwrap()];
    let mut cut = codec::parse_output(&honest).unwrap();
    cut.messages[0] = message;
    cut.messages[0].content.attachments[0].data.pop();
    assert!(
        client
            .validate_result(&invocation(1), &input, &codec::output_value(&cut))
            .is_err()
    );
    // A different price, a different selector and a missing selector.
    let mut dearer = codec::parse_output(&honest).unwrap();
    dearer.price = 4;
    assert!(
        client
            .validate_result(&invocation(1), &input, &codec::output_value(&dearer))
            .is_err()
    );
    let mut other = codec::parse_output(&honest).unwrap();
    other.selector = "since".into();
    assert!(
        client
            .validate_result(&invocation(1), &input, &codec::output_value(&other))
            .is_err()
    );
    let Value::Object(mut fields) = honest.clone() else {
        unreachable!()
    };
    fields.retain(|(n, _)| n != "selector");
    assert!(
        client
            .validate_result(&invocation(1), &input, &Value::Object(fields))
            .is_err()
    );
    // A page from another publisher is refused even though it is internally consistent.
    let mut foreign = invocation(1);
    foreign.provider = IdentityId([4; 32]);
    assert!(client.validate_result(&foreign, &input, &honest).is_err());
}

// PF-11: the reader's local check gives pass for the good page, fail for a bad complete page and inconclusive when the evidence is missing; no remote evidence is served.
#[test]
fn the_local_check_has_three_outcomes() {
    let rig = rig();
    let input = codec::request_value(&ReadRequest::latest(2));
    let honest = rig.provider.execute(&invocation(1), &input).unwrap().output;
    let client = client();
    let terms = Terms::parse(&offering()).unwrap();
    let expectations = expectations_value(host(), 3, &terms.limits);
    let verify = |output: &Value, expectations: Option<&Value>| {
        client
            .verify(&input, &accepted(), output, expectations)
            .unwrap()
    };
    assert_eq!(verify(&honest, Some(&expectations)), Check::Pass);
    let mut bad = codec::parse_output(&honest).unwrap();
    bad.messages[1].publisher_signature[0] ^= 1;
    assert_eq!(
        verify(&codec::output_value(&bad), Some(&expectations)),
        Check::Fail
    );
    assert_eq!(
        verify(&honest, Some(&expectations_value(host(), 4, &terms.limits))),
        Check::Fail
    );
    // Missing evidence: no expectations, a malformed expectation, no publisher or limits, and a non-object output.
    assert_eq!(verify(&honest, None), Check::Inconclusive);
    assert_eq!(
        verify(&honest, Some(&Value::Bool(true))),
        Check::Inconclusive
    );
    let Value::Object(fields) = expectations.clone() else {
        unreachable!()
    };
    for name in ["publisherId", "expectedReadPrice", "offeringLimits"] {
        let without: Vec<_> = fields.iter().filter(|(n, _)| n != name).cloned().collect();
        assert_eq!(
            verify(&honest, Some(&Value::Object(without))),
            Check::Inconclusive,
            "{name}"
        );
    }
    assert_eq!(
        verify(&Value::Bool(true), Some(&expectations)),
        Check::Inconclusive
    );
    // A structurally malformed output is a failure, not an absence.
    assert_eq!(
        verify(&Value::Object(vec![]), Some(&expectations)),
        Check::Fail
    );
    // Limits that are not all present are an absence.
    let partial = Value::Object(vec![
        ("publisherId".into(), Value::Bytes(host().0.to_vec())),
        ("expectedReadPrice".into(), Value::Uint64(3)),
        (
            "offeringLimits".into(),
            Value::Object(vec![("maximumResults".into(), Value::Uint32(10))]),
        ),
    ]);
    assert_eq!(verify(&honest, Some(&partial)), Check::Inconclusive);
    assert_eq!(Outcome::Pass.name(), "pass");
    let input_check = crate::modules::services::validation::Semantics::validate;
    let definition = client.definition().document.value().clone();
    assert!(
        input_check(
            &client,
            &definition["check"]["output"],
            &Value::Object(vec![("outcome".into(), Value::String("pass".into()))])
        )
        .is_ok()
    );
    assert!(
        input_check(
            &client,
            &definition["check"]["output"],
            &Value::Object(vec![("outcome".into(), Value::String("great".into()))])
        )
        .is_err()
    );
    assert!(input_check(&client, &definition["check"]["input"], &Value::Bool(true)).is_err());
    assert!(input_check(&client, &serde_json::json!({}), &Value::Bool(true)).is_err());
    assert!(!crate::modules::services::validation::Semantics::nonfinite(
        &client
    ));
    let limits: Limits = terms.limits;
    assert_eq!(limits.maximum_results, 10);
}
