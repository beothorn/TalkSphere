//! The real Public Feeds family over real Peer Protocol endpoints with volatile adapters: two independently owned module stacks (the publisher and a reader)
//! exchange reads through quote, consent, reservation and commitment at the fixed read price, with inline and detached attachments, an interrupted delivery
//! and a separately authorized retry against changed content (PF-05, PF-09, PF-11).
use super::*;
use crate::modules::{
    board::{self, definition::Definition, offering::Offering},
    hosted_publications::journal::Journal,
    identity::{api::IdentityId, text},
    messaging::{
        ports::Signer,
        test_support::{SequenceEntropy, TestIdentity},
    },
    peer_protocol::test_support::world::{Family as WorldFamily, World, ledger_context},
    public_feeds::{
        message::{Attachment, Message},
        selector::ReadRequest,
        service::{
            client::Client, codec, provider::FeedProvider, standard::Catalogue, wire::Remote,
        },
        signing::sign,
        store::{FeedStore, text_content},
        terms::{Limits as FeedLimits, Terms},
    },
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

const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};

// One world's feed family: the requester client and the provider adapter over that world's own durable feed.
struct Family {
    client: Client,
    service: FeedProvider,
    feed: Arc<FeedStore>,
}

// The acceptance offering published by `issuer`, with limits large enough to carry an attachment that does not fit inline (above 4096 bytes).
fn offering(issuer: IdentityId) -> Offering {
    let mut o: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../public_feeds/fixtures/offering.json"
    ))
    .unwrap();
    o["creditIssuer"] = text::format(issuer).into();
    o["info"]["maximumAttachmentBytes"] = 10_000.into();
    o["info"]["maximumMessageBytes"] = 12_000.into();
    o["info"]["maximumResponseBytes"] = 24_000.into();
    let raw = serde_json::json!({"version":1,"providedServices":[o],"wantedServices":[]});
    board::offering::Board::parse(raw.to_string().as_bytes(), Default::default())
        .unwrap()
        .offerings
        .remove("open-social-feed")
        .unwrap()
}

// The limits the offering above advertises.
fn limits() -> FeedLimits {
    Terms::parse(&offering(IdentityId([2; 32]))).unwrap().limits
}

// A signed message of `seed`'s identity.
fn signed(seed: u8, id: u8, at: u64, body: &str, attachments: Vec<Attachment>) -> Message {
    let identity = TestIdentity::new(seed);
    let content = text_content([id; 32], identity.identity(), at, body, attachments);
    sign(&identity, content, &limits()).unwrap()
}

// A family for the identity with `seed`, serving three small messages m1=(100,id1), m2=(100,id2) and m3=(101,id3).
fn family(seed: u8) -> Arc<Family> {
    let identity = TestIdentity::new(seed);
    let feed = Arc::new(FeedStore::volatile(identity.identity(), limits(), 64));
    for (id, at) in [(1, 100), (2, 100), (3, 101)] {
        feed.insert(signed(seed, id, at, &format!("m{id}"), vec![]))
            .unwrap();
    }
    let catalogue = Catalogue::new(Default::default()).unwrap();
    let definition = catalogue
        .definition(&offering(identity.identity()))
        .unwrap();
    Arc::new(Family {
        client: Client::new(definition, &catalogue, BUDGET).unwrap(),
        service: FeedProvider::new(
            identity.identity(),
            feed.clone(),
            Journal::volatile(64),
            Arc::new(SequenceEntropy::new(u64::from(seed))),
            BUDGET,
            65536,
        )
        .unwrap(),
        feed,
    })
}

impl WorldFamily for Family {
    // Each world publishes the pinned offering with itself as credit issuer.
    fn offering(&self, issuer: IdentityId) -> Offering {
        offering(issuer)
    }
    // The real pinned catalogue recognizes the feed contract.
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
    selection: board::selection::Selection,
    cache: Arc<cache::PeerCache>,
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

// Build the two stacks, fund the reader at the publisher and connect the reader to the provider's metadata.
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
        let terms = Terms::parse(&o).unwrap();
        Client_ {
            endpoint,
            remote: Remote::new(terms, selection.clone(), cache.clone()),
            selection,
            cache,
            world,
        }
    };
    let reader = build(TestIdentity::new(3), 3);
    (provider_world, provider, reader, ())
}

