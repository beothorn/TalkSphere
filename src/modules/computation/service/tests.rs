//! Computation through the real Services coordinator, Board and Ledger over native files that are reopened: metered
//! charges for each outcome, uncharged refusals, trust and capacity admission, SV-09 recovery at every coordination
//! boundary, and no re-execution after a crash (CO-03, CO-05, CO-06, CO-07A, CO-08, CO-09, CO-11).
use super::{
    client::Client,
    journal::Journal,
    provider::{Admission, ComputationProvider},
    recovery,
};
use crate::modules::{
    board,
    computation::{
        completion::TOO_LARGE,
        input::Input,
        runtime::{
            self,
            engine::Evaluation,
            launcher::{Event, Executor, Observation},
            pair::RuntimePair,
            worker::Request,
        },
        standard::Catalogue,
        terms,
    },
    identity::api::IdentityId,
    ledger,
    messaging::{
        ports::Signer,
        test_support::{SequenceEntropy, TestIdentity},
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
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};
static NEXT: AtomicU64 = AtomicU64::new(0);

// The provider's offering: the pinned example terms with 16-byte results, issued by the provider identity of seed 2.
fn offering() -> board::offering::Offering {
    let mut source = terms::tests::source();
    source["creditIssuer"] =
        crate::modules::identity::text::format(TestIdentity::new(2).identity()).into();
    source["info"]["maximumResultBytes"] = 16.into();
    terms::tests::try_offering(source).unwrap()
}

// A unique directory removed when the case ends, even after a failed assertion.
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        use std::os::unix::fs::DirBuilderExt;
        let path = std::env::temp_dir().join(format!(
            "talksphere-compute-service-{}-{}",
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

// One provider node rebuilt from its three directories.
struct Node {
    service: Arc<ComputationProvider>,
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
    // Rebuild every owner from the directories; `create` initializes them. The executor and the trust switch outlive a restart.
    fn open(dir: &Dir, create: bool, executor: Arc<Scripted>, trusted: Arc<AtomicBool>) -> Self {
        let deadline = Instant::now() + Duration::from_secs(120);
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
        let catalogue = Arc::new(Catalogue::new(Default::default()).unwrap());
        let definition = catalogue.definition(&offering()).unwrap();
        let family = Arc::new(Client::new(definition.clone(), &catalogue, BUDGET).unwrap());
        let admission = Admission {
            trusted: Arc::new(move |_| trusted.load(Ordering::SeqCst)),
            per_identity: 1,
            node_wide: 2,
            source_bytes: 64,
            memory_bytes: 1 << 30,
        };
        let service = Arc::new(
            ComputationProvider::new(
                local,
                executor,
                Journal::open(&dir.0.join("journal"), 64).unwrap(),
                Arc::new(SequenceEntropy::new(if create { 2 } else { 600 })),
                admission,
                BUDGET,
                65536,
            )
            .unwrap(),
        );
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
            service,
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
                    service: "cr2se.computation",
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

// A scripted runtime: each source names what the attempt observes, and every run is counted, as an external counter
// would be (CO-09). `hold` blocks until released, so a test can act while a computation runs; `crash` dies mid-run.
struct Scripted {
    runs: AtomicUsize,
    entered: Mutex<Option<mpsc::Sender<()>>>,
    release: Mutex<Option<mpsc::Receiver<()>>>,
}

impl Scripted {
    // A runtime with no computation held.
    fn new() -> Arc<Self> {
        Arc::new(Self {
            runs: AtomicUsize::new(0),
            entered: Mutex::new(None),
            release: Mutex::new(None),
        })
    }
}

impl Executor for Scripted {
    // Observe the scripted event of the source, 1200.1 ms after the clock starts.
    fn run(&self, request: &Request, _limit_ms: u64) -> Observation {
        self.runs.fetch_add(1, Ordering::SeqCst);
        let event = match request.source.as_str() {
            "6*7" => Event::Evaluated(Evaluation::Result("42".into())),
            "throw 1" => Event::Evaluated(Evaluation::Error(Some("Uncaught 1".into()))),
            "for(;;){}" => Event::LimitReached,
            "'x'.repeat(17)" => Event::Evaluated(Evaluation::Result("x".repeat(17))),
            "hold" => {
                if let Some(entered) = self.entered.lock().unwrap().take() {
                    entered.send(()).unwrap();
                }
                let release = self.release.lock().unwrap().take();
                let _ = release.map(|r| r.recv());
                Event::Evaluated(Evaluation::Result("held".into()))
            }
            "crash" => panic!("the provider crashed during a computation"),
            _ => Event::Failed,
        };
        Observation {
            event,
            elapsed: Duration::from_micros(1_200_100),
        }
    }
}

// A JavaScript input of `source` with the 60 s limit.
fn input(source: &str) -> Value {
    Input {
        pair: runtime::installed().remove(0),
        source: source.into(),
        limit_ms: 60_000,
    }
    .value()
}

// The outcome name and billed time of a record.
fn summary(output: &Value) -> (String, u64) {
    let fields = services::fields::Fields::new(output).unwrap();
    (
        fields.text("outcome").unwrap().to_string(),
        fields.u64("billedMilliseconds").unwrap(),
    )
}

// CO-03, CO-05, CO-06 and CO-07A: a result at 1200.1 ms costs 2 of the reserved 60, a language error and an oversized
// result also cost 2, and a reached limit costs the full 60; unused reservations are released.
#[test]
fn every_outcome_settles_its_metered_price() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, Scripted::new(), Arc::new(AtomicBool::new(true)));
    let (output, price) = node.run(1, &input("6*7"), 60).unwrap();
    assert_eq!((summary(&output), price), (("result".into(), 1201), 2));
    let (output, price) = node.run(2, &input("throw 1"), 60).unwrap();
    assert_eq!(
        (summary(&output), price),
        (("executionError".into(), 1201), 2)
    );
    let (output, price) = node.run(3, &input("for(;;){}"), 60).unwrap();
    assert_eq!(
        (summary(&output), price),
        (("timeLimitReached".into(), 60_000), 60)
    );
    let (output, price) = node.run(4, &input("'x'.repeat(17)"), 60).unwrap();
    assert_eq!(
        (summary(&output), price),
        (("executionError".into(), 1201), 2)
    );
    let fields = services::fields::Fields::new(&output).unwrap();
    assert_eq!(fields.text("diagnostic"), Ok(TOO_LARGE));
    assert_eq!(node.balance(), 1000 - 2 - 2 - 60 - 2);
}

// CO-01 and CO-08: an unadvertised pair, a source above the local bound, a limit outside the range, an untrusted
// requester and a spending bound below the maximum are refused before acceptance; a worker that fails is an uncharged
// failure. None of them costs anything.
#[test]
fn refusals_and_failures_are_uncharged() {
    let dir = Dir::new();
    let trusted = Arc::new(AtomicBool::new(true));
    let executor = Scripted::new();
    let node = Node::open(&dir, true, executor.clone(), trusted.clone());
    let mut other = Input::parse(&input("6*7")).unwrap();
    other.pair = RuntimePair::new("javascript", "ECMAScript 2023").unwrap();
    assert_eq!(
        node.admit(1, &other.value(), 60).err(),
        Some(Error::Unsupported)
    );
    assert_eq!(
        node.admit(2, &input(&"1".repeat(65)), 60).err(),
        Some(Error::Limit)
    );
    let mut long = Input::parse(&input("6*7")).unwrap();
    long.limit_ms = 60_001;
    assert_eq!(node.admit(3, &long.value(), 61).err(), Some(Error::Invalid));
    assert!(node.admit(4, &input("6*7"), 59).is_err());
    trusted.store(false, Ordering::SeqCst);
    assert_eq!(node.admit(5, &input("6*7"), 60).err(), Some(Error::Limit));
    trusted.store(true, Ordering::SeqCst);
    assert_eq!(
        node.run(6, &input("unknown"), 60).err(),
        Some(Error::Unavailable)
    );
    assert_eq!(
        node.outcome(OperationKey {
            stream: 6,
            ..key(1)
        })
        .0,
        Some(Phase::Executing)
    );
    node.recover();
    assert_eq!(
        node.outcome(OperationKey {
            stream: 6,
            ..key(1)
        })
        .0,
        Some(Phase::Aborted)
    );
    assert_eq!(executor.runs.load(Ordering::SeqCst), 1);
    assert_eq!(node.balance(), 1000);
}

// The key of the test requester on `stream`.
fn key(stream: u32) -> OperationKey {
    OperationKey {
        requester: TestIdentity::new(REQUESTER).identity(),
        connection: [9; 32],
        stream,
    }
}

// A requester whose trust falls between acceptance and execution is refused before the worker starts, uncharged.
#[test]
fn trust_is_checked_again_before_running() {
    let dir = Dir::new();
    let trusted = Arc::new(AtomicBool::new(true));
    let executor = Scripted::new();
    let node = Node::open(&dir, true, executor.clone(), trusted.clone());
    let key = node.drive(1, &input("6*7"), 60, Cut::Admitted);
    trusted.store(false, Ordering::SeqCst);
    let coordinate = node.grant(Action::Coordinate);
    let cc = context(&coordinate, node.deadline);
    node.runtime.supply_input(&cc, key, input("6*7")).unwrap();
    assert_eq!(node.runtime.start(&cc, key), Err(Error::Limit));
    assert_eq!(executor.runs.load(Ordering::SeqCst), 0);
    node.recover();
    assert_eq!(node.outcome(key).0, Some(Phase::Aborted));
    assert_eq!(node.balance(), 1000);
}

// CO-11: while one computation of the requester runs, a second is refused before acceptance (one per identity); once it
// finishes, the next is admitted. Both charges stay correlated with their own records.
#[test]
fn running_computations_are_bounded() {
    let dir = Dir::new();
    let executor = Scripted::new();
    let (entered, running) = mpsc::channel();
    let (release, released) = mpsc::channel();
    *executor.entered.lock().unwrap() = Some(entered);
    *executor.release.lock().unwrap() = Some(released);
    let node = Node::open(
        &dir,
        true,
        executor.clone(),
        Arc::new(AtomicBool::new(true)),
    );
    std::thread::scope(|scope| {
        let held = scope.spawn(|| node.run(1, &input("hold"), 60));
        running.recv().unwrap();
        assert_eq!(node.admit(2, &input("6*7"), 60).err(), Some(Error::Limit));
        release.send(()).unwrap();
        let (output, price) = held.join().unwrap().unwrap();
        assert_eq!((summary(&output).0, price), ("result".into(), 2));
    });
    assert_eq!(node.run(3, &input("6*7"), 60).unwrap().1, 2);
    assert_eq!(node.balance(), 996);
}

// SV-09: reopening at every coordination boundary aborts with no charge before execution, and otherwise commits exactly
// once with one charge and exactly the staged record; the source runs at most once in every case.
#[test]
fn a_computation_reopens_at_every_boundary() {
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
        let executor = Scripted::new();
        let trusted = Arc::new(AtomicBool::new(true));
        let node = Node::open(&dir, true, executor.clone(), trusted.clone());
        let key = node.drive(1, &input("6*7"), 60, cut);
        drop(node);
        let node = Node::open(&dir, false, executor.clone(), trusted);
        node.service.recover().unwrap();
        node.recover();
        let (phase, output) = node.outcome(key);
        match cut {
            Cut::AdmitLost | Cut::Admitted | Cut::Aborted => {
                assert_eq!(phase, Some(Phase::Aborted), "{cut:?}");
                assert_eq!(node.balance(), 1000, "{cut:?}");
            }
            _ => {
                assert_eq!(phase, Some(Phase::Committed), "{cut:?}");
                assert_eq!(node.balance(), 998, "{cut:?}");
                assert_eq!(
                    summary(&output.unwrap()),
                    ("result".into(), 1201),
                    "{cut:?}"
                );
            }
        }
        assert!(executor.runs.load(Ordering::SeqCst) <= 1, "{cut:?}");
    }
}

// CO-09: a provider that crashes while the source runs never runs it again. After the restart the interrupted attempt is
// failed without a charge, and a new, separately priced invocation is a distinct attempt.
#[test]
fn a_crash_during_a_computation_never_runs_it_twice() {
    let dir = Dir::new();
    let executor = Scripted::new();
    let trusted = Arc::new(AtomicBool::new(true));
    let node = Node::open(&dir, true, executor.clone(), trusted.clone());
    let key = node.drive(1, &input("crash"), 60, Cut::Admitted);
    let coordinate = node.grant(Action::Coordinate);
    let cc = context(&coordinate, node.deadline);
    node.runtime.supply_input(&cc, key, input("crash")).unwrap();
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        node.runtime.start(&cc, key)
    }));
    assert!(crashed.is_err());
    drop(node);
    let node = Node::open(&dir, false, executor.clone(), trusted);
    assert_eq!(node.service.recover(), Ok(1));
    node.recover();
    assert_eq!(node.outcome(key).0, Some(Phase::Aborted));
    let coordinate = node.grant(Action::Coordinate);
    assert_eq!(
        node.runtime
            .start(&context(&coordinate, node.deadline), key),
        Err(Error::Conflict)
    );
    assert_eq!(executor.runs.load(Ordering::SeqCst), 1);
    assert_eq!(node.balance(), 1000);
    assert_eq!(node.run(2, &input("6*7"), 60).unwrap().1, 2);
    assert_eq!(executor.runs.load(Ordering::SeqCst), 2);
}
