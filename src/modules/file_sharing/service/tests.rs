//! File Sharing through the real Services coordinator, Board and Ledger over native files that are reopened: quotes, exact
//! charges, uncharged refusals, and SV-09 recovery at every coordination boundary (FS-14).
use super::{
    client::{Client, Manifests},
    journal::Journal,
    participant::Participant,
    provider::ServiceProvider,
    recovery,
};
use crate::modules::{
    board,
    discovery::codec::ShareId,
    file_sharing::{
        host::{Catalog, Engine, Store, store},
        manifest::{
            Limits, Manifest, PieceSize,
            build::{self, tests::Scratch},
        },
        request::{Range, Request},
        response::Response,
        standard::Catalogue,
        terms::{Terms, tests::fixture_source},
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
        handler::{Blob, Peer},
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

// The provider's offering: the FS fixture terms issued by the provider identity of seed 2.
fn offering() -> board::offering::Offering {
    let mut source = fixture_source();
    source["creditIssuer"] =
        crate::modules::identity::text::format(TestIdentity::new(2).identity()).into();
    crate::modules::file_sharing::terms::tests::try_offering(source).unwrap()
}

// A unique directory removed when the case ends, even after a failed assertion.
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        use std::os::unix::fs::DirBuilderExt;
        let path = std::env::temp_dir().join(format!(
            "talksphere-files-service-{}-{}",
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

// The provider's own store holds the manifests.
struct Held(Arc<Engine>);
impl Manifests for Held {
    fn manifest(&self, share: ShareId) -> Option<Arc<Manifest>> {
        self.0.store().manifest(share)
    }
}

// One provider node rebuilt from its three directories.
struct Node {
    engine: Arc<Engine>,
    participant: Arc<Participant>,
    service: Arc<ServiceProvider>,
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
        let terms = Terms::parse(&offering(), local).unwrap();
        let shares = Store::open(&dir.0.join("shares"), store::tests::limits()).unwrap();
        if create {
            seed_share(&shares);
        }
        let engine = Arc::new(Engine::new(
            terms,
            shares,
            Catalog::open(&dir.0.join("records"), 100, &terms).unwrap(),
            Arc::new(TestIdentity::new(2)),
            clock.clone(),
        ));
        let participant = Arc::new(Participant::new(
            Journal::open(&dir.0.join("journal"), 64).unwrap(),
            Arc::new(SequenceEntropy::new(if create { 2 } else { 600 })),
        ));
        participant.recover();
        let catalogue = Arc::new(Catalogue::new(Default::default()).unwrap());
        let definition = catalogue.definition(&offering()).unwrap();
        let family = Arc::new(
            Client::new(
                definition.clone(),
                &catalogue,
                Arc::new(Held(engine.clone())),
                BUDGET,
            )
            .unwrap(),
        );
        let service = Arc::new(
            ServiceProvider::new(engine.clone(), participant.clone(), BUDGET, 65536)
                .unwrap()
                .with_download_limit(Arc::new(|_| 1)),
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
            engine,
            participant,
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
                    service: "cr2se.public-file-sharing",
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

// Import one fixture share (a 16385-byte file) into a fresh host store.
fn seed_share(store: &Store) {
    let source = Scratch::new(&format!(
        "service-seed-{}",
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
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
    store
        .import(&built.manifest, |i| {
            built.tree.open(&built.manifest.files()[i].path)
        })
        .unwrap();
}

// The fixture file content.
fn content() -> Vec<u8> {
    (0..16_385u32).map(|i| (i % 251) as u8).collect()
}

// The ID of the seeded share.
fn share(node: &Node) -> ShareId {
    node.engine.store().shares()[0]
}

// A download of both pieces.
fn download(node: &Node) -> Value {
    Request::Download {
        share_id: share(node),
        range: Range {
            file_index: 0,
            first_piece: 0,
            piece_count: 2,
        },
    }
    .value()
}

// Manifest, download and catalog run through Services at their exact prices, each charged once, with results that pass the
// requester's checks.
#[test]
fn operations_run_through_services_with_exact_charges() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, 1000);
    let manifest = node.engine.store().manifest(share(&node)).unwrap();
    let length = manifest.bytes().len() as u64;
    let request = Request::Manifest {
        share_id: manifest.id(),
        maximum_manifest_bytes: 4096,
    };
    let price = node.engine.terms().manifest_price(length).unwrap();
    let (output, charged) = node.run(1, &request.value(), price).unwrap();
    assert_eq!(charged, price);
    let Response::Manifest {
        manifest: bytes, ..
    } = Response::parse(&output).unwrap()
    else {
        panic!("manifest")
    };
    assert_eq!(bytes, manifest.bytes());
    let (output, charged) = node.run(2, &download(&node), 2).unwrap();
    assert_eq!(charged, 2);
    let Response::Download { data, .. } = Response::parse(&output).unwrap() else {
        panic!("download")
    };
    assert_eq!(data, content());
    let catalog = Request::Catalog {
        after: None,
        limit: 5,
    };
    assert_eq!(node.run(3, &catalog.value(), 3).unwrap().1, 3);
    assert_eq!(node.balance(), 1000 - price - 2 - 3);
}

// An unhosted share, a short manifest bound, an invalid range and a price above the bound are refused before acceptance and
// cost nothing.
#[test]
fn refusals_before_acceptance_are_uncharged() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, 1000);
    let unknown = Request::Manifest {
        share_id: ShareId([9; 32]),
        maximum_manifest_bytes: 4096,
    };
    assert_eq!(
        node.admit(1, &unknown.value(), 100).err(),
        Some(Error::ShareUnavailable)
    );
    let short = Request::Manifest {
        share_id: share(&node),
        maximum_manifest_bytes: 70,
    };
    assert_eq!(node.admit(2, &short.value(), 100).err(), Some(Error::Limit));
    let bad = Request::Download {
        share_id: share(&node),
        range: Range {
            file_index: 0,
            first_piece: 2,
            piece_count: 1,
        },
    };
    assert!(node.admit(3, &bad.value(), 100).is_err());
    assert!(node.admit(4, &download(&node), 1).is_err());
    assert_eq!(node.balance(), 1000);
}

// SV-09: reopening at every coordination boundary aborts with no charge before execution, and otherwise commits exactly once
// with one charge and exactly the staged result.
#[test]
fn a_download_reopens_at_every_boundary() {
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
        let input = download(&node);
        let key = node.drive(1, &input, 2, cut);
        drop(node);
        let node = Node::open(&dir, false, 1002);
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
                let Response::Download { data, .. } = Response::parse(&output.unwrap()).unwrap()
                else {
                    panic!("download")
                };
                assert_eq!(data, content(), "{cut:?}");
            }
        }
        assert_eq!(
            node.participant.recover(),
            0,
            "{cut:?}: nothing stays prepared"
        );
    }
}

// A staged download keeps its exact result across a restart even when the share is withdrawn meanwhile.
#[test]
fn a_staged_result_survives_withdrawal() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, 1000);
    let key = node.drive(1, &download(&node), 2, Cut::Prepared);
    node.engine.withdraw(share(&node)).unwrap();
    drop(node);
    let node = Node::open(&dir, false, 1001);
    node.recover();
    let (phase, output) = node.outcome(key);
    assert_eq!(phase, Some(Phase::Committed));
    let Response::Download { data, .. } = Response::parse(&output.unwrap()).unwrap() else {
        panic!("download")
    };
    assert_eq!(data, content());
    assert_eq!(node.balance(), 998);
}

