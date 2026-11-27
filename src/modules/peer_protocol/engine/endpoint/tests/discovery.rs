//! The real Discovery family over real Peer Protocol endpoints with volatile adapters: an indexer and two requesters exchange
//! paid indexing, lookups and the included retention check through quote, consent, reservation and commitment, including the
//! distinct `discovery_record_unavailable` report for a placement whose bytes the indexer lost.
use super::*;
use crate::modules::{
    board::{self, definition::Definition, offering::Offering},
    discovery::{
        codec::{Record, RecordId, record::tests::address},
        index::{
            Indexer,
            cache::{self as index_cache, Cache},
            store::{IndexId, Limits as StoreLimits, Store},
        },
        request::{Lookup, Request},
        response::Response,
        service::{
            client::{Client, Placements, expectation_value},
            journal::Journal,
            participant::Participant,
            provider::ServiceProvider,
        },
        standard::Catalogue,
        terms::{Terms, tests::fixture_source},
        wire::Remote,
    },
    identity::{api::IdentityId, text},
    messaging::{
        ports::Signer,
        test_support::{FixedClock, SequenceEntropy, TestIdentity},
    },
    peer_protocol::test_support::world::{Family as WorldFamily, World, ledger_context},
    services::{
        handler::{
            Assessment, Blob, Check, Completion, Invocation as ServiceInvocation, Peer, Provider,
            Requester, Status,
        },
        input::Input,
        validation::Semantics,
        value::Budget,
    },
};
use std::{collections::BTreeSet, sync::Mutex};

const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};

// What a requester knows about its own placements, like a real requester's catalog.
#[derive(Default)]
struct Known(Mutex<BTreeSet<(IndexId, RecordId)>>);
impl Placements for Known {
    // Only placements a test recorded are held.
    fn held(
        &self,
        _: services::contract::OperationKey,
        _: IdentityId,
        index: IndexId,
        record: RecordId,
    ) -> Result<(), services::Error> {
        if self.0.lock().unwrap().contains(&(index, record)) {
            Ok(())
        } else {
            Err(services::Error::Denied)
        }
    }
}

// The provider's own store answers on the indexer's side.
struct Held(Arc<Indexer>);
impl Placements for Held {
    fn held(
        &self,
        key: services::contract::OperationKey,
        _: IdentityId,
        index: IndexId,
        record: RecordId,
    ) -> Result<(), services::Error> {
        self.0
            .entitlement(key.requester, index, record, 1000)
            .map_err(|_| services::Error::Denied)
    }
}

// One world's Discovery family: the requester client and the provider adapter over that world's own indexer.
struct Family {
    client: Client,
    service: ServiceProvider,
    indexer: Arc<Indexer>,
}

// The DI fixture offering published by `issuer`.
fn offering(issuer: IdentityId) -> Offering {
    let mut o = fixture_source();
    o["creditIssuer"] = text::format(issuer).into();
    let raw = serde_json::json!({"version":1,"providedServices":[o],"wantedServices":[]});
    board::offering::Board::parse(raw.to_string().as_bytes(), Default::default())
        .unwrap()
        .offerings
        .remove("discovery-standard")
        .unwrap()
}

// A family for the identity with `seed`, over a fresh volatile indexer at time 1000; `known` answers for requester placements.
fn family(seed: u8, known: Option<Arc<Known>>) -> Arc<Family> {
    let identity = TestIdentity::new(seed);
    let clock = Arc::new(FixedClock::at(1000));
    let terms = Terms::parse(&offering(identity.identity()), identity.identity()).unwrap();
    let indexer = Arc::new(Indexer::new(
        identity.identity(),
        "discovery-standard".into(),
        terms,
        Store::volatile(StoreLimits::default()),
        Cache::new(index_cache::Limits::default()),
        clock.clone(),
        Arc::new(SequenceEntropy::new(u64::from(seed))),
    ));
    let participant = Arc::new(Participant::new(
        indexer.clone(),
        Journal::volatile(64),
        Arc::new(SequenceEntropy::new(u64::from(seed) + 100)),
        BUDGET,
    ));
    participant.recover();
    let catalogue = Catalogue::new(Default::default()).unwrap();
    let definition = catalogue
        .definition(&offering(identity.identity()))
        .unwrap();
    let placements: Arc<dyn Placements> = match known {
        Some(known) => known,
        None => Arc::new(Held(indexer.clone())),
    };
    Arc::new(Family {
        client: Client::new(definition, &catalogue, placements, clock, BUDGET).unwrap(),
        service: ServiceProvider::new(participant, BUDGET, 65536).unwrap(),
        indexer,
    })
}

