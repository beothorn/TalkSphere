//! The feed service through the real Services coordinator, Board and Ledger (PF-05 to PF-09): every `read` is quoted at the fixed price, charged once and returns
//! exactly the staged page; invalid and unauthorized reads cost nothing, and an empty page is a charged success.
use super::{client::Client, codec, provider::FeedProvider, standard::Catalogue};
use crate::modules::{
    board,
    hosted_publications::journal::Journal,
    identity::api::IdentityId,
    ledger,
    messaging::{
        ports::Signer,
        test_support::{SequenceEntropy, TestIdentity},
    },
    public_feeds::{
        message::tests::wide,
        selector::ReadRequest,
        signing::tests::VectorPublisher,
        store::{FeedStore, tests::message},
        terms::tests::offering,
    },
    services::{
        self, Error,
        authority::{Action, Authority, Grant},
        contract::{Context, OperationKey},
        handler::{Blob, Peer},
        quote::{BoardCurrent, Issue, Quoter},
        runtime::{Config, Coordinator, Decision, Payment},
        value::{Budget, Value},
    },
};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};

struct Rig {
    feed: Arc<FeedStore>,
    runtime: Coordinator<services::persistence::Memory>,
    registry: Arc<services::registry::Registry>,
    authority: Arc<Authority>,
    board: board::state::Provider,
    snapshot: board::contract::Snapshot,
    board_select: board::authority::Grant,
    quoter: Quoter,
    bank: Arc<ledger::state::Ledger<ledger::persistence::Memory>>,
    ledger_auth: Arc<ledger::authority::Authority>,
    coordinate: Grant,
    invoke: Grant,
    observe: Grant,
    local: IdentityId,
    visitor: TestIdentity,
    deadline: Instant,
}

impl Rig {
    fn context<'a>(&self, grant: &'a Grant) -> Context<'a> {
        Context {
            version: 1,
            grant,
            deadline: self.deadline,
            cancelled: false,
        }
    }

    // Quote, accept, admit, supply the input, execute and stage one get by the visitor.
    fn stage(&self, stream: u32, input: Value, maximum: u64) -> Result<OperationKey, Error> {
        let remote = self.visitor.identity();
        let key = OperationKey {
            requester: remote,
            connection: [9; 32],
            stream,
        };
        let peer = Peer {
            local: self.local,
            remote,
            key,
        };
        let (cc, ic) = (self.context(&self.coordinate), self.context(&self.invoke));
        let bs = board::contract::Context {
            grant: &self.board_select,
            deadline: self.deadline,
            cancelled: false,
        };
        let o = offering();
        let selection = self
            .board
            .select(
                &bs,
                &self.snapshot,
                &board::selection::Request {
                    id: &o.id,
                    service: "cr2se.open-social-messaging",
                    version: 1,
                    description: &o.description,
                    other: remote,
                    authenticated: true,
                },
            )
            .map_err(|_| Error::Unavailable)?;
        let authorized = services::authorization::authorize(
            &ic,
            &self.authority,
            self.local,
            &self.registry,
            selection,
            peer,
            None,
        )?;
        let assessed = services::assessment::assess(
            &ic,
            &self.authority,
            authorized,
            &input,
            Default::default(),
        )?;
        let quote = self.quoter.issue(
            &ic,
            Issue {
                assessed,
                bytes: Blob::new(vec![stream as u8], 1)?,
                maximum,
                expires: self.deadline,
            },
        )?;
        let accepted = self.quoter.accept(
            &ic,
            &quote,
            peer,
            quote.hash(),
            &BoardCurrent {
                owner: &self.board,
                context: &bs,
            },
        )?;
        self.runtime.admit(&cc, accepted, Payment::default())?;
        self.runtime.supply_input(&cc, key, input)?;
        self.runtime.start(&cc, key)?;
        self.runtime.stage(&cc, key)?;
        Ok(key)
    }

    // Run one get through the whole coordinator and return its retained output and price.
    fn run(&self, stream: u32, input: Value, maximum: u64) -> Result<(Value, u64), Error> {
        let key = self.stage(stream, input, maximum)?;
        let (cc, oc) = (self.context(&self.coordinate), self.context(&self.observe));
        self.runtime.prepare(&cc, key)?;
        self.runtime.decide(&cc, key, Decision::Commit)?;
        self.runtime.commit(&cc, key)?;
        let result = self.runtime.result(&oc, key)?;
        Ok((result.output, result.price))
    }

    // The balance the publisher has recognized for the visitor's issuer account.
    fn balance(&self) -> u64 {
        let read = self
            .ledger_auth
            .grant(self.local, ledger::authority::Action::Read, 1_000_000)
            .unwrap();
        self.bank
            .view(
                &ledger::contract::Context {
                    version: 1,
                    grant: &read,
                    deadline: self.deadline,
                    cancelled: false,
                },
                self.visitor.identity(),
            )
            .unwrap()
            .issued
    }
}

