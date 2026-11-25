//! SV-09 with feed reads (PF-13): every coordination boundary reopens independent Services, Ledger and feed files.
//!
//! A node is built over three separately protected directories (the Services journal, the Ledger image and the feed messages with the provider journal). Each
//! case drives one paid read to a boundary, injects a lost or refused write, drops the whole node and reopens it from the files alone. Recovery then resumes the
//! coordinator's own decisions, and the tests assert that the charge is applied exactly once and only when the read committed, that the retained output is exact, and
//! that no read is ever charged twice or substituted by newer content. A read changes no feed state, so no placement or release credit is involved.
use super::{client::Client, provider::FeedProvider, recovery};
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
        service::{codec, standard::Catalogue},
        signing::tests::VectorPublisher,
        store::{FeedStore, tests::message},
        terms::tests::offering,
    },
    services::{
        self, Error,
        authority::{Action, Authority},
        contract::{Context, OperationKey},
        handler::{Blob, Peer},
        quote::{BoardCurrent, Issue, Quoter},
        runtime::{Config, Coordinator, Decision, Payment, Phase},
        value::{Budget, Value},
    },
};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};
static NEXT: AtomicU64 = AtomicU64::new(0);

// A unique directory removed when the case ends, even after a failed assertion.
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "talksphere-feed-crash-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        )))
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
struct Dirs {
    feed: Dir,
    services: Dir,
    ledger: Dir,
}
impl Dirs {
    fn new() -> Self {
        Self {
            feed: Dir::new(),
            services: Dir::new(),
            ledger: Dir::new(),
        }
    }
}

// The Services record store with an injected fault: 1 refuses the next write, 2 loses the acknowledgement of the next write.
struct ServiceDisk {
    store: services::linux::FileStore,
    fault: Arc<AtomicU8>,
}
impl services::persistence::Persistence for ServiceDisk {
    fn load(&mut self) -> Result<Option<services::persistence::Record>, Error> {
        self.store.load()
    }
    fn commit(&mut self, value: &services::persistence::Record) -> Result<(), Error> {
        let fault = self.fault.swap(0, Ordering::SeqCst);
        if fault == 1 {
            return Err(Error::Storage);
        }
        self.store.commit(value)?;
        if fault == 2 {
            Err(Error::Unknown)
        } else {
            Ok(())
        }
    }
}
// The Ledger image store; fault 2 loses the acknowledgement of the next durable write.
struct LedgerDisk {
    store: ledger::linux::FileStore,
    fault: Arc<AtomicU8>,
}
impl ledger::persistence::Persistence for LedgerDisk {
    fn load(&mut self) -> Result<Option<ledger::persistence::Record>, ledger::Error> {
        self.store.load()
    }
    fn commit(&mut self, value: &ledger::persistence::Record) -> Result<(), ledger::Error> {
        self.store.commit(value)?;
        if self.fault.swap(0, Ordering::SeqCst) == 2 {
            Err(ledger::Error::Unknown)
        } else {
            Ok(())
        }
    }
}

struct Node {
    provider: Arc<FeedProvider>,
    feed: Arc<FeedStore>,
    runtime: Coordinator<ServiceDisk>,
    registry: Arc<services::registry::Registry>,
    account: Arc<ledger::state::Ledger<LedgerDisk>>,
    authority: Arc<Authority>,
    ledger_authority: Arc<ledger::authority::Authority>,
    board: board::state::Provider,
    snapshot: board::contract::Snapshot,
    select: board::authority::Grant,
    quoter: Quoter,
    services_fault: Arc<AtomicU8>,
    ledger_fault: Arc<AtomicU8>,
    local: IdentityId,
    deadline: Instant,
}