impl WorldFamily for Family {
    // Each world publishes the DI offering with itself as credit issuer.
    fn offering(&self, issuer: IdentityId) -> Offering {
        offering(issuer)
    }
    // The pinned catalogue recognizes the Discovery contract.
    fn standards() -> Arc<dyn services::registry::Standards> {
        Arc::new(Catalogue::new(Default::default()).unwrap())
    }
}

impl Semantics for Family {
    fn validate(
        &self,
        descriptor: &serde_json::Value,
        value: &Value,
    ) -> Result<(), services::Error> {
        self.client.validate(descriptor, value)
    }
    fn nonfinite(&self) -> bool {
        self.client.nonfinite()
    }
}
impl Requester for Family {
    fn definition(&self) -> &Definition {
        self.client.definition()
    }
    fn terms(&self, offering: &Offering) -> Result<(), services::Error> {
        self.client.terms(offering)
    }
    fn cached_retry(&self, input: &Value) -> Result<Option<services::replay::Id>, services::Error> {
        self.client.cached_retry(input)
    }
    fn pricing_for(
        &self,
        o: &Offering,
        m: &Value,
        f: &Value,
    ) -> Result<services::pricing::Price, services::Error> {
        self.client.pricing_for(o, m, f)
    }
    fn pricing_with_peer(
        &self,
        peer: Peer,
        o: &Offering,
        m: &Value,
        f: &Value,
    ) -> Result<services::pricing::Price, services::Error> {
        self.client.pricing_with_peer(peer, o, m, f)
    }
    fn assessment_metadata(&self, input: &Value, budget: Budget) -> Result<Value, services::Error> {
        self.client.assessment_metadata(input, budget)
    }
    fn assessment_metadata_with_peer(
        &self,
        peer: Peer,
        o: &Offering,
        input: &Value,
        budget: Budget,
    ) -> Result<Value, services::Error> {
        self.client
            .assessment_metadata_with_peer(peer, o, input, budget)
    }
    fn validate_assessment(
        &self,
        i: &Value,
        m: &Value,
        f: &Value,
        b: Budget,
    ) -> Result<(), services::Error> {
        self.client.validate_assessment(i, m, f, b)
    }
    fn validate_assessment_with_peer(
        &self,
        peer: Peer,
        o: &Offering,
        i: &Value,
        m: &Value,
        f: &Value,
        b: Budget,
    ) -> Result<(), services::Error> {
        self.client
            .validate_assessment_with_peer(peer, o, i, m, f, b)
    }
    fn validate_input(
        &self,
        metadata: &Value,
        input: &Value,
        budget: Budget,
    ) -> Result<(), services::Error> {
        self.client.validate_input(metadata, input, budget)
    }
    fn validate_result(
        &self,
        invocation: &ServiceInvocation,
        input: &Value,
        output: &Value,
    ) -> Result<(), services::Error> {
        self.client.validate_result(invocation, input, output)
    }
    fn checks(&self) -> Option<&dyn services::checks::Rules> {
        self.client.checks()
    }
    fn verify(
        &self,
        input: &Value,
        terms: &Blob,
        result: &Value,
        expectations: Option<&Value>,
    ) -> Result<Check, services::Error> {
        self.client.verify(input, terms, result, expectations)
    }
}
impl Provider for Family {
    fn allow_cached_retry(
        &self,
        original: &ServiceInvocation,
        peer: Peer,
        input: &Value,
    ) -> Result<bool, services::Error> {
        self.service.allow_cached_retry(original, peer, input)
    }
    fn assess(
        &self,
        peer: Peer,
        o: &Offering,
        input: &Value,
    ) -> Result<Assessment, services::Error> {
        self.service.assess(peer, o, input)
    }
    fn assess_metadata(
        &self,
        peer: Peer,
        o: &Offering,
        input: &Input,
        budget: Budget,
    ) -> Result<Assessment, services::Error> {
        self.service.assess_metadata(peer, o, input, budget)
    }
    fn execute(
        &self,
        invocation: &ServiceInvocation,
        input: &Value,
    ) -> Result<Completion, services::Error> {
        self.service.execute(invocation, input)
    }
    fn completion(
        &self,
        key: services::contract::OperationKey,
    ) -> Result<Completion, services::Error> {
        self.service.completion(key)
    }
    fn prepare(
        &self,
        key: services::contract::OperationKey,
        effect: &Blob,
    ) -> Result<Blob, services::Error> {
        self.service.prepare(key, effect)
    }
    fn validate_local_result(
        &self,
        invocation: &ServiceInvocation,
        input: &Value,
        result: &Completion,
    ) -> Result<bool, services::Error> {
        self.service
            .validate_local_result(invocation, input, result)
    }
    fn requires_finalization(&self, invocation: &ServiceInvocation, input: &Value) -> bool {
        self.service.requires_finalization(invocation, input)
    }
    fn validate_template(
        &self,
        invocation: &ServiceInvocation,
        input: &Value,
        template: &Completion,
    ) -> Result<(), services::Error> {
        self.service.validate_template(invocation, input, template)
    }
    fn finalize(
        &self,
        key: services::contract::OperationKey,
        token: &Blob,
        template: &Completion,
    ) -> Result<Completion, services::Error> {
        self.service.finalize(key, token, template)
    }
    fn commit_finalized(
        &self,
        key: services::contract::OperationKey,
        token: &Blob,
        template: &Completion,
        finalized: &Completion,
    ) -> Result<(), services::Error> {
        self.service
            .commit_finalized(key, token, template, finalized)
    }
    fn commit(
        &self,
        key: services::contract::OperationKey,
        token: &Blob,
    ) -> Result<(), services::Error> {
        self.service.commit(key, token)
    }
    fn abort(
        &self,
        key: services::contract::OperationKey,
        token: Option<&Blob>,
    ) -> Result<(), services::Error> {
        self.service.abort(key, token)
    }
    fn status(&self, key: services::contract::OperationKey) -> Result<Status, services::Error> {
        self.service.status(key)
    }
    fn evidence(
        &self,
        invocation: &services::checks::Invocation,
        input: &Value,
    ) -> Result<Value, services::Error> {
        self.service.evidence(invocation, input)
    }
}

