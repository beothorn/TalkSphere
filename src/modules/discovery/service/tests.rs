//! Discovery through the real Services coordinator, Board and Ledger, over native files that are reopened: quotes, exact
//! charges, pre-acceptance refusals, and SV-09 recovery at every coordination boundary (DI-16).
use super::{
    client::{Client, Placements},
    journal::Journal,
    participant::Participant,
    provider::ServiceProvider,
    recovery,
};
use crate::modules::{
    board,
    discovery::{
        check,
        codec::{
            Claim, Record, RecordId,
            record::tests::{address, signer},
        },
        currency::Window,
        index::{
            Indexer,
            cache::{self, Cache},
            store::{self, IndexId, Store},
        },
        request::{Lookup, Request},
        response::Response,
        standard::Catalogue,
        terms::tests::{fixture_source, offering_from, terms},
    },
    identity::api::IdentityId,
    ledger,
    messaging::{
        ports::Signer,
        test_support::{FixedClock, SequenceEntropy, TestIdentity},
    },
    services::{
        self, Error,
        authority::{Action, Authority},
        contract::{Context, OperationKey},
        handler::{Blob, Check, Peer},
        quote::{BoardCurrent, Issue, Quoter},
        runtime::{Config, Coordinator, Decision, Payment, Phase},
        value::{Budget, Value},
    },
};
use std::{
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

// The provider's offering: the DI fixture terms issued by the provider identity of seed 2.
fn offering() -> board::offering::Offering {
    let mut source = fixture_source();
    source["creditIssuer"] =
        crate::modules::identity::text::format(TestIdentity::new(2).identity()).into();
    offering_from(source)
}

// A unique directory removed when the case ends, even after a failed assertion.
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        use std::os::unix::fs::DirBuilderExt;
        let path = std::env::temp_dir().join(format!(
            "talksphere-discovery-service-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .unwrap();
        Self(path)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// The Services record store with an injected fault: 1 refuses the next write, 2 loses its acknowledgement.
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

// The Ledger image store; fault 2 loses the acknowledgement of the next write.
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

// The provider's own store answers whether a requester holds a placement, as composition wires it.
struct Held(Arc<Indexer>);
impl Placements for Held {
    fn held(
        &self,
        key: OperationKey,
        _: IdentityId,
        index: IndexId,
        record: RecordId,
    ) -> Result<(), Error> {
        let now = self.0.now().map_err(Error::from)?;
        self.0
            .entitlement(key.requester, index, record, now)
            .map_err(|_| Error::Denied)
    }
}

// One provider node rebuilt from its three directories.
struct Node {
    indexer: Arc<Indexer>,
    participant: Arc<Participant>,
    service: Arc<ServiceProvider>,
    runtime: Coordinator<ServiceDisk>,
    registry: Arc<services::registry::Registry>,
    clock: Arc<FixedClock>,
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

// A Services context.
fn context(grant: &services::authority::Grant, deadline: Instant) -> Context<'_> {
    Context {
        version: 1,
        grant,
        deadline,
        cancelled: false,
    }
}
// A Ledger context.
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

/// The requester of the tests, funded with 1000 credits.
const REQUESTER: u8 = 3;

impl Node {
    // Rebuild every owner from the directories; `create` initializes them, `now` sets the clock.
    fn open(dir: &Dir, create: bool, now: u64) -> Self {
        let deadline = Instant::now() + Duration::from_secs(120);
        let clock = Arc::new(FixedClock::at(now));
        let local = TestIdentity::new(2).identity();
        let requester = TestIdentity::new(REQUESTER).identity();
        let ledger_authority = Arc::new(ledger::authority::Authority::new());
        let grant = |action| ledger_authority.grant(local, action, 16_777_216).unwrap();
        let (admin, read, coordinate) = (
            grant(ledger::authority::Action::Administer),
            grant(ledger::authority::Action::Read),
            grant(ledger::authority::Action::Coordinate),
        );
        let ledger_fault = Arc::new(AtomicU8::new(0));
        let disk = LedgerDisk {
            store: ledger::linux::FileStore::open(
                &dir.0.join("ledger"),
                Default::default(),
                create,
            )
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
            bank.grant(&lc, requester, 1000).unwrap();
            bank.set_trust(&lc, requester, ledger::accounting::Trust::new(1).unwrap())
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
        let indexer = Arc::new(Indexer::new(
            local,
            offering().id,
            terms(),
            Store::open(&dir.0.join("placements"), store::Limits::default()).unwrap(),
            Cache::new(cache::Limits::default()),
            clock.clone(),
            Arc::new(SequenceEntropy::new(if create { 1 } else { 500 })),
        ));
        let participant = Arc::new(Participant::new(
            indexer.clone(),
            Journal::open(&dir.0.join("journal"), 64).unwrap(),
            Arc::new(SequenceEntropy::new(if create { 2 } else { 600 })),
            BUDGET,
        ));
        participant.recover();
        let catalogue = Arc::new(Catalogue::new(Default::default()).unwrap());
        let definition = catalogue.definition(&offering()).unwrap();
        let family = Arc::new(
            Client::new(
                definition.clone(),
                &catalogue,
                Arc::new(Held(indexer.clone())),
                clock.clone(),
                BUDGET,
            )
            .unwrap(),
        );
        let service = Arc::new(ServiceProvider::new(participant.clone(), BUDGET, 65536).unwrap());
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
            .register(&context(&register, deadline), family, Some(service.clone()))
            .unwrap();
        let accounting = Arc::new(services::accounting::Ledger::new(
            account.clone(),
            coordinate,
            Default::default(),
        ));
        let services_fault = Arc::new(AtomicU8::new(0));
        let disk = ServiceDisk {
            store: services::linux::FileStore::open(
                &dir.0.join("services"),
                Default::default(),
                create,
            )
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
            .grant(local, board::authority::Action::Publish, 16_777_216)
            .unwrap();
        let select = board_auth
            .grant(local, board::authority::Action::Select, 16_777_216)
            .unwrap();
        let raw = serde_json::json!({"version":1,"providedServices":[offering().source],"wantedServices":[]});
        let definitions = std::collections::BTreeMap::from([(
            offering().id,
            definition.document.bytes().to_vec(),
        )]);
        let prepared = board::prepared::Prepared::new(
            local,
            &serde_json::to_vec(&raw).unwrap(),
            &definitions,
            Default::default(),
            registry.as_ref(),
        )
        .unwrap();
        let snapshot = board
            .publish(
                &board::contract::Context {
                    grant: &publish,
                    deadline,
                    cancelled: false,
                },
                prepared,
            )
            .unwrap();
        let quoter = Quoter::new(local, authority.clone(), Default::default()).unwrap();
        Self {
            indexer,
            participant,
            service,
            runtime,
            registry,
            clock,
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

    // A coordinator grant.
    fn grant(&self, action: Action) -> services::authority::Grant {
        self.authority
            .grant(self.local, action, 16_777_216)
            .unwrap()
    }

    // Quote, accept and admit one operation of the requester on `stream`.
    fn admit(&self, stream: u32, input: &Value, maximum: u64) -> Result<OperationKey, Error> {
        let remote = TestIdentity::new(REQUESTER).identity();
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
        let (coordinate, invoke) = (self.grant(Action::Coordinate), self.grant(Action::Invoke));
        let (cc, ic) = (
            context(&coordinate, self.deadline),
            context(&invoke, self.deadline),
        );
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
                    service: "cr2se.discovery",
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

    // Drive one operation up to `cut`, injecting its fault.
    fn drive(&self, stream: u32, input: &Value, maximum: u64, cut: Cut) -> OperationKey {
        let key = OperationKey {
            requester: TestIdentity::new(REQUESTER).identity(),
            connection: [9; 32],
            stream,
        };
        let coordinate = self.grant(Action::Coordinate);
        let cc = context(&coordinate, self.deadline);
        if cut == Cut::AdmitLost {
            self.ledger_fault.store(2, Ordering::SeqCst);
            assert_eq!(self.admit(stream, input, maximum), Err(Error::Unknown));
            return key;
        }
        assert_eq!(self.admit(stream, input, maximum), Ok(key));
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
            Cut::Decided => {}
            Cut::Done => self.runtime.commit(&cc, key).unwrap(),
            _ => unreachable!(),
        }
        key
    }

    // Run one operation to completion and return its output and price.
    fn run(&self, stream: u32, input: &Value, maximum: u64) -> Result<(Value, u64), Error> {
        let key = self.admit(stream, input, maximum)?;
        let (coordinate, observe) = (self.grant(Action::Coordinate), self.grant(Action::Observe));
        let cc = context(&coordinate, self.deadline);
        self.runtime.supply_input(&cc, key, input.clone())?;
        self.runtime.start(&cc, key)?;
        self.runtime.stage(&cc, key)?;
        self.runtime.prepare(&cc, key)?;
        self.runtime.decide(&cc, key, Decision::Commit)?;
        self.runtime.commit(&cc, key)?;
        let result = self
            .runtime
            .result(&context(&observe, self.deadline), key)?;
        Ok((result.output, result.price))
    }

    // Credits the provider has recognized as issued to the requester.
    fn balance(&self) -> u64 {
        let read = self
            .ledger_authority
            .grant(self.local, ledger::authority::Action::Read, 16_777_216)
            .unwrap();
        self.account
            .view(
                &ledger_context(&read, self.deadline),
                TestIdentity::new(REQUESTER).identity(),
            )
            .unwrap()
            .issued
    }

    // Resume unfinished operations twice, as a restarting node would; the second pass changes nothing.
    fn recover(&self) {
        let coordinate = self.grant(Action::Coordinate);
        for _ in 0..2 {
            recovery::resume(
                &self.runtime,
                &context(&coordinate, self.deadline),
                self.service.as_ref(),
            )
            .unwrap();
        }
    }

    // The coordinator's phase and retained output of an operation.
    fn outcome(&self, key: OperationKey) -> (Option<Phase>, Option<Value>) {
        let observe = self.grant(Action::Observe);
        let cc = context(&observe, self.deadline);
        (
            self.runtime.status(&cc, key).unwrap(),
            self.runtime.result(&cc, key).ok().map(|r| r.output),
        )
    }
}

// Where a case stops, and which write is lost or refused on the way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cut {
    AdmitLost,
    Admitted,
    Staged,
    PrepareLost,
    Prepared,
    Decided,
    CommitLost,
    CommitRefused,
    Aborted,
    Done,
}

// The index input of two records signed by other identities.
fn index_input() -> (Value, Vec<Record>) {
    let records = vec![
        address(&signer(1), 1, 990, 1100),
        address(&signer(4), 1, 990, 1100),
    ];
    (
        Request::Index(records.iter().map(|r| r.bytes().to_vec()).collect()).value(),
        records,
    )
}

// DI-05 through Services: a batch is quoted at 8, charged once, accepted at the coordinator's decision time with storage ends
// from that time, retained durably, and its result passes the requester's own index check.
#[test]
fn an_index_batch_runs_through_services_with_its_exact_charge() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, 1000);
    let (input, records) = index_input();
    node.clock.set(1010);
    let (output, price) = node.run(1, &input, 8).unwrap();
    assert_eq!((price, node.balance()), (8, 992));
    let response = Response::parse(&output).unwrap();
    let Response::Index {
        accepted_at,
        placements,
        ..
    } = &response
    else {
        panic!("index result")
    };
    assert_eq!(*accepted_at, 1010);
    assert!(placements.iter().all(|p| p.stored_until == 1050));
    let bytes: Vec<Vec<u8>> = records.iter().map(|r| r.bytes().to_vec()).collect();
    assert_eq!(
        check::verify_index(&bytes, &response, &terms()),
        Check::Pass
    );
    drop(node);
    let node = Node::open(&dir, false, 1011);
    assert_eq!(node.indexer.store().active(1011).len(), 2);
}

// Lookups through Services are charged their fixed price even when empty, and the result passes the local check.
#[test]
fn lookups_run_through_services_and_pass_the_local_check() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, 1000);
    let (input, records) = index_input();
    node.run(1, &input, 8).unwrap();
    let request = Request::ResolveIdentity(Lookup {
        target: records[0].signer(),
        record_limit: 2,
        indexer_limit: 2,
    });
    let (output, price) = node.run(2, &request.value(), 1).unwrap();
    let response = Response::parse(&output).unwrap();
    assert_eq!(price, 1);
    assert_eq!(
        check::verify(&request, &response, &terms(), Window::from(&terms()), 1000),
        Check::Pass
    );
    let empty = Request::FindTrust(Lookup {
        target: IdentityId([5; 32]),
        record_limit: 1,
        indexer_limit: 1,
    });
    assert_eq!(node.run(3, &empty.value(), 1).unwrap().1, 1);
    assert_eq!(node.balance(), 1000 - 8 - 1 - 1);
}

// Invalid input, an oversized price bound refusal and a result-limit rejection fail before acceptance and charge nothing.
#[test]
fn refusals_before_acceptance_are_uncharged() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, 1000);
    let (_, records) = index_input();
    let mut damaged = records[0].bytes().to_vec();
    *damaged.last_mut().unwrap() ^= 1;
    let bad = Request::Index(vec![damaged]).value();
    assert!(node.run(1, &bad, 5).is_err());
    let (input, _) = index_input();
    assert!(
        node.admit(2, &input, 7).is_err(),
        "a maximum below the exact price is refused"
    );
    let a = signer(1);
    let top = address(&a, 2, 995, 1100);
    let twin = Record::sign(
        &a,
        Claim {
            expires_at: 1099,
            ..top.claim().clone()
        },
    )
    .unwrap();
    let tied = Request::Index(vec![top.bytes().to_vec(), twin.bytes().to_vec()]).value();
    node.run(3, &tied, 8).unwrap();
    let narrow = Request::ResolveIdentity(Lookup {
        target: a.identity(),
        record_limit: 1,
        indexer_limit: 1,
    });
    assert_eq!(node.admit(4, &narrow.value(), 1).err(), Some(Error::Limit));
    assert_eq!(node.balance(), 1000 - 8);
}

