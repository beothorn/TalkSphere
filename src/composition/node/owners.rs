//! Opens, creates and recovers every durable owner of one node before it admits peer work.
//!
//! Callers: `node-init` (create) and the node runtime (reopen). Order follows the Storage
//! handoff: Storage bytes and journal, then Ledger and Services under the same identity,
//! then Storage participant recovery against Services decisions, then the Board. Nothing
//! is published or reachable from the network here; publication is a separate step that
//! happens only after every owner has recovered.
use super::{
    adapters::{NativeClock, SystemCrypto},
    authority::NodeAuthority,
    catalog::FileCatalog,
    config::NodeConfig,
    families::{self, config::Family, standards::Catalogues},
    layout::Layout,
    observation_store::FileObservations,
    offering::{self, Prepared},
    replicas::book::Book,
    wanted,
};
use crate::composition::policy::{Configured, Event, Kind, Params, PeerView, Policy};
use crate::modules::{
    board,
    identity::api::IdentityId,
    ledger,
    peer_protocol::{self as peer, engine::endpoint::Endpoint},
    services::{self, value::Budget},
    storage::{self, contract::Clock as _},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, mpsc::Receiver},
    time::{Duration, Instant},
};

/// Logical value budget shared by Storage operations; fixes the finite object size profile.
pub const BUDGET: Budget = Budget {
    depth: 12,
    nodes: 4096,
    bytes: 65536,
};
/// Logical value budget of Public File Sharing: one download or manifest of up to 4 MiB plus its fields.
pub const FILES_BUDGET: Budget = Budget {
    depth: 12,
    nodes: 4096,
    bytes: crate::modules::file_sharing::profile::VALUE_BYTES,
};
/// Logical value budget of Computation: a 64 KiB source or result with its other fields.
pub const COMPUTATION_BUDGET: Budget = Budget {
    depth: 12,
    nodes: 4096,
    bytes: 262_144,
};
/// Coordinator and Peer Protocol bounds that let several 4 MiB File Sharing results be in flight at once. Finished records
/// are released once consumed, so these bound concurrent work, not history.
fn service_limits() -> services::contract::Limits {
    services::contract::Limits {
        bodies: 8 * crate::modules::file_sharing::profile::VALUE_BYTES,
        state_bytes: 12 * crate::modules::file_sharing::profile::VALUE_BYTES,
        ..Default::default()
    }
}
/// Whether a requester's local trust, in millionths, reaches `minimum` (at least 1, so an unknown identity never runs code
/// here). Trust is read when the request is assessed and again before its worker starts.
fn computation_trust(
    account: Arc<Account>,
    authority: Arc<ledger::authority::Authority>,
    local: IdentityId,
    minimum: u32,
) -> crate::modules::computation::service::provider::Trusted {
    Arc::new(move |peer| trust_of(&account, &authority, local, peer) >= minimum.max(1))
}

// The local trust of `peer` in millionths; zero when it cannot be read.
fn trust_of(
    account: &Account,
    authority: &ledger::authority::Authority,
    local: IdentityId,
    peer: IdentityId,
) -> u32 {
    authority
        .grant(local, ledger::authority::Action::Read, GRANT_BYTES)
        .ok()
        .and_then(|grant| {
            account
                .view(
                    &ledger::contract::Context {
                        version: 1,
                        grant: &grant,
                        deadline: Instant::now() + Duration::from_secs(5),
                        cancelled: false,
                    },
                    peer,
                )
                .ok()
        })
        .map_or(0, |view| view.trust.millionths())
}

/// How many File Sharing downloads a requester may have in progress at this host: one for an identity this node does not
/// trust, which still lets a downloader fetch its ranges one after another, and the policy's `pending` quota for a trusted
/// one. Having credits is not enough to occupy every 4 MiB slot of a host.
fn download_limit(
    account: Arc<Account>,
    authority: Arc<ledger::authority::Authority>,
    local: IdentityId,
    trusted: usize,
) -> crate::modules::file_sharing::service::provider::DownloadLimit {
    Arc::new(move |peer| {
        if trust_of(&account, &authority, local, peer) == 0 {
            1
        } else {
            trusted.max(1)
        }
    })
}

/// Upper bound for each owner call made during startup.
const STARTUP_DEADLINE: Duration = Duration::from_secs(30);
/// Authority lifetime budget for local grants, in bytes of control traffic.
const GRANT_BYTES: usize = 16_777_216;

/// Services coordinator over the native stores.
pub type Runtime = services::runtime::Coordinator<services::linux::FileStore>;
/// Peer Protocol endpoint over the native stores.
pub type NodeEndpoint = Endpoint<services::linux::FileStore, ledger::linux::FileStore>;
/// Native Ledger.
pub type Account = ledger::state::Ledger<ledger::linux::FileStore>;

/// The client catalogs of one node.
pub struct Client {
    /// Placements this node holds at other nodes, and the families' size port.
    pub placements: Arc<super::client::placements::Catalog>,
    /// Messages this node received, deduplicated.
    pub inbox: Arc<super::client::inbox::Inbox>,
    /// Followed publishers and their recorded posts.
    pub follows: Arc<super::client::follows::Follows>,
    /// Placements this node indexed elsewhere, remembered indexers and its own record version.
    pub discovery: Arc<super::client::discovery::Discovery>,
    /// Verified manifests and pieces of shares this node is downloading.
    pub files: Arc<crate::modules::file_sharing::download::Pieces>,
    /// Computations this node bought, kept for local checks.
    pub computations: Arc<super::client::computations::Computations>,
}