type Ep = Endpoint<services::persistence::Memory, ledger::persistence::Memory>;

// One requester stack and the direct-metadata cache it built from the provider.
struct Client_ {
    endpoint: Ep,
    remote: Remote,
    world: World<Family>,
}

// Read the committed output of an original requester operation.
fn output(client: &Client_, key: services::contract::OperationKey) -> (Value, u64) {
    let observe = client
        .world
        .services
        .grant(
            client.world.local,
            services::authority::Action::Observe,
            16_777_216,
        )
        .unwrap();
    let (_, completion) = client
        .world
        .runtime
        .completed(&peer::test_support::world::service_context(&observe), key)
        .unwrap();
    (completion.output, completion.price)
}

// Run one planned operation and return its committed output and price.
fn run(
    client: &Client_,
    provider: &Ep,
    stream: u32,
    plan: requests::Plan,
) -> Result<(Value, u64), Error> {
    match call(&client.endpoint, provider, stream, plan).result? {
        requests::Reply::Work(key) => Ok(output(client, key)),
        _ => Err(Error::Invalid),
    }
}

// The remote balance a requester owns from the provider's issuance.
fn owned(client: &Client_) -> u64 {
    let read = client
        .world
        .ledger_authority
        .grant(
            client.world.local,
            ledger::authority::Action::Read,
            16_777_216,
        )
        .unwrap();
    client
        .world
        .ledger
        .view(&ledger_context(&read), client.world.requester)
        .unwrap()
        .owned
}

// Build the indexer and two funded requesters connected to its metadata.
fn setup() -> (World<Family>, Ep, Client_, Client_, Arc<Known>) {
    let known = Arc::new(Known::default());
    let p = TestIdentity::new(2);
    let indexer_world = World::with_identities(
        p.identity(),
        TestIdentity::new(1).identity(),
        false,
        family(2, None),
    );
    let admin = indexer_world
        .ledger_authority
        .grant(
            p.identity(),
            ledger::authority::Action::Administer,
            16_777_216,
        )
        .unwrap();
    indexer_world
        .ledger
        .grant(
            &ledger_context(&admin),
            TestIdentity::new(3).identity(),
            100,
        )
        .unwrap();
    indexer_world
        .ledger
        .set_trust(
            &ledger_context(&admin),
            TestIdentity::new(3).identity(),
            ledger::accounting::Trust::new(1).unwrap(),
        )
        .unwrap();
    let indexer = endpoint_world(&indexer_world);
    let build = |identity: TestIdentity, seed: u8| {
        let world = World::with_identities(
            identity.identity(),
            p.identity(),
            true,
            family(seed, Some(known.clone())),
        );
        let endpoint = endpoint_world(&world);
        let cache =
            Arc::new(cache::PeerCache::new(world.registry.clone(), Default::default()).unwrap());
        call(&endpoint, &indexer, 1, requests::Plan::Board(cache.clone()))
            .result
            .unwrap();
        let o = offering(p.identity());
        call(
            &endpoint,
            &indexer,
            3,
            requests::Plan::Definition {
                cache: cache.clone(),
                offering: o.id.clone(),
            },
        )
        .result
        .unwrap();
        let selection = cache
            .selection(p.identity(), &o.id, &o.service, o.version)
            .unwrap();
        let terms = Terms::parse(&o, p.identity()).unwrap();
        Client_ {
            endpoint,
            remote: Remote::new(terms, selection, cache),
            world,
        }
    };
    let a = build(TestIdentity::new(1), 1);
    let c = build(TestIdentity::new(3), 3);
    (indexer_world, indexer, a, c, known)
}