// SV-09 for index batches: reopening at every coordination boundary aborts with nothing charged or placed before execution,
// and otherwise commits exactly once with one charge of 8 and both placements, at the retained decision time once recorded.
#[test]
fn an_index_batch_reopens_at_every_boundary() {
    for cut in [
        Cut::AdmitLost,
        Cut::Admitted,
        Cut::Staged,
        Cut::PrepareLost,
        Cut::Prepared,
        Cut::Decided,
        Cut::CommitLost,
        Cut::CommitRefused,
        Cut::Aborted,
        Cut::Done,
    ] {
        let dir = Dir::new();
        let node = Node::open(&dir, true, 1000);
        let (input, _) = index_input();
        let key = node.drive(1, &input, 8, cut);
        drop(node);
        let node = Node::open(&dir, false, 1002);
        node.recover();
        let (phase, output) = node.outcome(key);
        let placements = node.indexer.store().active(1002);
        match cut {
            Cut::AdmitLost | Cut::Admitted | Cut::Aborted => {
                assert_eq!(phase, Some(Phase::Aborted), "{cut:?}");
                assert_eq!((node.balance(), placements.len()), (1000, 0), "{cut:?}");
            }
            _ => {
                assert_eq!(phase, Some(Phase::Committed), "{cut:?}");
                assert_eq!((node.balance(), placements.len()), (992, 2), "{cut:?}");
                let at = if matches!(
                    cut,
                    Cut::Decided | Cut::CommitLost | Cut::CommitRefused | Cut::Done
                ) {
                    1000
                } else {
                    1002
                };
                let Response::Index { accepted_at, .. } =
                    Response::parse(&output.unwrap()).unwrap()
                else {
                    panic!("index")
                };
                assert_eq!(accepted_at, at, "{cut:?}");
                assert!(placements.iter().all(|p| p.accepted_at == at), "{cut:?}");
            }
        }
        assert_eq!(
            node.participant.recover(),
            0,
            "{cut:?}: nothing stays prepared"
        );
    }
}

// A lookup staged before a crash is committed once on recovery with exactly the staged result and one charge.
#[test]
fn a_staged_lookup_keeps_its_result_across_a_restart() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, 1000);
    let (input, records) = index_input();
    node.run(1, &input, 8).unwrap();
    let request = Request::ResolveIdentity(Lookup {
        target: records[1].signer(),
        record_limit: 1,
        indexer_limit: 1,
    });
    let key = node.drive(2, &request.value(), 1, Cut::Prepared);
    drop(node);
    let node = Node::open(&dir, false, 1001);
    node.recover();
    let (phase, output) = node.outcome(key);
    assert_eq!(phase, Some(Phase::Committed));
    let Response::ResolveIdentity(found, 1) = Response::parse(&output.unwrap()).unwrap() else {
        panic!("resolve")
    };
    assert_eq!(found.records, vec![records[1].bytes().to_vec()]);
    assert_eq!(node.balance(), 1000 - 8 - 1);
}