fn context(grant: &services::authority::Grant, deadline: Instant) -> Context<'_> {
    Context {
        version: 1,
        grant,
        deadline,
        cancelled: false,
    }
}
fn ledger_context(
    grant: &ledger::authority::Grant,
    deadline: Instant,
) -> ledger::contract::Context<'_> {
    ledger::contract::Context {
        version: 1,
        grant,
        deadline,
        cancelled: false,
    }
}

impl Node {
    // Rebuild every owner from the three directories; `create` initializes them (and seeds the feed) for the first run.
    fn open(dirs: &Dirs, create: bool) -> Self {
        let deadline = Instant::now() + Duration::from_secs(120);
        let local = VectorPublisher::new().identity();
        let reader = TestIdentity::new(3);
        let ledger_authority = Arc::new(ledger::authority::Authority::new());
        let grant = |action| ledger_authority.grant(local, action, 16_777_216).unwrap();
        let admin = grant(ledger::authority::Action::Administer);
        let read = grant(ledger::authority::Action::Read);
        let coordinate = grant(ledger::authority::Action::Coordinate);
        let ledger_fault = Arc::new(AtomicU8::new(0));
        let disk = LedgerDisk {
            store: ledger::linux::FileStore::open(&dirs.ledger.0, Default::default(), create)
                .unwrap(),
            fault: ledger_fault.clone(),
        };
        let account = Arc::new(if create {
            let lc = ledger_context(&admin, deadline);
            let bank = ledger::state::Ledger::initialize(
                local,
                ledger_authority.clone(),
                disk,
                Default::default(),
                &lc,
                10_000,
                100,
            )
            .unwrap();
            bank.grant(&lc, reader.identity(), 1000).unwrap();
            bank.set_trust(
                &lc,
                reader.identity(),
                ledger::accounting::Trust::new(1).unwrap(),
            )
            .unwrap();
            bank
        } else {
            ledger::state::Ledger::open(
                local,
                ledger_authority.clone(),
                disk,
                Default::default(),
                &ledger_context(&read, deadline),
            )
            .unwrap()
        });
        let feed =
            Arc::new(FeedStore::open(&dirs.feed.0.join("messages"), local, wide(), 64).unwrap());
        if create {
            for (id, at) in [(1, 100), (2, 100), (3, 101)] {
                feed.insert(message(id, at, &format!("m{id}"))).unwrap();
            }
        }
        let provider = Arc::new(
            FeedProvider::new(
                local,
                feed.clone(),
                Journal::open(&dirs.feed.0.join("journal"), 64).unwrap(),
                Arc::new(SequenceEntropy::new(if create { 2 } else { 600 })),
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
            services::registry::Registry::new(
                local,
                authority.clone(),
                Default::default(),
                catalogue,
            )
            .unwrap(),
        );
        let register = authority
            .grant(local, Action::Register, 16_777_216)
            .unwrap();
        let recover = authority.grant(local, Action::Recover, 16_777_216).unwrap();
        registry
            .register(
                &context(&register, deadline),
                family,
                Some(provider.clone()),
            )
            .unwrap();
        let accounting = Arc::new(services::accounting::Ledger::new(
            account.clone(),
            coordinate,
            Default::default(),
        ));
        let services_fault = Arc::new(AtomicU8::new(0));
        let disk = ServiceDisk {
            store: services::linux::FileStore::open(&dirs.services.0, Default::default(), create)
                .unwrap(),
            fault: services_fault.clone(),
        };
        let runtime = Coordinator::open(
            Config {
                local,
                authority: authority.clone(),
                limits: Default::default(),
            },
            &context(if create { &register } else { &recover }, deadline),
            disk,
            accounting,
            registry.clone(),
            create,
        )
        .unwrap_or_else(|e| panic!("coordinator open (create={create}): {e:?}"));
        let board_auth = Arc::new(board::authority::Authority::new());
        let board = board::state::Provider::new(
            local,
            board_auth.clone(),
            Default::default(),
            registry.clone(),
        )
        .unwrap();
        let publish = board_auth
            .grant(local, board::authority::Action::Publish, 16_777_216)
            .unwrap();
        let select = board_auth
            .grant(local, board::authority::Action::Select, 16_777_216)
            .unwrap();
        let mut published = offering().source.clone();
        published["creditIssuer"] = crate::modules::identity::text::format(local).into();
        let raw =
            serde_json::json!({"version":1,"providedServices":[published],"wantedServices":[]});
        let definitions = BTreeMap::from([(offering().id, definition.document.bytes().to_vec())]);
        let prepared = board::prepared::Prepared::new(
            local,
            &serde_json::to_vec(&raw).unwrap(),
            &definitions,
            Default::default(),
            registry.as_ref(),
        )
        .unwrap();
        let bp = board::contract::Context {
            grant: &publish,
            deadline,
            cancelled: false,
        };
        let snapshot = board.publish(&bp, prepared).unwrap();
        let quoter = Quoter::new(local, authority.clone(), Default::default()).unwrap();
        Self {
            provider,
            feed,
            runtime,
            registry,
            account,
            authority,
            ledger_authority,
            board,
            snapshot,
            select,
            quoter,
            services_fault,
            ledger_fault,
            local,
            deadline,
        }
    }

    fn cc<'a>(&self, grant: &'a services::authority::Grant) -> Context<'a> {
        context(grant, self.deadline)
    }

    // Admit one operation by `remote` (quote, accept, admit) and return its key.
    fn admit(
        &self,
        remote: IdentityId,
        stream: u32,
        input: &Value,
        maximum: u64,
    ) -> Result<OperationKey, Error> {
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
        let coordinate = self
            .authority
            .grant(self.local, Action::Coordinate, 16_777_216)
            .unwrap();
        let invoke = self
            .authority
            .grant(self.local, Action::Invoke, 16_777_216)
            .unwrap();
        let (cc, ic) = (self.cc(&coordinate), self.cc(&invoke));
        let bs = board::contract::Context {
            grant: &self.select,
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
            input,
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
        self.runtime.admit(&cc, accepted, Payment::default())
    }
}