fn rig() -> Rig {
    let deadline = Instant::now() + Duration::from_secs(120);
    let local = VectorPublisher::new().identity();
    let visitor = TestIdentity::new(3);
    let ledger_auth = Arc::new(ledger::authority::Authority::new());
    let admin = ledger_auth
        .grant(local, ledger::authority::Action::Administer, 1_000_000)
        .unwrap();
    let lc = ledger::contract::Context {
        version: 1,
        grant: &admin,
        deadline,
        cancelled: false,
    };
    let bank = Arc::new(
        ledger::state::Ledger::initialize(
            local,
            ledger_auth.clone(),
            ledger::persistence::Memory::default(),
            Default::default(),
            &lc,
            10_000,
            100,
        )
        .unwrap(),
    );
    bank.grant(&lc, visitor.identity(), 1000).unwrap();
    bank.set_trust(
        &lc,
        visitor.identity(),
        ledger::accounting::Trust::new(1).unwrap(),
    )
    .unwrap();
    let coordinate_ledger = ledger_auth
        .grant(local, ledger::authority::Action::Coordinate, 1_000_000)
        .unwrap();
    let accounting = Arc::new(services::accounting::Ledger::new(
        bank.clone(),
        coordinate_ledger,
        Default::default(),
    ));
    let feed = Arc::new(FeedStore::volatile(local, wide(), 64));
    for (id, at) in [(1, 100), (2, 100), (3, 101)] {
        feed.insert(message(id, at, &format!("m{id}"))).unwrap();
    }
    let provider = Arc::new(
        FeedProvider::new(
            local,
            feed.clone(),
            Journal::volatile(64),
            Arc::new(SequenceEntropy::new(1)),
            BUDGET,
            65536,
        )
        .unwrap(),
    );
    let catalogue = Arc::new(Catalogue::new(Default::default()).unwrap());
    let definition = catalogue.definition(&offering()).unwrap();
    let family = Arc::new(Client::new(definition.clone(), &catalogue, BUDGET).unwrap());
    let authority = Arc::new(Authority::new());
    let registry = Arc::new(
        services::registry::Registry::new(local, authority.clone(), Default::default(), catalogue)
            .unwrap(),
    );
    let register = authority.grant(local, Action::Register, 1_000_000).unwrap();
    let rc = Context {
        version: 1,
        grant: &register,
        deadline,
        cancelled: false,
    };
    registry.register(&rc, family, Some(provider)).unwrap();
    let runtime = Coordinator::open(
        Config {
            local,
            authority: authority.clone(),
            limits: Default::default(),
        },
        &rc,
        services::persistence::Memory::default(),
        accounting,
        registry.clone(),
        true,
    )
    .unwrap();
    let board_auth = Arc::new(board::authority::Authority::new());
    let board = board::state::Provider::new(
        local,
        board_auth.clone(),
        Default::default(),
        registry.clone(),
    )
    .unwrap();
    let publish = board_auth
        .grant(local, board::authority::Action::Publish, 1_000_000)
        .unwrap();
    let board_select = board_auth
        .grant(local, board::authority::Action::Select, 1_000_000)
        .unwrap();
    let bp = board::contract::Context {
        grant: &publish,
        deadline,
        cancelled: false,
    };
    let mut published = offering().source.clone();
    published["creditIssuer"] = crate::modules::identity::text::format(local).into();
    let raw = serde_json::json!({"version":1,"providedServices":[published],"wantedServices":[]});
    let definitions = BTreeMap::from([(offering().id, definition.document.bytes().to_vec())]);
    let prepared = board::prepared::Prepared::new(
        local,
        &serde_json::to_vec(&raw).unwrap(),
        &definitions,
        Default::default(),
        registry.as_ref(),
    )
    .unwrap();
    let snapshot = board.publish(&bp, prepared).unwrap();
    let quoter = Quoter::new(local, authority.clone(), Default::default()).unwrap();
    let coordinate = authority
        .grant(local, Action::Coordinate, 1_000_000)
        .unwrap();
    let invoke = authority.grant(local, Action::Invoke, 1_000_000).unwrap();
    let observe = authority.grant(local, Action::Observe, 1_000_000).unwrap();
    Rig {
        feed,
        runtime,
        registry,
        authority,
        board,
        snapshot,
        board_select,
        quoter,
        bank,
        ledger_auth,
        coordinate,
        invoke,
        observe,
        local,
        visitor,
        deadline,
    }
}