// A read of `request` with the reader's own fixed-price plan.
fn read(client: &Client_, request: &ReadRequest) -> requests::Plan {
    client.remote.read(request).unwrap().0
}

// The ids of the messages in a committed read output.
fn ids(output: &Value) -> Vec<u8> {
    codec::parse_output(output)
        .unwrap()
        .messages
        .iter()
        .map(|m| m.content.message_id[0])
        .collect()
}

// Every read completes over real endpoints at the fixed price 3, charged once: the first page, the page after its cursor and an empty page each have an explicit
// plan and charge; an out-of-range limit is refused locally and costs nothing.
#[test]
fn every_read_completes_over_real_endpoints_at_the_fixed_price() {
    let (_world, publisher, reader, ()) = setup();
    let (plan, price) = reader.remote.read(&ReadRequest::latest(2)).unwrap();
    assert_eq!(price, 3);
    let (output, charged) = run(&reader, &publisher, 5, plan).unwrap();
    let page = codec::parse_output(&output).unwrap();
    assert_eq!(
        (charged, ids(&output), page.more, page.selector.as_str()),
        (3, vec![3, 2], true, "latest")
    );
    assert_eq!(owned(&reader), 100 - 3);
    let next = ReadRequest::latest(2).after(page.messages.last().unwrap());
    let (output, _) = run(&reader, &publisher, 7, read(&reader, &next)).unwrap();
    assert_eq!(ids(&output), vec![1]);
    assert_eq!(owned(&reader), 94);
    let none = ReadRequest::from_parts("since", Some(10_000), None, None, None, 2).unwrap();
    let (output, charged) = run(&reader, &publisher, 9, read(&reader, &none)).unwrap();
    let page = codec::parse_output(&output).unwrap();
    assert_eq!((charged, page.messages.len(), page.more), (3, 0, false));
    assert_eq!(owned(&reader), 91);
    assert!(reader.remote.read(&ReadRequest::latest(0)).is_err());
    assert!(reader.remote.read(&ReadRequest::latest(11)).is_err());
    assert_eq!(owned(&reader), 91);
}

// The spending ceiling is the reader's own exact price: a quote above the price the reader calculates (stale terms) is refused before anything is reserved.
#[test]
fn a_quote_above_the_readers_own_price_is_refused() {
    let (_world, publisher, reader, ()) = setup();
    let mut cheap = *reader.remote.terms();
    cheap.read_price = 1;
    let remote = Remote::new(cheap, reader.selection.clone(), reader.cache.clone());
    let (plan, price) = remote.read(&ReadRequest::latest(2)).unwrap();
    assert_eq!(price, 1);
    assert!(run(&reader, &publisher, 5, plan).is_err());
    assert_eq!(owned(&reader), 100);
}

// Attachments travel inside the complete message: a small one inline and one above the inline limit (4096 bytes) as a detached value. Both arrive with exact bytes,
// sizes and hashes and every message still verifies after the real endpoint transfer.
#[test]
fn inline_and_detached_attachments_arrive_exactly() {
    let (world, publisher, reader, ()) = setup();
    let small: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
    let large: Vec<u8> = (0..9000u32).map(|i| (i % 249) as u8).collect();
    let small_attachment =
        Attachment::new("image/png", Some("s.png"), Some("small"), small.clone()).unwrap();
    let large_attachment =
        Attachment::new("application/octet-stream", None, None, large.clone()).unwrap();
    world
        .family
        .feed
        .insert(signed(2, 20, 200, "inline", vec![small_attachment]))
        .unwrap();
    world
        .family
        .feed
        .insert(signed(2, 21, 201, "", vec![large_attachment]))
        .unwrap();
    let (output, charged) = run(
        &reader,
        &publisher,
        5,
        read(&reader, &ReadRequest::latest(2)),
    )
    .unwrap();
    assert_eq!(charged, 3);
    let page = codec::parse_output(&output).unwrap();
    assert_eq!(ids(&output), vec![21, 20]);
    assert_eq!(page.messages[0].content.attachments[0].data, large);
    assert_eq!(page.messages[1].content.attachments[0].data, small);
    assert!(large.len() > crate::modules::peer_protocol::inline::INLINE_MAX);
    let publisher_id = TestIdentity::new(2).identity();
    for message in &page.messages {
        assert_eq!(
            crate::modules::public_feeds::signing::verify(message, publisher_id, &limits()),
            Ok(())
        );
    }
    assert_eq!(owned(&reader), 97);
}