// Where a case stops, and which write is lost or refused on the way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cut {
    // The reservation write is durable but its acknowledgement is lost.
    AdmitLost,
    // Admitted and nothing else.
    Admitted,
    // Executed: the effect is prepared in the hosted journal.
    Staged,
    // The preparation write is durable but its acknowledgement is lost.
    PrepareLost,
    // Prepared by the coordinator.
    Prepared,
    // The commit decision is recorded.
    Decided,
    // The commit completes durably but its acknowledgement is lost.
    CommitLost,
    // The first Services write of the commit is refused.
    CommitRefused,
    // The Ledger write inside the commit (such as the release issuance) is durable but its acknowledgement is lost.
    LedgerLost,
    // The coordinator decides to abort and delivers it.
    Aborted,
}

impl Node {
    // Drive one operation by `remote` up to `cut`, injecting the cut's fault; returns the operation key.
    fn drive(
        &self,
        remote: IdentityId,
        stream: u32,
        input: &Value,
        maximum: u64,
        cut: Cut,
    ) -> OperationKey {
        let key = OperationKey {
            requester: remote,
            connection: [9; 32],
            stream,
        };
        let coordinate = self
            .authority
            .grant(self.local, Action::Coordinate, 16_777_216)
            .unwrap();
        let cc = self.cc(&coordinate);
        if cut == Cut::AdmitLost {
            self.ledger_fault.store(2, Ordering::SeqCst);
            assert_eq!(
                self.admit(remote, stream, input, maximum),
                Err(Error::Unknown)
            );
            return key;
        }
        assert_eq!(self.admit(remote, stream, input, maximum), Ok(key));
        if cut == Cut::Admitted {
            return key;
        }
        self.runtime.supply_input(&cc, key, input.clone()).unwrap();
        self.runtime.start(&cc, key).unwrap();
        self.runtime.stage(&cc, key).unwrap();
        if cut == Cut::Staged {
            return key;
        }
        if cut == Cut::PrepareLost {
            self.ledger_fault.store(2, Ordering::SeqCst);
            assert_eq!(self.runtime.prepare(&cc, key), Err(Error::Unknown));
            return key;
        }
        self.runtime.prepare(&cc, key).unwrap();
        if cut == Cut::Prepared {
            return key;
        }
        if cut == Cut::Aborted {
            self.runtime.decide(&cc, key, Decision::Abort).unwrap();
            self.runtime.abort(&cc, key).unwrap();
            return key;
        }
        self.runtime.decide(&cc, key, Decision::Commit).unwrap();
        match cut {
            Cut::CommitLost => {
                self.services_fault.store(2, Ordering::SeqCst);
                assert!(self.runtime.commit(&cc, key).is_err());
            }
            Cut::CommitRefused => {
                self.services_fault.store(1, Ordering::SeqCst);
                assert!(self.runtime.commit(&cc, key).is_err());
            }
            Cut::LedgerLost => {
                self.ledger_fault.store(2, Ordering::SeqCst);
                assert!(self.runtime.commit(&cc, key).is_err());
            }
            _ => {}
        }
        key
    }