fn read(request: &ReadRequest) -> Value {
    codec::request_value(request)
}

// PF-05, PF-09, PF-07: each read is quoted at the fixed price 3 and charged once; an empty page is a charged success, a repeated read is a new charge that sees the
// current feed, and invalid requests fail without any charge.
#[test]
fn every_read_is_charged_once_at_the_fixed_price() {
    let rig = rig();
    let (output, price) = rig.run(1, read(&ReadRequest::latest(2)), 3).unwrap();
    let page = codec::parse_output(&output).unwrap();
    assert_eq!(
        (
            price,
            page.messages.len(),
            page.more,
            page.price,
            page.selector.as_str()
        ),
        (3, 2, true, 3, "latest")
    );
    assert_eq!(rig.balance(), 997);
    // The next page continues after the last returned message and costs a separate fixed price.
    let next = ReadRequest::latest(2).after(page.messages.last().unwrap());
    let (second, price) = rig.run(2, read(&next), 3).unwrap();
    let second = codec::parse_output(&second).unwrap();
    assert_eq!((price, second.messages.len(), second.more), (3, 1, false));
    assert_eq!(rig.balance(), 994);
    // A page that matches nothing is still a charged success.
    let none = ReadRequest::from_parts("since", Some(10_000), None, None, None, 2).unwrap();
    let (empty, price) = rig.run(3, read(&none), 3).unwrap();
    let empty = codec::parse_output(&empty).unwrap();
    assert_eq!((price, empty.messages.len(), empty.more), (3, 0, false));
    assert_eq!(rig.balance(), 991);
    // Invalid requests, an unknown selector, a limit above the offering and a quote above the reader's own maximum cost nothing.
    assert!(rig.run(4, read(&ReadRequest::latest(11)), 3).is_err());
    assert!(rig.run(5, read(&ReadRequest::latest(0)), 3).is_err());
    let Value::Object(mut bad) = read(&ReadRequest::latest(2)) else {
        unreachable!()
    };
    bad.retain(|(n, _)| n != "selector");
    bad.push(("selector".into(), Value::String("oldest".into())));
    assert!(rig.run(6, Value::Object(bad), 3).is_err());
    assert!(rig.run(7, read(&ReadRequest::latest(2)), 2).is_err());
    assert_eq!(rig.balance(), 991);
    // After a local publication a new read sees the new message at a new charge.
    rig.feed.insert(message(9, 500, "fresh")).unwrap();
    let (fresh, price) = rig.run(8, read(&ReadRequest::latest(1)), 3).unwrap();
    let fresh = codec::parse_output(&fresh).unwrap();
    assert_eq!((price, fresh.messages[0].content.message_id[0]), (3, 9));
    assert_eq!(rig.balance(), 988);
    let _ = (&rig.registry, &rig.authority);
}
