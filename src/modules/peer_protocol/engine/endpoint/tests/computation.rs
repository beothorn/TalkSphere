//! The real Computation family over real Peer Protocol endpoints with volatile adapters: a provider and a requester
//! exchange computations through quote, consent, reservation of the maximum price and settlement of the metered price.
use super::*;
use crate::modules::{
    board::{definition::Definition, offering::Offering},
    computation::{
        completion::{Completion as Record, Outcome},
        input::Input,
        runtime::{
            self,
            engine::Evaluation,
            launcher::{Event, Executor, Observation},
            pair::RuntimePair,
            worker::Request,
        },
        service::{
            client::Client,
            journal::Journal,
            provider::{Admission, ComputationProvider},
        },
        standard::Catalogue,
        terms::{self, Terms},
        wire::Remote,
    },
    identity::{api::IdentityId, text},
    messaging::{
        ports::Signer,
        test_support::{SequenceEntropy, TestIdentity},
    },
    peer_protocol::test_support::world::{Family as WorldFamily, World, ledger_context},
    services::{
        handler::{
            Assessment, Blob, Check, Completion, Invocation as ServiceInvocation, Peer, Provider,
            Requester, Status,
        },
        input::Input as ServiceInput,
        validation::Semantics,
        value::Budget,
    },
};
use std::time::Duration;

const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};

// A runtime whose observations are scripted by source, 1200.1 ms after the clock starts.
struct Scripted;

impl Executor for Scripted {
    // `6*7` is 42, `throw 1` a language error, `for(;;){}` reaches the limit and anything else fails the worker.
    fn run(&self, request: &Request, _limit_ms: u64) -> Observation {
        let event = match request.source.as_str() {
            "6*7" => Event::Evaluated(Evaluation::Result("42".into())),
            "throw 1" => Event::Evaluated(Evaluation::Error(None)),
            "for(;;){}" => Event::LimitReached,
            _ => Event::Failed,
        };
        Observation {
            event,
            elapsed: Duration::from_micros(1_200_100),
        }
    }
}

// One world's Computation family: the requester client and the provider adapter.
struct Family {
    client: Client,
    service: ComputationProvider,
}

// The pinned offering published by `issuer`.
fn offering(issuer: IdentityId) -> Offering {
    let mut o = terms::tests::source();
    o["creditIssuer"] = text::format(issuer).into();
    terms::tests::try_offering(o).unwrap()
}

// A family for the identity with `seed`, trusting every requester.
fn family(seed: u8) -> Arc<Family> {
    let identity = TestIdentity::new(seed);
    let catalogue = Catalogue::new(Default::default()).unwrap();
    let definition = catalogue
        .definition(&offering(identity.identity()))
        .unwrap();
    let admission = Admission {
        trusted: Arc::new(|_| true),
        per_identity: 1,
        node_wide: 2,
        source_bytes: 1024,
        memory_bytes: 1 << 30,
    };
    Arc::new(Family {
        client: Client::new(definition, &catalogue, BUDGET).unwrap(),
        service: ComputationProvider::new(
            identity.identity(),
            Arc::new(Scripted),
            Journal::volatile(64),
            Arc::new(SequenceEntropy::new(u64::from(seed))),
            admission,
            BUDGET,
            65536,
        )
        .unwrap(),
    })
}

impl WorldFamily for Family {
    // Each world publishes the pinned offering with itself as credit issuer.
    fn offering(&self, issuer: IdentityId) -> Offering {
        offering(issuer)
    }
    // The real pinned catalogue recognizes the Computation contract.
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
        input: &ServiceInput,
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

// Build the two stacks, fund the requester at the provider and connect the requester to the provider's metadata.
fn setup() -> (World<Family>, Ep, Client_, ()) {
    let (p, a, c) = (
        TestIdentity::new(2),
        TestIdentity::new(1),
        TestIdentity::new(3),
    );
    let provider_world = World::with_identities(p.identity(), a.identity(), false, family(2));
    let admin = provider_world
        .ledger_authority
        .grant(
            p.identity(),
            ledger::authority::Action::Administer,
            16_777_216,
        )
        .unwrap();
    provider_world
        .ledger
        .grant(&ledger_context(&admin), c.identity(), 100)
        .unwrap();
    provider_world
        .ledger
        .set_trust(
            &ledger_context(&admin),
            c.identity(),
            ledger::accounting::Trust::new(1).unwrap(),
        )
        .unwrap();
    let provider = endpoint_world(&provider_world);
    let build = |identity: TestIdentity, seed: u8| {
        let world = World::with_identities(identity.identity(), p.identity(), true, family(seed));
        let endpoint = endpoint_world(&world);
        let cache =
            Arc::new(cache::PeerCache::new(world.registry.clone(), Default::default()).unwrap());
        call(
            &endpoint,
            &provider,
            1,
            requests::Plan::Board(cache.clone()),
        )
        .result
        .unwrap();
        let o = offering(p.identity());
        call(
            &endpoint,
            &provider,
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
    let requester = build(TestIdentity::new(3), 3);
    (provider_world, provider, requester, ())
}

// A JavaScript input of `source` with the 60 s limit.
fn input(source: &str) -> Input {
    Input {
        pair: runtime::installed().remove(0),
        source: source.into(),
        limit_ms: 60_000,
    }
}

// Every outcome completes over real endpoints for a requester holding 100 credits: 60 are reserved and the metered price is settled, so a result and
// an error cost 2 and a reached limit 60; a worker failure costs nothing.
#[test]
fn every_outcome_settles_its_metered_price_over_real_endpoints() {
    let (_world, provider, requester, ()) = setup();
    let terms = requester.remote.terms().clone();
    let expected = [
        ("6*7", Outcome::Result("42".into()), 2),
        ("throw 1", Outcome::ExecutionError(None), 2),
        ("for(;;){}", Outcome::TimeLimitReached, 60),
    ];
    let mut spent = 0;
    for (stream, (source, outcome, price)) in [5, 7, 9].into_iter().zip(expected) {
        let (plan, maximum) = requester.remote.invoke(&input(source), 60).unwrap();
        assert_eq!(maximum, 60);
        let (output, charged) = run(&requester, &provider, stream, plan).unwrap();
        let record = Record::parse(&output, &terms, &input(source)).unwrap();
        assert_eq!((record.outcome, charged), (outcome, price), "{source}");
        spent += price;
        assert_eq!(owned(&requester), 100 - spent);
    }
    let (plan, _) = requester.remote.invoke(&input("fail"), 60).unwrap();
    assert!(run(&requester, &provider, 11, plan).is_err());
    assert_eq!(owned(&requester), 100 - spent);
}

// Refusals before acceptance cost nothing: an unadvertised pair or a limit outside the range is refused locally, a
// spending bound below the maximum price is refused by the remote, and a source the provider's local bound refuses fails
// at assessment.
#[test]
fn refusals_before_acceptance_are_uncharged() {
    let (_world, provider, requester, ()) = setup();
    let other = Input {
        pair: RuntimePair::new("lua", "5.4").unwrap(),
        ..input("6*7")
    };
    assert!(requester.remote.invoke(&other, 60).is_err());
    assert!(
        requester
            .remote
            .invoke(
                &Input {
                    limit_ms: 60_001,
                    ..input("6*7")
                },
                100
            )
            .is_err()
    );
    assert!(requester.remote.invoke(&input("6*7"), 59).is_err());
    let (plan, _) = requester
        .remote
        .invoke(&input(&"1".repeat(1025)), 60)
        .unwrap();
    assert!(run(&requester, &provider, 5, plan).is_err());
    assert_eq!(owned(&requester), 100);
}