    // Complete one operation without any fault.
    fn complete(
        &self,
        remote: IdentityId,
        stream: u32,
        input: &Value,
        maximum: u64,
    ) -> OperationKey {
        let key = self.admit(remote, stream, input, maximum).unwrap();
        let coordinate = self
            .authority
            .grant(self.local, Action::Coordinate, 16_777_216)
            .unwrap();
        let cc = self.cc(&coordinate);
        self.runtime.supply_input(&cc, key, input.clone()).unwrap();
        self.runtime.start(&cc, key).unwrap();
        self.runtime.stage(&cc, key).unwrap();
        self.runtime.prepare(&cc, key).unwrap();
        self.runtime.decide(&cc, key, Decision::Commit).unwrap();
        self.runtime.commit(&cc, key).unwrap();
        key
    }

    // The issued balance the provider records for `who`.
    fn balance(&self, who: IdentityId) -> u64 {
        let read = self
            .ledger_authority
            .grant(self.local, ledger::authority::Action::Read, 16_777_216)
            .unwrap();
        self.account
            .view(&ledger_context(&read, self.deadline), who)
            .unwrap()
            .issued
    }

    // Resume every unfinished operation through Services, twice, as a restarting node would (the second pass must change nothing).
    fn recover(&self) {
        let coordinate = self
            .authority
            .grant(self.local, Action::Coordinate, 16_777_216)
            .unwrap();
        for _ in 0..2 {
            recovery::resume(&self.runtime, &self.cc(&coordinate), self.provider.as_ref()).unwrap();
        }
    }

    // The coordinator's phase and its retained output for an operation.
    fn outcome(&self, key: OperationKey) -> (Option<Phase>, Option<Value>) {
        let observe = self
            .authority
            .grant(self.local, Action::Observe, 16_777_216)
            .unwrap();
        let cc = self.cc(&observe);
        (
            self.runtime.status(&cc, key).unwrap(),
            self.runtime.result(&cc, key).ok().map(|r| r.output),
        )
    }
}

fn read_input() -> Value {
    codec::request_value(&ReadRequest::latest(2))
}

const ALL: [Cut; 10] = [
    Cut::AdmitLost,
    Cut::Admitted,
    Cut::Staged,
    Cut::PrepareLost,
    Cut::Prepared,
    Cut::Decided,
    Cut::CommitLost,
    Cut::CommitRefused,
    Cut::LedgerLost,
    Cut::Aborted,
];