/// Every recovered owner plus the validated offering, ready for composition.
pub struct Owners {
    /// Public identity of this node.
    pub local: IdentityId,
    /// The node's signing and agreement authority, shared with every family that signs or decrypts.
    pub authority: Arc<dyn NodeAuthority>,
    /// Validated policy this node was opened with.
    pub config: NodeConfig,
    /// Peer Protocol endpoint for provider handling and requester plans.
    pub endpoint: NodeEndpoint,
    /// Services registry holding the Storage definition and handlers.
    pub registry: Arc<services::registry::Registry>,
    /// Services coordinator with retained original results.
    pub runtime: Arc<Runtime>,
    /// Services authority for local grants.
    pub services: Arc<services::authority::Authority>,
    /// Ledger of issuer-separated balances.
    pub account: Arc<Account>,
    /// Ledger authority for local grants.
    pub ledger_authority: Arc<ledger::authority::Authority>,
    /// Requester lease catalog.
    pub catalog: Arc<FileCatalog>,
    /// The client catalogs of what this identity placed, received and follows elsewhere.
    pub client: Client,
    /// Messaging, with its provider when configured.
    pub messaging: families::messaging::Installed,
    /// Hosted Publications, with its host when configured.
    pub hosted: families::hosted::Installed,
    /// The node's own page and feed, each served when configured.
    pub direct: families::direct::Installed,
    /// Discovery, with its indexer when configured.
    pub discovery: families::discovery::Installed,
    /// Public File Sharing, with its host when configured.
    pub files: families::files::Installed,
    /// Computation, with its provider when configured.
    pub computation: families::computation::Installed,
    /// Whether a provider handler is installed (an offering is configured).
    pub provider: bool,
    /// Validated peer policy parameters read from `policy.json` (defaults when absent).
    pub params: Params,
    /// Peer policy decisions built from the parameters.
    pub policy: Policy,
    /// Durable per-peer observations that policy decisions read.
    pub observations: Arc<FileObservations>,
    /// Hosted items and the replicas protecting them.
    pub replicas: Arc<Book>,
    /// Hosted placements protected as replica items, and the parts holding each backup.
    pub protected: Arc<super::replicas::protect::Index>,
    /// Path of the owner-only key that seals hosted items.
    pub replica_key: std::path::PathBuf,
    /// Wanted Storage work source, present when policy publishes wanted terms.
    pub wanted: Option<Arc<wanted::Work>>,
    /// Receiver of wanted-work completions, taken once by the runtime's completion handler.
    pub wanted_completions: Mutex<Option<Receiver<peer::engine::endpoint::requests::Completion>>>,
    board: Arc<board::state::Provider>,
    board_authority: Arc<board::authority::Authority>,
    prepared: Prepared,
}

