//! The real File Sharing family over real Peer Protocol endpoints with volatile adapters: a host and a downloader exchange
//! paid manifests, pieces and catalog pages through quote, consent, reservation and commitment, including the uncharged
//! `share_unavailable` rejection.
use super::*;
use crate::modules::{
    board::{definition::Definition, offering::Offering},
    discovery::codec::ShareId,
    file_sharing::{
        check,
        host::{Catalog, Engine, Store, store},
        manifest::{
            Limits, Manifest, PieceSize,
            build::{self, tests::Scratch},
        },
        request::{Range, Request},
        response::Response,
        service::{
            client::{Client, Manifests},
            journal::Journal,
            participant::Participant,
            provider::ServiceProvider,
        },
        standard::Catalogue,
        terms::{
            Terms,
            tests::{fixture_source, try_offering},
        },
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
use std::{collections::BTreeMap, sync::Mutex};

const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};

// The downloader's verified manifests.
#[derive(Default)]
struct Held(Mutex<BTreeMap<ShareId, Arc<Manifest>>>);
impl Manifests for Held {
    fn manifest(&self, share: ShareId) -> Option<Arc<Manifest>> {
        self.0.lock().unwrap().get(&share).cloned()
    }
}

// The host's own store.
struct Hosted(Arc<Engine>);
impl Manifests for Hosted {
    fn manifest(&self, share: ShareId) -> Option<Arc<Manifest>> {
        self.0.store().manifest(share)
    }
}

// One world's File Sharing family over its own engine.
struct Family {
    client: Client,
    service: ServiceProvider,
    engine: Arc<Engine>,
    _dirs: Vec<Scratch>,
}

// The fixture offering published by `issuer`.
fn offering(issuer: IdentityId) -> Offering {
    let mut o = fixture_source();
    o["creditIssuer"] = text::format(issuer).into();
    try_offering(o).unwrap()
}

// A family for the identity with `seed`; `known` answers for a downloader's manifests.
fn family(seed: u8, known: Option<Arc<Held>>) -> Arc<Family> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let unique = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = Scratch::new(&format!("endpoint-{seed}-{unique}"));
    let identity = TestIdentity::new(seed);
    let clock = Arc::new(FixedClock::at(1000));
    let terms = Terms::parse(&offering(identity.identity()), identity.identity()).unwrap();
    let shares = Store::open(&dir.0.join("shares"), store::tests::limits()).unwrap();
    let source = Scratch::new(&format!("endpoint-src-{seed}-{unique}"));
    std::fs::write(source.0.join("a.bin"), content()).unwrap();
    let built = build::build(
        &source.0,
        PieceSize::new(16_384).unwrap(),
        Limits {
            bytes: 32_768,
            files: 16,
        },
    )
    .unwrap();
    shares
        .import(&built.manifest, |i| {
            built.tree.open(&built.manifest.files()[i].path)
        })
        .unwrap();
    let engine = Arc::new(Engine::new(
        terms,
        shares,
        Catalog::open(&dir.0.join("records"), 100, &terms).unwrap(),
        Arc::new(TestIdentity::new(seed)),
        clock,
    ));
    let participant = Arc::new(Participant::new(
        Journal::volatile(64),
        Arc::new(SequenceEntropy::new(u64::from(seed) + 100)),
    ));
    participant.recover();
    let catalogue = Catalogue::new(Default::default()).unwrap();
    let definition = catalogue
        .definition(&offering(identity.identity()))
        .unwrap();
    let manifests: Arc<dyn Manifests> = match known {
        Some(known) => known,
        None => Arc::new(Hosted(engine.clone())),
    };
    Arc::new(Family {
        client: Client::new(definition, &catalogue, manifests, BUDGET).unwrap(),
        service: ServiceProvider::new(engine.clone(), participant, BUDGET, 65536).unwrap(),
        engine,
        _dirs: vec![dir, source],
    })
}

// The shared file content: two pieces.
fn content() -> Vec<u8> {
    (0..16_385u32).map(|i| (i % 251) as u8).collect()
}