// A requester with a download in progress is refused another one before acceptance and without charge, as a host does for a
// peer it does not trust; once the first is committed or aborted, the next download is admitted.
#[test]
fn downloads_in_progress_are_bounded_per_requester() {
    let dir = Dir::new();
    let node = Node::open(&dir, true, 1000);
    let first = node.drive(1, &download(&node), 2, Cut::Staged);
    assert_eq!(node.admit(2, &download(&node), 2).err(), Some(Error::Limit));
    // Manifests are cheap and stay allowed meanwhile.
    let manifest = Request::Manifest {
        share_id: share(&node),
        maximum_manifest_bytes: 4096,
    };
    assert!(node.admit(3, &manifest.value(), 100).is_ok());
    let coordinate = node.grant(Action::Coordinate);
    let cc = context(&coordinate, node.deadline);
    node.runtime.prepare(&cc, first).unwrap();
    node.runtime.decide(&cc, first, Decision::Commit).unwrap();
    node.runtime.commit(&cc, first).unwrap();
    assert!(node.run(4, &download(&node), 2).is_ok());
    let aborted = node.drive(5, &download(&node), 2, Cut::Aborted);
    assert!(node.outcome(aborted).0 == Some(Phase::Aborted));
    assert!(node.run(6, &download(&node), 2).is_ok());
}