/// Open the owners of an existing node, or create fresh ones when `create` is set. `authority` is
/// the node's protected identity; the node's public identity is the one it signs as.
/// Storage participants recover before this returns; nothing is published yet.
/// # Errors
/// Any owner that fails to open or recover stops startup with a message naming the stage.
pub fn open(
    layout: &Layout,
    config: NodeConfig,
    authority: Arc<dyn NodeAuthority>,
    create: bool,
) -> Result<Owners, String> {
    tracing::trace!("Opening node owners before admitting peer work");
    let local = authority.identity();
    config.validate().map_err(|e| e.to_string())?;
    let params = Params::load(&layout.policy()).map_err(|e| format!("peer policy: {e}"))?;
    let peer_policy = Configured::policy(params);
    let observations = Arc::new(
        FileObservations::open(&layout.observations())
            .map_err(|e| format!("opening the peer observations failed: {e:?}"))?,
    );
    let deadline = Instant::now() + STARTUP_DEADLINE;
    let services = Arc::new(services::authority::Authority::new());
    let grant = |action| {
        services
            .grant(local, action, GRANT_BYTES)
            .map_err(stage("Services grant"))
    };
    let register = grant(services::authority::Action::Register)?;
    let recover = grant(services::authority::Action::Recover)?;
    let coordinate = grant(services::authority::Action::Coordinate)?;
    let sc = services::contract::Context {
        version: 1,
        grant: &register,
        deadline,
        cancelled: false,
    };
    let catalogues = Catalogues::new()?;
    let catalogue = catalogues.storage.clone();
    // The registry recognizes every family's pinned definition; it still installs only the families registered below.
    let registry = Arc::new(
        services::registry::Registry::new(
            local,
            services.clone(),
            Default::default(),
            Arc::new(catalogues.recognized()),
        )
        .map_err(stage("Services registry"))?,
    );
    let clock = Arc::new(NativeClock::new()?);
    let prepared = offering::prepare(
        local,
        config.offering.as_ref(),
        params.credit.wanted.as_ref(),
        &catalogues,
        &config.families,
        authority.encryption_credential().as_ref(),
    )?;
    let catalog = Arc::new(
        if create {
            FileCatalog::create(&layout.catalog(), local)
        } else {
            FileCatalog::open(&layout.catalog(), local)
        }
        .map_err(|e| format!("opening the lease catalog failed: {e:?}"))?,
    );
    let storage = if config.offering.is_some() {
        let neutral = PeerView {
            peer: IdentityId([0; 32]),
            trust_millionths: 0,
            summary: Default::default(),
            now_seconds: 0,
        };
        let pending = peer_policy.quota.limits(&neutral).pending;
        Some(open_storage(
            layout,
            &config,
            local,
            create,
            clock.clone(),
            pending,
        )?)
    } else {
        None
    };
    let leases = Arc::new(Expectations {
        local,
        provider: storage
            .as_ref()
            .map(|(_, handler)| -> Arc<dyn storage::requester::client::Leases> { handler.clone() }),
        catalog: catalog.clone(),
    });
    let family = Arc::new(
        storage::requester::client::Client::new(
            prepared.definition.clone(),
            &catalogue,
            leases,
            clock.clone(),
            storage::requester::client::Policy {
                values: BUDGET,
                maximum_clock_difference_seconds: 60,
            },
        )
        .map_err(stage("Storage requester"))?,
    );
    registry
        .register(
            &sc,
            family,
            storage
                .as_ref()
                .map(|(_, handler)| -> Arc<dyn services::handler::Provider> { handler.clone() }),
        )
        .map_err(stage("Storage registration"))?;
    let (ledger_authority, account, read, ledger_coordinate) =
        open_ledger(layout, &config, local, create, deadline)?;
    // The client catalogs: what this identity placed, received and follows elsewhere. The placement catalog is every family
    // client's size port, so a quote is priced only from sizes this node recorded itself.
    let client_dir = layout.client();
    let opened = |what: &'static str| move |e| format!("opening the client {what} failed: {e:?}");
    let client = Client {
        placements: Arc::new(
            super::client::placements::Catalog::open(&client_dir.join("placements.json"), local)
                .map_err(opened("placement catalog"))?,
        ),
        inbox: Arc::new(
            super::client::inbox::Inbox::open(&client_dir.join("inbox.json"), local)
                .map_err(opened("inbox"))?,
        ),
        follows: Arc::new(
            super::client::follows::Follows::open(&client_dir.join("feeds"), local)
                .map_err(opened("subscriptions"))?,
        ),
        discovery: Arc::new(
            super::client::discovery::Discovery::open(&client_dir.join("discovery"), local)
                .map_err(opened("Discovery catalog"))?,
        ),
        files: Arc::new(
            crate::modules::file_sharing::download::Pieces::open(
                &client_dir.join("files"),
                Default::default(),
            )
            .map_err(|_| "the downloaded files store could not be opened".to_string())?,
        ),
        computations: Arc::new(
            super::client::computations::Computations::open(
                &client_dir.join("computations"),
                local,
            )
            .map_err(opened("kept computations"))?,
        ),
    };
    let sizes = Arc::new(super::client::placements::Sizes(client.placements.clone()));
    let messaging = families::messaging::install(
        config.families.get(Family::Messaging),
        families::messaging::Inputs {
            dir: &layout.family(Family::Messaging),
            authority: authority.clone(),
            account: account.clone(),
            policy: &peer_policy,
            catalogue: &catalogues.messaging,
            requester: sizes.clone(),
            budget: BUDGET,
        },
        ledger_authority
            .grant(local, ledger::authority::Action::Coordinate, GRANT_BYTES)
            .map_err(stage("Ledger grant"))?,
        &registry,
        &sc,
    )?;
    let hosted = families::hosted::install(
        config.families.get(Family::Hosted),
        families::hosted::Inputs {
            dir: &layout.family(Family::Hosted),
            local,
            account: account.clone(),
            policy: &peer_policy,
            catalogue: &catalogues.hosted,
            requester: sizes.clone(),
            budget: BUDGET,
        },
        ledger_authority
            .grant(local, ledger::authority::Action::Coordinate, GRANT_BYTES)
            .map_err(stage("Ledger grant"))?,
        &registry,
        &sc,
    )?;
    let direct = families::direct::install(
        config.families.get(Family::Pages),
        config.families.get(Family::Feeds),
        families::direct::Inputs {
            pages_dir: &layout.family(Family::Pages),
            feeds_dir: &layout.family(Family::Feeds),
            authority: authority.clone(),
            pages: &catalogues.pages,
            feeds: &catalogues.feeds,
            budget: BUDGET,
        },
        &registry,
        &sc,
    )?;
    let discovery = families::discovery::install(
        config.families.get(Family::Discovery),
        families::discovery::Inputs {
            dir: &layout.family(Family::Discovery),
            local,
            catalogue: &catalogues.discovery,
            requester: client.discovery.clone(),
            budget: BUDGET,
        },
        &registry,
        &sc,
    )?;
    let files = families::files::install(
        config.families.get(Family::Files),
        families::files::Inputs {
            dir: &layout.family(Family::Files),
            local,
            signer: authority.clone(),
            catalogue: &catalogues.files,
            pieces: client.files.clone(),
            budget: FILES_BUDGET,
            download_limit: download_limit(
                account.clone(),
                ledger_authority.clone(),
                local,
                peer_policy
                    .quota
                    .limits(&PeerView {
                        peer: IdentityId([0; 32]),
                        trust_millionths: 0,
                        summary: Default::default(),
                        now_seconds: 0,
                    })
                    .pending,
            ),
        },
        &registry,
        &sc,
    )?;
    let minimum_trust = config
        .families
        .get(Family::Computation)
        .and_then(|section| section.setting("minimumTrust"))
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1);
    let program = std::env::current_exe().map_err(stage("locating this executable"))?;
    let computation = families::computation::install(
        config.families.get(Family::Computation),
        families::computation::Inputs {
            dir: &layout.family(Family::Computation),
            local,
            catalogue: &catalogues.computation,
            budget: COMPUTATION_BUDGET,
            trusted: computation_trust(
                account.clone(),
                ledger_authority.clone(),
                local,
                minimum_trust,
            ),
            program: &program,
        },
        &registry,
        &sc,
    )?;
    let policy = ledger::terms::Policy {
        requester_credits: true,
        third_party: config.credits.third_party,
    };
    let accounting = Arc::new(services::accounting::Ledger::new(
        account.clone(),
        ledger_coordinate,
        policy,
    ));
    let runtime = Arc::new(
        Runtime::open(
            services::runtime::Config {
                local,
                authority: services.clone(),
                limits: service_limits(),
            },
            &services::contract::Context {
                grant: if create { &register } else { &recover },
                ..sc
            },
            services::linux::FileStore::open(&layout.services(), service_limits(), create)
                .map_err(stage("Services store"))?,
            accounting,
            registry.clone(),
            create,
        )
        .map_err(stage("Services runtime"))?,
    );
    if let Some((gate, _)) = &storage {
        gate.recover(
            &storage::recovery::Services {
                coordinator: &runtime,
                context: &services::contract::Context {
                    grant: &coordinate,
                    ..sc
                },
            },
            clock.now().map_err(stage("Storage clock"))?,
            None,
        )
        .map_err(stage("Storage recovery"))?;
    }
    // Families resume unfinished provider work after the coordinator opened and before anything is published.
    let resume_context = services::contract::Context {
        grant: &coordinate,
        ..sc
    };
    messaging.resume(&runtime, &resume_context)?;
    hosted.resume(&runtime, &resume_context)?;
    discovery.resume(&runtime, &resume_context)?;
    files.resume(&runtime, &resume_context)?;
    computation.resume(&runtime, &resume_context)?;
    direct.resume(&runtime, &resume_context)?;
    // The Board holds only derived publication state that every start republishes from the
    // configuration. A withdrawn offering (Storage, wanted Storage or any family) would make the old
    // snapshot unsupported without its provider handler, so drop it and let the new Board replace it.
    // Provider stores are untouched.
    if !create && layout.board().exists() && stale_board(layout, &prepared)? {
        tracing::debug!("Discarding the stale Board publication of a withdrawn offering");
        std::fs::remove_dir_all(layout.board()).map_err(stage("Board withdrawal"))?;
    }
    let board_authority = Arc::new(board::authority::Authority::new());
    let board = Arc::new(
        board::state::Provider::open(
            local,
            board_authority.clone(),
            Default::default(),
            registry.clone(),
            Box::new(
                board::linux::FileStore::open(&layout.board(), Default::default())
                    .map_err(stage("Board store"))?,
            ),
        )
        .map_err(stage("Board"))?,
    );
    let admission = Arc::new(
        peer::admission::LedgerGate::new(local, account.clone(), read, policy)
            .map_err(stage("Ledger admission"))?,
    );
    let replicas = Arc::new(
        Book::open(&layout.replicas())
            .map_err(|e| format!("opening the replica book failed: {e:?}"))?,
    );
    let protected = Arc::new(
        super::replicas::protect::Index::open(&layout.replicas())
            .map_err(|e| format!("opening the protected placement index failed: {e:?}"))?,
    );
    let work = params.credit.wanted.map(|terms| {
        Arc::new(wanted::Work::new(
            terms,
            replicas.clone(),
            peer_policy.redundancy.target(),
        ))
    });
    let (completed, completions) = std::sync::mpsc::sync_channel(64);
    let publisher = work
        .as_ref()
        .map(|work| peer::engine::endpoint::wanted::Publisher {
            policy: work.clone(),
            consent: Arc::new(peer::engine::endpoint::requests::Ceiling(
                work.terms().credits_per_object,
            )),
            completed,
        });
    let endpoint = Endpoint::new(peer::engine::endpoint::Config {
        local,
        authority: Arc::new(peer::authority::Authority::new()),
        services: services.clone(),
        board: board.clone(),
        board_authority: board_authority.clone(),
        registry: registry.clone(),
        runtime: runtime.clone(),
        ledger: account.clone(),
        ledger_authority: ledger_authority.clone(),
        gate: admission,
        transfer_policy: Arc::new(peer::ledger_control::transfer::Fixed(config.credits.fee)),
        claims: None,
        wanted: publisher,
        resources: Default::default(),
        limits: peer::contract::Limits {
            exchanges: 8,
            bodies: 16,
            nodes: 4096,
            quotes: 8,
            // One File Sharing body of up to 4 MiB plus framing; other families stay within their own smaller budgets.
            state_bytes: crate::modules::file_sharing::profile::VALUE_BYTES + 262_144,
            ..Default::default()
        },
        service_limits: service_limits(),
    })
    .map_err(stage("Peer Protocol endpoint"))?;
    Ok(Owners {
        local,
        authority,
        client,
        messaging,
        hosted,
        discovery,
        files,
        computation,
        direct,
        provider: storage.is_some(),
        policy: peer_policy,
        params,
        observations,
        replicas,
        protected,
        replica_key: layout.replica_key(),
        wanted: work,
        wanted_completions: Mutex::new(work_receiver(completions, params.credit.wanted.is_some())),
        config,
        endpoint,
        registry,
        runtime,
        services,
        account,
        ledger_authority,
        catalog,
        board,
        board_authority,
        prepared,
    })
}