impl WorldFamily for Family {
    // Each world publishes the fixture offering with itself as credit issuer.
    fn offering(&self, issuer: IdentityId) -> Offering {
        offering(issuer)
    }
    // The pinned catalogue recognizes the contract.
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

// Build the host and one funded downloader connected to its metadata.
fn setup() -> (World<Family>, Ep, Client_, Arc<Held>) {
    let known = Arc::new(Held::default());
    let p = TestIdentity::new(2);
    let host_world = World::with_identities(
        p.identity(),
        TestIdentity::new(3).identity(),
        false,
        family(2, None),
    );
    let admin = host_world
        .ledger_authority
        .grant(
            p.identity(),
            ledger::authority::Action::Administer,
            16_777_216,
        )
        .unwrap();
    host_world
        .ledger
        .grant(
            &ledger_context(&admin),
            TestIdentity::new(3).identity(),
            100,
        )
        .unwrap();
    host_world
        .ledger
        .set_trust(
            &ledger_context(&admin),
            TestIdentity::new(3).identity(),
            ledger::accounting::Trust::new(1).unwrap(),
        )
        .unwrap();
    let host = endpoint_world(&host_world);
    let identity = TestIdentity::new(3);
    let world = World::with_identities(
        identity.identity(),
        p.identity(),
        true,
        family(3, Some(known.clone())),
    );
    let endpoint = endpoint_world(&world);
    let cache =
        Arc::new(cache::PeerCache::new(world.registry.clone(), Default::default()).unwrap());
    call(&endpoint, &host, 1, requests::Plan::Board(cache.clone()))
        .result
        .unwrap();
    let o = offering(p.identity());
    call(
        &endpoint,
        &host,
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
    let client = Client_ {
        endpoint,
        remote: Remote::new(terms, selection, cache),
        world,
    };
    (host_world, host, client, known)
}

// The share the host world seeded.
fn share(world: &World<Family>) -> ShareId {
    world.family.engine.store().shares()[0]
}

// A manifest, then both pieces and the catalog complete over real endpoints at exact prices charged once, and the pieces
// verify against the manifest the downloader verified.
#[test]
fn manifest_pieces_and_catalog_complete_over_real_endpoints() {
    let (world, host, downloader, known) = setup();
    let id = share(&world);
    let request = Request::Manifest {
        share_id: id,
        maximum_manifest_bytes: 4096,
    };
    let (plan, ceiling) = downloader.remote.invoke(&request, None, 1000).unwrap();
    let (output, charged) = run(&downloader, &host, 5, plan).unwrap();
    assert!(charged <= ceiling);
    let Response::Manifest {
        manifest: bytes, ..
    } = Response::parse(&output).unwrap()
    else {
        panic!("manifest")
    };
    let manifest = Arc::new(
        Manifest::decode(
            &bytes,
            Limits {
                bytes: 4096,
                files: 16,
            },
        )
        .unwrap(),
    );
    known.0.lock().unwrap().insert(id, manifest.clone());
    let range = Range {
        file_index: 0,
        first_piece: 0,
        piece_count: 2,
    };
    let request = Request::Download {
        share_id: id,
        range,
    };
    let (plan, price) = downloader
        .remote
        .invoke(&request, Some(&manifest), 1000)
        .unwrap();
    assert_eq!(price, 2);
    let (output, charged_data) = run(&downloader, &host, 7, plan).unwrap();
    assert_eq!(charged_data, 2);
    let response = Response::parse(&output).unwrap();
    assert_eq!(
        check::download(&request, &response, &manifest, downloader.remote.terms()),
        Check::Pass
    );
    let Response::Download { data, .. } = response else {
        panic!("download")
    };
    assert_eq!(data, content());
    let (plan, _) = downloader
        .remote
        .invoke(
            &Request::Catalog {
                after: None,
                limit: 2,
            },
            None,
            1000,
        )
        .unwrap();
    let (output, catalog_price) = run(&downloader, &host, 9, plan).unwrap();
    assert_eq!(catalog_price, 3);
    assert!(matches!(
        Response::parse(&output).unwrap(),
        Response::Catalog { more: false, .. }
    ));
    assert_eq!(owned(&downloader), 100 - charged - 2 - 3);
}

// A share the host does not hold is refused with `share_unavailable` and costs nothing.
#[test]
fn an_unhosted_share_is_refused_without_charge() {
    let (_world, host, downloader, _) = setup();
    let request = Request::Manifest {
        share_id: ShareId([9; 32]),
        maximum_manifest_bytes: 4096,
    };
    let (plan, _) = downloader.remote.invoke(&request, None, 1000).unwrap();
    let result = call(&downloader.endpoint, &host, 5, plan).result;
    assert_eq!(result.err(), Some(Error::ShareUnavailable));
    assert_eq!(owned(&downloader), 100);
}