// Before execution a read is aborted with nothing charged; from execution on it commits exactly once with a single charge of 3 and returns exactly the original
// page, whichever write was lost or refused, after every owner is reopened from its files alone.
#[test]
fn a_read_reopens_every_coordination_boundary() {
    for cut in ALL {
        let dirs = Dirs::new();
        let reader = TestIdentity::new(3).identity();
        let node = Node::open(&dirs, true);
        let key = node.drive(reader, 1, &read_input(), 3, cut);
        drop(node);
        let node = Node::open(&dirs, false);
        node.recover();
        let (phase, output) = node.outcome(key);
        match cut {
            Cut::AdmitLost | Cut::Admitted | Cut::Aborted => {
                assert_eq!(phase, Some(Phase::Aborted), "{cut:?}");
                assert_eq!(node.balance(reader), 1000, "{cut:?}");
            }
            _ => {
                assert_eq!(phase, Some(Phase::Committed), "{cut:?}");
                assert_eq!(node.balance(reader), 997, "{cut:?}: one charge");
                let page = codec::parse_output(&output.unwrap()).unwrap();
                let ids: Vec<u8> = page
                    .messages
                    .iter()
                    .map(|m| m.content.message_id[0])
                    .collect();
                assert_eq!(
                    (ids, page.more, page.price),
                    (vec![3, 2], true, 3),
                    "{cut:?}"
                );
                assert_eq!(
                    page.messages[0],
                    *node.feed.get(&[3; 32]).unwrap(),
                    "{cut:?}"
                );
            }
        }
    }
}

// Several reads in a row, with a restart between them, are charged once each and recover idempotently; recovery run twice changes nothing.
#[test]
fn consecutive_reads_are_charged_once_each_across_restarts() {
    let dirs = Dirs::new();
    let reader = TestIdentity::new(3).identity();
    let node = Node::open(&dirs, true);
    let first = node.complete(reader, 1, &read_input(), 3);
    drop(node);
    let node = Node::open(&dirs, false);
    node.recover();
    assert_eq!(node.balance(reader), 997);
    let second = node.complete(reader, 2, &codec::request_value(&ReadRequest::latest(1)), 3);
    node.recover();
    assert_eq!(node.balance(reader), 994);
    assert_eq!(node.outcome(first).0, Some(Phase::Committed));
    assert_eq!(node.outcome(second).0, Some(Phase::Committed));
    let page = codec::parse_output(&node.outcome(first).1.unwrap()).unwrap();
    assert_eq!(page.messages.len(), 2);
}

// A feed that changes while a read is unfinished never leaks the newer content into it: after the restart the coordinator completes the read with the page it
// retained when the read was staged, charged once, and a later read sees the newer message at its own charge.
#[test]
fn a_changed_feed_never_substitutes_content_for_an_unfinished_read() {
    for cut in [Cut::Staged, Cut::Prepared, Cut::Decided] {
        let dirs = Dirs::new();
        let reader = TestIdentity::new(3).identity();
        let node = Node::open(&dirs, true);
        let key = node.drive(reader, 1, &read_input(), 3, cut);
        drop(node);
        let node = Node::open(&dirs, false);
        node.feed.insert(message(9, 900, "newer")).unwrap();
        node.recover();
        let (phase, output) = node.outcome(key);
        assert_eq!(phase, Some(Phase::Committed), "{cut:?}");
        let page = codec::parse_output(&output.unwrap()).unwrap();
        let ids: Vec<u8> = page
            .messages
            .iter()
            .map(|m| m.content.message_id[0])
            .collect();
        assert_eq!(
            ids,
            vec![3, 2],
            "{cut:?}: the original page, not the newer feed"
        );
        assert_eq!(node.balance(reader), 997, "{cut:?}");
        let fresh = node.complete(reader, 2, &read_input(), 3);
        let page = codec::parse_output(&node.outcome(fresh).1.unwrap()).unwrap();
        assert_eq!(page.messages[0].content.message_id[0], 9, "{cut:?}");
        assert_eq!(node.balance(reader), 994, "{cut:?}");
    }
}