// Whether the stored Board names an offering the prepared Board no longer publishes. A stored record
// that cannot be read stops startup instead of being discarded, because it may be corruption to inspect.
fn stale_board(layout: &Layout, prepared: &Prepared) -> Result<bool, String> {
    tracing::trace!("Comparing the stored Board with the configured offerings");
    use board::persistence::Persistence as _;
    let limits = Default::default();
    let Some(record) = board::linux::FileStore::open(&layout.board(), limits)
        .and_then(|mut store| store.load())
        .map_err(stage("Board inspection"))?
    else {
        return Ok(false);
    };
    let stored =
        board::offering::Board::parse(&record.board, limits).map_err(stage("Board inspection"))?;
    let current = board::offering::Board::parse(&prepared.board, limits)
        .map_err(stage("Board preparation"))?;
    Ok(stored
        .offerings
        .keys()
        .any(|id| !current.offerings.contains_key(id)))
}

// Keep the completion receiver only when wanted work exists; otherwise nothing will ever arrive.
fn work_receiver(
    completions: Receiver<peer::engine::endpoint::requests::Completion>,
    wanted: bool,
) -> Option<Receiver<peer::engine::endpoint::requests::Completion>> {
    wanted.then_some(completions)
}

/// Current Unix time in whole seconds, or zero when the system clock is before the epoch.
pub fn unix_seconds() -> u64 {
    tracing::trace!("Reading the Unix time for policy decisions");
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Owners {
    /// What policy decisions may know about `peer` at Unix time `now`: its current local trust
    /// (zero when unreadable, the safe direction) and recorded observations.
    pub fn peer_view(&self, peer: IdentityId, now: u64) -> PeerView {
        tracing::trace!("Building a peer view for a policy decision");
        let trust = self
            .ledger_authority
            .grant(self.local, ledger::authority::Action::Read, GRANT_BYTES)
            .ok()
            .and_then(|grant| {
                self.account
                    .view(
                        &ledger::contract::Context {
                            version: 1,
                            grant: &grant,
                            deadline: Instant::now() + Duration::from_secs(5),
                            cancelled: false,
                        },
                        peer,
                    )
                    .ok()
            })
            .map_or(0, |view| view.trust.millionths());
        PeerView {
            peer,
            trust_millionths: trust,
            summary: self.observations.summary(peer),
            now_seconds: now,
        }
    }

    /// Record a verified observation about `peer` and let the trust policy adjust local trust from it.
    /// Trust only changes when the policy returns a new value; failures to apply are logged, never raised,
    /// because the observation itself already happened.
    pub fn observe(&self, peer: IdentityId, event: Event) {
        tracing::trace!("Recording a verified peer observation");
        let now = unix_seconds();
        let kind = match event {
            Event::CheckPassed => Kind::CheckPassed,
            Event::CheckFailed => Kind::CheckFailed,
            Event::ContributionVerified => Kind::ContributionVerified,
            Event::Failed => Kind::Failed,
        };
        self.observations.record(peer, kind, now);
        let view = self.peer_view(peer, now);
        let Some(millionths) = self.policy.trust.adjust(&view, event) else {
            return;
        };
        let applied = ledger::accounting::Trust::new(millionths)
            .map_err(|e| format!("{e:?}"))
            .and_then(|trust| {
                let grant = self
                    .ledger_authority
                    .grant(
                        self.local,
                        ledger::authority::Action::Administer,
                        GRANT_BYTES,
                    )
                    .map_err(|e| format!("{e:?}"))?;
                self.account
                    .set_trust(
                        &ledger::contract::Context {
                            version: 1,
                            grant: &grant,
                            deadline: Instant::now() + Duration::from_secs(5),
                            cancelled: false,
                        },
                        peer,
                        trust,
                    )
                    .map_err(|e| format!("{e:?}"))
            });
        if let Err(error) = applied {
            tracing::warn!(
                error,
                "A trust adjustment decided by policy could not be applied"
            );
        }
    }

    /// Apply the bootstrap credit policy to a peer that just authenticated: at most one finite grant
    /// per identity within the policy's total budget. The grant is recorded durably before the Ledger
    /// changes, so a crash between the two can only lose a grant (the operator can grant by hand),
    /// never repeat one. Trust is only raised, never lowered below what the operator set.
    /// Returns whether a grant was applied.
    /// # Errors
    /// The observation file or the Ledger refused; nothing further is applied.
    pub fn bootstrap(&self, peer: IdentityId, now: u64) -> Result<bool, String> {
        tracing::trace!("Applying the bootstrap credit policy");
        let view = self.peer_view(peer, now);
        let Some(grant) = self
            .policy
            .credit
            .bootstrap(&view, self.observations.bootstrap_total())
        else {
            return Ok(false);
        };
        self.observations
            .record_bootstrap(peer, grant.credits, now)
            .map_err(|e| format!("recording the bootstrap grant failed: {e:?}"))?;
        let ledger_grant = self
            .ledger_authority
            .grant(
                self.local,
                ledger::authority::Action::Administer,
                GRANT_BYTES,
            )
            .map_err(stage("bootstrap grant authority"))?;
        let context = ledger::contract::Context {
            version: 1,
            grant: &ledger_grant,
            deadline: Instant::now() + Duration::from_secs(5),
            cancelled: false,
        };
        self.account
            .grant(&context, peer, grant.credits)
            .map_err(|e| format!("issuing the bootstrap credits failed: {e:?}"))?;
        if view.trust_millionths < grant.trust_millionths {
            let trust = ledger::accounting::Trust::new(grant.trust_millionths)
                .map_err(|e| format!("bootstrap trust is invalid: {e:?}"))?;
            self.account
                .set_trust(&context, peer, trust)
                .map_err(|e| format!("setting the bootstrap trust failed: {e:?}"))?;
        }
        Ok(true)
    }

    /// Publish the configured Board and definition, replacing any earlier publication.
    /// Call only after `open` succeeded, so no offering is visible before recovery.
    /// A requester-only node publishes an empty Board, which withdraws an earlier offering.
    /// # Errors
    /// The Board owner refuses the publication; the previous one stays in place.
    pub fn publish(&self) -> Result<(), String> {
        tracing::trace!("Publishing the node Board after recovery");
        let grant = self
            .board_authority
            .grant(self.local, board::authority::Action::Publish, GRANT_BYTES)
            .map_err(stage("Board grant"))?;
        let definitions = if self.provider {
            BTreeMap::from([(
                offering::OFFERING_ID.to_string(),
                self.prepared.definition_bytes.clone(),
            )])
        } else {
            BTreeMap::new()
        };
        let mut definitions = definitions;
        if let Some(bytes) = &self.prepared.wanted_definition_bytes {
            definitions.insert(offering::WANTED_ID.to_string(), bytes.clone());
        }
        for (id, bytes) in &self.prepared.family_definitions {
            definitions.insert(id.clone(), bytes.clone());
        }
        let candidate = board::prepared::Prepared::new(
            self.local,
            &self.prepared.board,
            &definitions,
            Default::default(),
            self.registry.as_ref(),
        )
        .map_err(stage("Board publication"))?;
        self.board
            .publish(
                &board::contract::Context {
                    grant: &grant,
                    deadline: Instant::now() + STARTUP_DEADLINE,
                    cancelled: false,
                },
                candidate,
            )
            .map(|_| ())
            .map_err(stage("Board publish"))
    }
}

/// Original lease expectations for the installed Storage family on a node that is both requester and
/// provider. When the provider is this node, the quote is the provider's own and its lease lives in the
/// provider journal; otherwise the lease was bought elsewhere and lives in the requester catalog.
struct Expectations {
    local: IdentityId,
    provider: Option<Arc<dyn storage::requester::client::Leases>>,
    catalog: Arc<FileCatalog>,
}
impl storage::requester::client::Leases for Expectations {
    // Route by provider so neither role can see the other role's leases.
    fn lease(
        &self,
        key: services::contract::OperationKey,
        provider: IdentityId,
        requester: IdentityId,
        id: [u8; 32],
    ) -> Result<storage::contract::Lease, services::Error> {
        tracing::trace!("Routing original lease expectations by provider role");
        if provider == self.local {
            return self
                .provider
                .as_ref()
                .ok_or(services::Error::Denied)?
                .lease(key, provider, requester, id);
        }
        storage::requester::client::Leases::lease(
            self.catalog.as_ref(),
            key,
            provider,
            requester,
            id,
        )
    }
}

type StorageParts = (
    Arc<storage::recovery::Gate>,
    Arc<storage::provider::Provider>,
);

// Open the durable byte store, journal and gate, and build the provider handler over them.
fn open_storage(
    layout: &Layout,
    config: &NodeConfig,
    local: IdentityId,
    create: bool,
    clock: Arc<NativeClock>,
    pending_per_peer: usize,
) -> Result<StorageParts, String> {
    tracing::trace!("Opening the durable Storage owner");
    let mut capacity = config.capacity;
    // The quota policy may only tighten the provider's per-requester operation limit.
    capacity.per_owner = capacity.per_owner.min(pending_per_peer);
    let bytes = Arc::new(
        storage::bytes::Store::open(&layout.storage(), create).map_err(stage("Storage bytes"))?,
    );
    let crypto = Arc::new(SystemCrypto);
    let limits = storage::image::Limits {
        bytes: 1_048_576usize
            .saturating_add(4096 * (capacity.leases + capacity.operations.saturating_mul(8)))
            .min(64 * 1_048_576),
        leases: capacity.leases,
        operations: capacity.operations.saturating_mul(8),
        values: BUDGET,
    };
    let journal = if create {
        storage::journal::Journal::initialize(
            local,
            bytes.clone(),
            crypto.clone(),
            limits,
            storage::retention::Anchor::new(clock.now().map_err(stage("Storage clock"))?),
        )
    } else {
        storage::journal::Journal::open(local, bytes.clone(), crypto.clone(), limits)
    }
    .map_err(stage("Storage journal"))?;
    let gate = Arc::new(
        storage::recovery::Gate::new(
            Arc::new(journal),
            bytes,
            storage::contract::Limits {
                bytes: capacity.bytes,
                leases: capacity.leases,
                operations: capacity.operations,
                result_bytes: capacity.result_bytes,
                per_owner: capacity.per_owner,
            },
        )
        .map_err(stage("Storage gate"))?,
    );
    let handler = Arc::new(
        storage::provider::Provider::new(
            gate.clone(),
            crypto,
            clock,
            storage::retrieve_result::Limits {
                result_bytes: 65536,
                object_bytes: super::config::MAXIMUM_OBJECT_BYTES,
                values: BUDGET,
            },
            capacity.leases,
        )
        .map_err(stage("Storage provider"))?,
    );
    Ok((gate, handler))
}

type LedgerParts = (
    Arc<ledger::authority::Authority>,
    Arc<Account>,
    ledger::authority::Grant,
    ledger::authority::Grant,
);

// Open or initialize the Ledger with the configured issuance budgets.
fn open_ledger(
    layout: &Layout,
    config: &NodeConfig,
    local: IdentityId,
    create: bool,
    deadline: Instant,
) -> Result<LedgerParts, String> {
    tracing::trace!("Opening the Ledger owner");
    let authority = Arc::new(ledger::authority::Authority::new());
    let grant = |action| {
        authority
            .grant(local, action, GRANT_BYTES)
            .map_err(stage("Ledger grant"))
    };
    let admin = grant(ledger::authority::Action::Administer)?;
    let read = grant(ledger::authority::Action::Read)?;
    let coordinate = grant(ledger::authority::Action::Coordinate)?;
    let context = ledger::contract::Context {
        version: 1,
        grant: &admin,
        deadline,
        cancelled: false,
    };
    let disk = ledger::linux::FileStore::open(&layout.ledger(), Default::default(), create)
        .map_err(stage("Ledger store"))?;
    let account = if create {
        ledger::state::Ledger::initialize(
            local,
            authority.clone(),
            disk,
            Default::default(),
            &context,
            config.credits.issuance,
            config.credits.internal,
        )
    } else {
        ledger::state::Ledger::open(
            local,
            authority.clone(),
            disk,
            Default::default(),
            &ledger::contract::Context {
                grant: &read,
                ..context
            },
        )
    }
    .map_err(stage("Ledger"))?;
    Ok((authority, Arc::new(account), read, coordinate))
}

// Convert an owner failure into a stage message; owner error enums carry no secrets or payloads.
fn stage<E: std::fmt::Debug>(name: &'static str) -> impl Fn(E) -> String {
    move |error| format!("{name} failed: {error:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    const ME: IdentityId = IdentityId([1; 32]);
    // A test authority for ME that never signs; these tests do not sign.
    fn me() -> Arc<dyn NodeAuthority> {
        Arc::new(crate::composition::node::authority::Unsigned(ME))
    }
    // Allocate a fresh private node root for one test.
    fn root() -> Layout {
        use std::os::unix::fs::DirBuilderExt;
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let path: PathBuf =
            std::env::temp_dir().join(format!("node-owners-{}", u64::from_le_bytes(nonce)));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .unwrap();
        Layout::new(path)
    }
    // A created node reopens with recovery, publishes only afterwards, and publication can repeat.
    #[test]
    fn create_reopen_and_publish_after_recovery() {
        let layout = root();
        let created = open(&layout, NodeConfig::default(), me(), true).unwrap();
        assert!(created.provider);
        drop(created);
        let reopened = open(&layout, NodeConfig::default(), me(), false).unwrap();
        reopened.publish().unwrap();
        reopened.publish().unwrap();
    }
    // A requester-only node installs no provider handler and still publishes (an empty Board).
    #[test]
    fn requester_only_node_has_no_provider() {
        let layout = root();
        let config = NodeConfig::parse(br#"{"version":1,"offering":null}"#).unwrap();
        let owners = open(&layout, config.clone(), me(), true).unwrap();
        assert!(!owners.provider);
        owners.publish().unwrap();
        drop(owners);
        let again = open(&layout, config, me(), false).unwrap();
        assert!(!again.provider);
    }
    // Changed terms and a later withdrawal across restart are accepted and republished.
    #[test]
    fn changed_and_withdrawn_terms_survive_restart() {
        let layout = root();
        drop(open(&layout, NodeConfig::default(), me(), true).unwrap());
        let mut changed = NodeConfig::default();
        changed.offering.as_mut().unwrap().check_price = 9;
        open(&layout, changed, me(), false)
            .unwrap()
            .publish()
            .unwrap();
        let withdrawn = NodeConfig::parse(br#"{"version":1,"offering":null}"#).unwrap();
        open(&layout, withdrawn, me(), false)
            .unwrap()
            .publish()
            .unwrap();
    }
    // Reopening an uninitialized root, or initializing twice, fails with a stage message and no panic.
    #[test]
    fn missing_and_existing_state_fail_explicitly() {
        let layout = root();
        let error = open(&layout, NodeConfig::default(), me(), false)
            .err()
            .unwrap();
        assert!(error.contains("failed"), "{error}");
        drop(open(&layout, NodeConfig::default(), me(), true).unwrap());
        assert!(open(&layout, NodeConfig::default(), me(), true).is_err());
    }
    // A stored Board is stale exactly when it names an offering the configuration no longer publishes.
    #[test]
    fn a_stored_board_is_stale_only_when_an_offering_is_withdrawn() {
        let layout = root();
        let owners = open(&layout, NodeConfig::default(), me(), true).unwrap();
        owners.publish().unwrap();
        drop(owners);
        let catalogues = Catalogues::new().unwrap();
        let same = offering::prepare(
            ME,
            NodeConfig::default().offering.as_ref(),
            None,
            &catalogues,
            &Default::default(),
            None,
        )
        .unwrap();
        assert!(!stale_board(&layout, &same).unwrap());
        let withdrawn =
            offering::prepare(ME, None, None, &catalogues, &Default::default(), None).unwrap();
        assert!(stale_board(&layout, &withdrawn).unwrap());
        // An unreadable stored Board stops startup instead of being discarded.
        let board = layout.board();
        for entry in std::fs::read_dir(&board).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                std::fs::write(&path, b"corrupt").unwrap();
            }
        }
        assert!(stale_board(&layout, &same).is_err());
    }
    // Invalid terms stop startup before any owner is created.
    #[test]
    fn invalid_terms_stop_before_creating_state() {
        let layout = root();
        let mut bad = NodeConfig::default();
        bad.offering.as_mut().unwrap().pricing = serde_json::Value::Null;
        assert!(open(&layout, bad, me(), true).is_err());
        assert!(!layout.storage().exists());
    }
    // Without family sections no optional family has a provider, so no peer proposal for one can be admitted; Messaging's
    // requester client is always installed. Storage is selectable as a provider only when an offering is configured.
    #[test]
    fn only_storage_is_installed() {
        let layout = root();
        let provider = open(&layout, NodeConfig::default(), me(), true).unwrap();
        assert!(provider.registry.select("cr2se.storage", 1, true).is_ok());
        assert_eq!(
            provider.registry.select("cr2se.messaging", 1, true).err(),
            Some(services::Error::Unsupported)
        );
        assert!(
            provider
                .registry
                .select("cr2se.messaging", 1, false)
                .is_ok()
        );
        assert!(provider.messaging.provider.is_none());
        assert!(provider.hosted.provider.is_none());
        assert!(
            provider
                .registry
                .select("cr2se.hosted-publication", 1, false)
                .is_ok()
        );
        assert!(
            provider
                .registry
                .select("cr2se.hosted-publication", 1, true)
                .is_err()
        );
        // The File Sharing requester is installed on every node; the host only with a section.
        assert!(provider.files.provider.is_none() && provider.files.engine.is_none());
        assert!(
            provider
                .registry
                .select("cr2se.public-file-sharing", 1, false)
                .is_ok()
        );
        assert!(
            provider
                .registry
                .select("cr2se.public-file-sharing", 1, true)
                .is_err()
        );
        // The Discovery requester is installed on every node; the indexer only with a section.
        assert!(provider.discovery.provider.is_none() && provider.discovery.indexer.is_none());
        assert!(
            provider
                .registry
                .select("cr2se.discovery", 1, false)
                .is_ok()
        );
        assert!(
            provider
                .registry
                .select("cr2se.discovery", 1, true)
                .is_err()
        );
        // Both publisher-served readers are installed; neither is served without a section.
        assert!(provider.direct.page.is_none() && provider.direct.feed.is_none());
        for service in ["cr2se.page", "cr2se.open-social-messaging"] {
            assert!(
                provider.registry.select(service, 1, false).is_ok(),
                "{service}"
            );
            assert!(
                provider.registry.select(service, 1, true).is_err(),
                "{service}"
            );
        }
        assert!(!layout.family(Family::Messaging).exists());
        // Every node can buy computation, but a node without the section runs no one's code.
        assert!(
            provider
                .registry
                .select("cr2se.computation", 1, false)
                .is_ok()
        );
        assert_eq!(
            provider.registry.select("cr2se.computation", 1, true).err(),
            Some(services::Error::Unsupported)
        );
        assert!(!layout.family(Family::Computation).exists());
        for family in ["cr2se.files", "cr2se.feeds", "cr2se.pages"] {
            assert_eq!(
                provider.registry.select(family, 1, true).err(),
                Some(services::Error::Unsupported),
                "{family}"
            );
            assert_eq!(
                provider.registry.select(family, 1, false).err(),
                Some(services::Error::Unsupported),
                "{family}"
            );
        }
        assert_eq!(
            provider.registry.select("cr2se.storage", 2, true).err(),
            Some(services::Error::Unsupported)
        );
        let only = root();
        let requester = open(
            &only,
            NodeConfig::parse(br#"{"version":1,"offering":null}"#).unwrap(),
            me(),
            true,
        )
        .unwrap();
        assert_eq!(
            requester.registry.select("cr2se.storage", 1, true).err(),
            Some(services::Error::Unsupported)
        );
        assert!(requester.registry.select("cr2se.storage", 1, false).is_ok());
    }
    // A configured Messaging section installs the provider in its own directory, publishes its offering after recovery,
    // and survives a reopen; withdrawing it later discards the stale Board but keeps the placement store.
    #[test]
    fn configured_messaging_is_provided_published_and_withdrawable() {
        let layout = root();
        let with = NodeConfig::parse(br#"{"version":1,"messaging":{}}"#).unwrap();
        let owners = open(&layout, with.clone(), me(), true).unwrap();
        assert!(owners.registry.select("cr2se.messaging", 1, true).is_ok());
        assert!(owners.messaging.provider.is_some());
        owners.publish().unwrap();
        drop(owners);
        let reopened = open(&layout, with, me(), false).unwrap();
        reopened.publish().unwrap();
        let board: serde_json::Value = serde_json::from_slice(&reopened.prepared.board).unwrap();
        assert_eq!(board["providedServices"][1]["id"], "messaging-standard");
        drop(reopened);
        assert!(layout.family(Family::Messaging).join("placements").exists());
        let without = open(&layout, NodeConfig::default(), me(), false).unwrap();
        without.publish().unwrap();
        assert!(without.messaging.provider.is_none());
        assert!(layout.family(Family::Messaging).join("placements").exists());
    }
    // A configured Computation section installs the provider, publishes its offering after Storage, keeps workers in an
    // owner-only directory and recovers its journal on reopen; removing the section withdraws the provider.
    #[test]
    fn configured_computation_is_provided_in_a_private_directory() {
        use std::os::unix::fs::PermissionsExt;
        let layout = root();
        let with = NodeConfig::parse(br#"{"version":1,"computation":{"minimumTrust":2}}"#).unwrap();
        drop(open(&layout, with.clone(), me(), true).unwrap());
        let owners = open(&layout, with, me(), false).unwrap();
        assert!(owners.computation.provider.is_some());
        assert!(owners.registry.select("cr2se.computation", 1, true).is_ok());
        owners.publish().unwrap();
        let board: serde_json::Value = serde_json::from_slice(&owners.prepared.board).unwrap();
        assert_eq!(board["providedServices"][1]["id"], "computation-standard");
        let work = layout.family(Family::Computation).join("work");
        let mode = std::fs::metadata(&work).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        assert!(layout.family(Family::Computation).join("journal").exists());
        drop(owners);
        let without = open(&layout, NodeConfig::default(), me(), false).unwrap();
        assert!(without.computation.provider.is_none());
        assert!(
            without
                .registry
                .select("cr2se.computation", 1, true)
                .is_err()
        );
    }
    // A configured Hosted Publications section installs the host beside Messaging; both offerings are published in the
    // fixed family order and both providers recover on reopen.
    #[test]
    fn configured_hosts_publish_beside_messaging() {
        let layout = root();
        let with = NodeConfig::parse(
            br#"{"version":1,"messaging":{},"hostedPublications":{"capacity":{"perPublisher":2}}}"#,
        )
        .unwrap();
        drop(open(&layout, with.clone(), me(), true).unwrap());
        let owners = open(&layout, with, me(), false).unwrap();
        assert!(owners.hosted.provider.is_some());
        assert!(
            owners
                .registry
                .select("cr2se.hosted-publication", 1, true)
                .is_ok()
        );
        owners.publish().unwrap();
        let board: serde_json::Value = serde_json::from_slice(&owners.prepared.board).unwrap();
        let ids: Vec<&str> = board["providedServices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            vec![
                "storage-standard",
                "messaging-standard",
                "hosted-publication-standard"
            ]
        );
        assert!(layout.family(Family::Hosted).join("journal").exists());
    }
    // A reachable publisher serves only its own page and feed (every other optional family absent, PF-13): the page comes from
    // the owner-only site directory, the feed keeps the message the node signed across a reopen, and both are published.
    #[test]
    fn a_direct_publisher_serves_its_page_and_feed_alone() {
        use std::os::unix::fs::PermissionsExt;
        let layout = root();
        let config = NodeConfig::parse(
            br#"{"version":1,"offering":null,"pages":{},"feeds":{"capacity":{"messages":4}}}"#,
        )
        .unwrap();
        let identity = crate::composition::node::authority::fresh(&layout.root().join("id"));
        let owners = open(&layout, config.clone(), identity.clone(), true).unwrap();
        let site = owners.direct.site.clone().unwrap();
        assert_eq!(
            std::fs::metadata(&site).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for (service, served) in [
            ("cr2se.page", true),
            ("cr2se.open-social-messaging", true),
            ("cr2se.messaging", false),
            ("cr2se.hosted-publication", false),
            ("cr2se.storage", false),
        ] {
            assert_eq!(
                owners.registry.select(service, 1, true).is_ok(),
                served,
                "{service}"
            );
        }
        let (store, publisher) = owners.direct.feed_store.clone().unwrap();
        let draft = crate::modules::public_feeds::publisher::Draft {
            body: "hello".into(),
            attachments: Vec::new(),
            published_at: None,
        };
        let message = publisher.publish(draft).unwrap();
        assert_eq!(store.len(), 1);
        owners.publish().unwrap();
        drop((owners, store, publisher));
        let again = open(&layout, config, identity, false).unwrap();
        let (store, _) = again.direct.feed_store.clone().unwrap();
        assert!(store.get(&message.content.message_id).is_some());
        again.publish().unwrap();
        // The Board carries the node's verified encryption credential, identical across the reopen.
        let board: serde_json::Value = serde_json::from_slice(&again.prepared.board).unwrap();
        let key = crate::modules::messaging::credential::find_recipient_key(&board, again.local)
            .unwrap()
            .unwrap();
        assert_eq!(key.identity_public_key, again.authority.public_key());
        assert_eq!(
            board["identityEncryption"],
            again.authority.encryption_credential().unwrap()
        );
    }
    // A missing owner directory stops startup naming that owner instead of continuing partially.
    #[test]
    fn a_missing_owner_stops_startup() {
        let layout = root();
        drop(open(&layout, NodeConfig::default(), me(), true).unwrap());
        std::fs::remove_dir_all(layout.ledger()).unwrap();
        let error = open(&layout, NodeConfig::default(), me(), false)
            .err()
            .unwrap();
        assert!(error.contains("Ledger"), "{error}");
    }
    // A second opener cannot share the exclusive owners while the first is alive.
    #[test]
    fn owners_are_exclusive() {
        let layout = root();
        let first = open(&layout, NodeConfig::default(), me(), true).unwrap();
        assert!(open(&layout, NodeConfig::default(), me(), false).is_err());
        drop(first);
    }
}