// Index `records` by `client` and return the placements.
fn index(
    client: &Client_,
    indexer: &Ep,
    stream: u32,
    records: &[&Record],
) -> Vec<crate::modules::discovery::response::PlacementEntry> {
    let request = Request::Index(records.iter().map(|r| r.bytes().to_vec()).collect());
    let (plan, _) = client.remote.invoke(&request).unwrap();
    let (output, _) = run(client, indexer, stream, plan).unwrap();
    let Response::Index { placements, .. } = Response::parse(&output).unwrap() else {
        panic!("index")
    };
    placements
}

// Whether the requester's own allowance accounting refuses a plan: a second included check is refused while the requester
// processes the quote, before anything is sent, so the stream itself fails rather than returning a remote failure.
fn refused(client: &Client_, indexer: &Ep, stream: u32, plan: requests::Plan) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = call(&client.endpoint, indexer, stream, plan);
    }))
    .is_err()
}

// The requester-side outcome of a completed retention check with the original indexed bytes as expectation.
fn check_outcome(
    client: &Client_,
    key: services::contract::OperationKey,
    expected: &[u8],
) -> Result<Check, Error> {
    let observe = client
        .world
        .services
        .grant(
            client.world.local,
            services::authority::Action::Observe,
            16_777_216,
        )
        .unwrap();
    let context = peer::test_support::world::service_context(&observe);
    client
        .world
        .runtime
        .check_outcome(&context, key, Some(&expectation_value(expected)))
        .map_err(Error::from)
}

// Indexing and lookups complete over real endpoints at exact prices charged once, and a lookup result is the indexed record.
#[test]
fn indexing_and_lookups_complete_over_real_endpoints() {
    let (_world, indexer, a, c, _) = setup();
    let record = address(&TestIdentity::new(9), 1, 990, 1100);
    let placements = index(&a, &indexer, 5, &[&record]);
    assert_eq!(placements.len(), 1);
    assert_eq!(owned(&a), 100 - 5);
    let lookup = Request::ResolveIdentity(Lookup {
        target: record.signer(),
        record_limit: 2,
        indexer_limit: 2,
    });
    let (plan, price) = c.remote.invoke(&lookup).unwrap();
    assert_eq!(price, 1);
    let (output, charged) = run(&c, &indexer, 5, plan).unwrap();
    let Response::ResolveIdentity(found, 1) = Response::parse(&output).unwrap() else {
        panic!("resolve")
    };
    assert_eq!((charged, found.records), (1, vec![record.bytes().to_vec()]));
    assert_eq!(owned(&c), 100 - 1);
}

// DI-13 over real endpoints: the included check costs nothing and passes for the exact bytes; the one allowance is consumed, so
// a second check is refused; a placement whose bytes the indexer lost is reported as `discovery_record_unavailable`, which the
// requester judges a failure, and that also consumes its allowance.
#[test]
fn the_included_retention_check_runs_once_and_reports_lost_bytes() {
    let (world, indexer, a, _c, known) = setup();
    let record = address(&TestIdentity::new(9), 1, 990, 1100);
    let lost = address(&TestIdentity::new(8), 1, 990, 1100);
    let placements = index(&a, &indexer, 5, &[&record, &lost]);
    for p in &placements {
        known.0.lock().unwrap().insert((p.index_id, p.record_id));
    }
    let before = owned(&a);
    let plan = a
        .remote
        .check(placements[0].index_id, placements[0].record_id);
    let Ok(requests::Reply::Check(key)) = call(&a.endpoint, &indexer, 7, plan).result else {
        panic!("check completed")
    };
    assert_eq!(owned(&a), before, "the included check is free");
    assert_eq!(check_outcome(&a, key, record.bytes()), Ok(Check::Pass));
    assert_eq!(check_outcome(&a, key, lost.bytes()), Ok(Check::Fail));
    let again = a
        .remote
        .check(placements[0].index_id, placements[0].record_id);
    assert!(
        refused(&a, &indexer, 9, again),
        "the allowance was consumed"
    );
    world.family.indexer.store().lose(placements[1].index_id);
    let plan = a
        .remote
        .check(placements[1].index_id, placements[1].record_id);
    let reply = call(&a.endpoint, &indexer, 11, plan);
    assert_eq!(reply.result.err(), Some(Error::EvidenceUnavailable));
    let retry = a
        .remote
        .check(placements[1].index_id, placements[1].record_id);
    assert!(
        refused(&a, &indexer, 13, retry),
        "a reported loss consumed the allowance"
    );
}