// An interrupted delivery completes nothing and charges nothing; the retry is a new, separately authorized read at a new price that sees the changed feed.
#[test]
fn an_interrupted_delivery_costs_nothing_and_a_retry_sees_new_content() {
    let (world, publisher, reader, ()) = setup();
    let large: Vec<u8> = vec![7; 9000];
    let attachment = Attachment::new("application/octet-stream", None, None, large).unwrap();
    world
        .family
        .feed
        .insert(signed(2, 30, 300, "big", vec![attachment]))
        .unwrap();
    let plan = read(&reader, &ReadRequest::latest(1));
    let interrupted = call_interrupted(&reader.endpoint, &publisher, 5, plan, 2);
    assert!(!matches!(interrupted, Some(Ok(requests::Reply::Work(_)))));
    assert_eq!(owned(&reader), 100, "an interrupted read is never charged");
    // The reader never learned an outcome, so its operation stays undecided (neither committed nor aborted) instead of being guessed, and nothing retries it.
    let key = services::contract::OperationKey {
        requester: reader.world.local,
        connection: [29; 32],
        stream: 5,
    };
    let observe = reader
        .world
        .services
        .grant(
            reader.world.local,
            services::authority::Action::Observe,
            16_777_216,
        )
        .unwrap();
    let status = reader
        .world
        .runtime
        .status(&peer::test_support::world::service_context(&observe), key)
        .unwrap();
    assert_eq!(status, Some(services::runtime::Phase::Executing));
    // The feed changes before the reader decides to retry; the retry is a new invocation with its own quote and charge.
    world
        .family
        .feed
        .insert(signed(2, 31, 400, "newer", vec![]))
        .unwrap();
    let (output, charged) = run(
        &reader,
        &publisher,
        7,
        read(&reader, &ReadRequest::latest(1)),
    )
    .unwrap();
    assert_eq!((ids(&output), charged), (vec![31], 3));
    assert_eq!(owned(&reader), 97);
}

// Drive one exchange but stop delivering the provider's records after `deliver` of them, then cancel both streams, as a connection loss would.
fn call_interrupted(
    requester: &Ep,
    provider: &Ep,
    stream: u32,
    plan: requests::Plan,
    deliver: usize,
) -> Option<Result<requests::Reply, Error>> {
    use crate::modules::transport::api::{CancellationReason, FailureOrigin};
    let (local, peer) = (requester.0.config.local, provider.0.config.local);
    let client_scope = Scope {
        local,
        peer,
        connection: [29; 32],
        stream,
        deadline: Instant::now() + Duration::from_secs(60),
    };
    let server_scope = Scope {
        local: peer,
        peer: local,
        ..client_scope
    };
    let (call, completed) = requester.request(plan);
    let mut outgoing = peer::engine::bridge::test_support::output(2_000_000);
    let mut incoming = peer::engine::bridge::test_support::output(2_000_000);
    let mut client = call
        .open(client_scope, Direction::Local, &mut outgoing)
        .unwrap();
    let mut server = provider
        .open(server_scope, Direction::Remote, &mut incoming)
        .unwrap();
    let (mut client_end, mut delivered) = (false, 0);
    for _ in 0..128 {
        for record in drain(&mut outgoing) {
            server.record(record, &mut incoming).unwrap();
        }
        if ended(&outgoing) && !client_end {
            server.remote_end(&mut incoming).unwrap();
            client_end = true;
        }
        for record in drain(&mut incoming) {
            if delivered < deliver {
                client.record(record, &mut outgoing).unwrap();
                delivered += 1;
            }
        }
        if delivered >= deliver && client_end {
            break;
        }
    }
    let cancelled = || StreamOutcome::Cancelled {
        origin: FailureOrigin::Peer,
        reason: CancellationReason::Cancelled,
    };
    let _ = server.closed(cancelled());
    let _ = client.closed(cancelled());
    completed.try_recv().ok().map(|c| c.result)
}
