//! Independent native owners for one node of the explicit feeds exercise: its Services, Ledger, Board and, by role, the hosted publication stores of a host or the
//! durable feed of a direct publisher, all under one node directory, built around the node's shared protected identity. A node registers only the families its role
//! needs, so a direct publisher serves its feed with every other optional family absent (PF-13).
use super::{failure, node::ProtectedIdentity};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use talksphere::{
    composition::messaging::{NodeIdentity, SystemClock, SystemRandom},
    modules::{
        board,
        hosted_publications::{
            ids::PlacementId,
            journal::Journal,
            participant::Participant,
            provider::Provider as Engine,
            recovery::DeferToServices,
            service::{
                client::{Client, Placements},
                placements::StorePlacements,
                provider::ServiceProvider,
                recovery::resume,
            },
            standard::Catalogue,
            store::{Limits, Store},
            terms::Terms,
        },
        identity::{api::IdentityId, text},
        ledger,
        messaging::{ports::FixedLimits, service::release::LedgerIssuer},
        peer_protocol as peer,
        public_feeds::{
            publisher::Publisher as FeedPublisher,
            service::{
                client::Client as FeedClient, provider::FeedProvider,
                recovery::resume as resume_feed, standard::Catalogue as FeedCatalogue,
            },
            store::FeedStore,
            terms::Terms as FeedTerms,
        },
        services::{self, value::Budget},
    },
};

pub(super) type Endpoint =
    peer::engine::endpoint::Endpoint<services::linux::FileStore, ledger::linux::FileStore>;
pub(super) type Runtime = services::runtime::Coordinator<services::linux::FileStore>;

/// Value bounds shared by every service result in the exercise.
pub(super) const BUDGET: Budget = Budget {
    depth: 8,
    nodes: 4096,
    bytes: 65536,
};
/// Credits a provider's ledger grants every requester, and the matching balance each requester holds at that provider.
const DEMO_CREDITS: u64 = 1_000_000;
pub(super) const HOSTED_OFFERING: &str = "hosted-publication-standard";
pub(super) const FEED_OFFERING: &str = "open-social-feed";
/// A fixed share of a placement's payments released on early removal (percent), the demonstration's peer policy.
const RELEASE_PERCENT: u64 = 50;

/// What a node does in the exercise.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// Hosts hosted publications for others (hosted family, provider side).
    Host,
    /// Serves its own feed to paying readers (feed family, provider side) and nothing else.
    Direct,
    /// Stores its posts at hosts and never serves anyone (hosted family, requester side).
    Publisher,
    /// Reads hosts and direct feeds (both families, requester side).
    Reader,
}

/// Everything one node owns; the endpoint is the only handle the Peer Protocol needs.
pub(super) struct Owners {
    pub endpoint: Endpoint,
    pub registry: Arc<services::registry::Registry>,
    pub runtime: Arc<Runtime>,
    pub services: Arc<services::authority::Authority>,
    pub account: Arc<ledger::state::Ledger<ledger::linux::FileStore>>,
    pub ledger_authority: Arc<ledger::authority::Authority>,
    /// The durable feed and its local publication tool, present only on a direct publisher.
    pub feed: Option<(Arc<FeedStore>, FeedPublisher)>,
}

/// What a requester knows about its own placements (the content size it stored); a provider can never choose the
/// size it is paid for.
#[derive(Default)]
pub(super) struct Known(pub Mutex<BTreeMap<PlacementId, u64>>);
impl Placements for Known {
    // Only sizes the exercise recorded are known, like a real requester catalog.
    fn content_size(
        &self,
        _: services::contract::OperationKey,
        _: IdentityId,
        id: PlacementId,
    ) -> Result<u64, services::Error> {
        tracing::trace!("Looking up a placement size in the exercise catalog");
        self.0
            .lock()
            .map_err(|_| services::Error::Unavailable)?
            .get(&id)
            .copied()
            .ok_or(services::Error::Denied)
    }
}

// A catalogue that recognizes every family a node registers: the first pinned catalogue that accepts the definition wins.
struct Recognized(Vec<Arc<dyn services::registry::Standards>>);
impl services::registry::Standards for Recognized {
    // Each family's catalogue refuses every other family's definition, so at most one accepts.
    fn validate(&self, definition: &board::definition::Definition) -> Result<(), services::Error> {
        tracing::trace!("Recognizing a definition against the installed catalogues");
        let mut last = services::Error::Unsupported;
        for catalogue in &self.0 {
            match catalogue.validate(definition) {
                Ok(()) => return Ok(()),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
}

/// The hosted offering published by `issuer`, as a requester validates it from that provider's Board.
pub(super) fn hosted_offering(issuer: IdentityId) -> Result<board::offering::Offering, String> {
    tracing::trace!("Reading the pinned hosted publication offering");
    hosted_value(issuer).map(|(_, parsed)| parsed)
}

/// The feed offering published by `issuer`.
pub(super) fn feed_offering(issuer: IdentityId) -> Result<board::offering::Offering, String> {
    tracing::trace!("Reading the pinned feed offering");
    feed_value(issuer).map(|(_, parsed)| parsed)
}

// Parse one offering value through the Board so every field is validated.
fn parsed(value: &serde_json::Value, id: &str) -> Result<board::offering::Offering, String> {
    let raw = serde_json::json!({"version":1,"providedServices":[value],"wantedServices":[]});
    board::offering::Board::parse(raw.to_string().as_bytes(), Default::default())
        .map_err(failure)?
        .offerings
        .remove(id)
        .ok_or_else(|| "Missing offering".into())
}

// The pinned hosted offering published by `issuer`, with bounds large enough for demonstration posts.
fn hosted_value(
    issuer: IdentityId,
) -> Result<(serde_json::Value, board::offering::Offering), String> {
    tracing::trace!("Building the pinned hosted publication offering");
    let mut value: serde_json::Value = serde_json::from_str(include_str!(
        "../../src/modules/hosted_publications/fixtures/offering.json"
    ))
    .map_err(failure)?;
    value["creditIssuer"] = text::format(issuer).into();
    value["info"]["maximumContentBytes"] = 4096.into();
    value["info"]["maximumRetentionSeconds"] = 600.into();
    value["info"]["maximumTotalRetentionSeconds"] = 1200.into();
    value["info"]["maximumListResults"] = 2.into();
    let offering = parsed(&value, HOSTED_OFFERING)?;
    Ok((value, offering))
}

// The pinned feed offering published by `issuer`: read price 3, up to 10 results per page.
fn feed_value(
    issuer: IdentityId,
) -> Result<(serde_json::Value, board::offering::Offering), String> {
    tracing::trace!("Building the pinned feed offering");
    let mut value: serde_json::Value = serde_json::from_str(include_str!(
        "../../src/modules/public_feeds/fixtures/offering.json"
    ))
    .map_err(failure)?;
    value["creditIssuer"] = text::format(issuer).into();
    let offering = parsed(&value, FEED_OFFERING)?;
    Ok((value, offering))
}

/// Open one node's stores under `root` (created here) for `role`. `others` are the peers whose accounts this node's ledger funds (as provider) or holds (as
/// requester).
pub(super) fn open(
    root: &Path,
    identity: ProtectedIdentity,
    role: Role,
    others: &[IdentityId],
) -> Result<Owners, String> {
    tracing::trace!("Opening independent native owners for the authenticated feeds exercise");
    std::fs::create_dir(root).map_err(failure)?;
    let signer = Arc::new(NodeIdentity(identity));
    let local = talksphere::modules::messaging::ports::Signer::identity(signer.as_ref());
    let deadline = Instant::now() + Duration::from_secs(30);
    let provider = matches!(role, Role::Host | Role::Direct);

    // Ledger first: a host issues release credits through it.
    let la = Arc::new(ledger::authority::Authority::new());
    let grant = |action| la.grant(local, action, 16_777_216).map_err(failure);
    let admin = grant(ledger::authority::Action::Administer)?;
    let read = grant(ledger::authority::Action::Read)?;
    let ledger_coordinate = grant(ledger::authority::Action::Coordinate)?;
    let release_grant = grant(ledger::authority::Action::Coordinate)?;
    let lc = ledger::contract::Context {
        version: 1,
        grant: &admin,
        deadline,
        cancelled: false,
    };
    let disk = ledger::linux::FileStore::open(&root.join("ledger"), Default::default(), true)
        .map_err(failure)?;
    let account = ledger::state::Ledger::initialize(
        local,
        la.clone(),
        disk,
        Default::default(),
        &lc,
        DEMO_CREDITS * 4,
        10_000,
    )
    .map_err(failure)?;
    for other in others {
        let trust = ledger::accounting::Trust::new(1).map_err(failure)?;
        if provider {
            account.grant(&lc, *other, DEMO_CREDITS).map_err(failure)?;
        } else {
            account
                .set_owned(&lc, *other, DEMO_CREDITS)
                .map_err(failure)?;
        }
        account.set_trust(&lc, *other, trust).map_err(failure)?;
    }
    let account = Arc::new(account);

    let services = Arc::new(services::authority::Authority::new());
    let sgrant = |action| services.grant(local, action, 16_777_216).map_err(failure);
    let register = sgrant(services::authority::Action::Register)?;
    let coordinate = sgrant(services::authority::Action::Coordinate)?;
    let sc = services::contract::Context {
        version: 1,
        grant: &register,
        deadline,
        cancelled: false,
    };
    let hosted_catalogue = Arc::new(Catalogue::new(Default::default()).map_err(failure)?);
    let feed_catalogue = Arc::new(FeedCatalogue::new(Default::default()).map_err(failure)?);
    // A node recognizes only the families its role installs.
    let standards: Vec<Arc<dyn services::registry::Standards>> = match role {
        Role::Host | Role::Publisher => vec![hosted_catalogue.clone()],
        Role::Direct => vec![feed_catalogue.clone()],
        Role::Reader => vec![hosted_catalogue.clone(), feed_catalogue.clone()],
    };
    let registry = Arc::new(
        services::registry::Registry::new(
            local,
            services.clone(),
            Default::default(),
            Arc::new(Recognized(standards)),
        )
        .map_err(failure)?,
    );

    // The hosted family: a host serves it, a publisher and a reader only request it.
    let known = Arc::new(Known::default());
    let (hosted_raw, hosted_parsed) = hosted_value(local)?;
    let hosted_definition = hosted_catalogue
        .definition(&hosted_parsed)
        .map_err(failure)?;
    let mut hosted_service = None;
    if matches!(role, Role::Host | Role::Publisher | Role::Reader) {
        let mut placements: Arc<dyn Placements> = known.clone();
        if role == Role::Host {
            let store = Arc::new(
                Store::open(
                    &root.join("placements"),
                    Limits {
                        placements: 32,
                        content_bytes: 100_000,
                    },
                )
                .map_err(failure)?,
            );
            // A host prices renewals from its own durable placements, never from a requester's catalog.
            placements = Arc::new(StorePlacements(store.clone()));
            let terms = Terms::parse(&hosted_parsed, local).map_err(failure)?;
            let engine = Engine::new(
                terms,
                store,
                Arc::new(SystemClock),
                Arc::new(SystemRandom),
                Arc::new(FixedLimits::default()),
            )
            .with_release_policy(Arc::new(|payments: u64, minimum: u64| {
                (payments * RELEASE_PERCENT / 100).max(minimum)
            }))
            .with_release_issuer(Arc::new(LedgerIssuer::new(
                account.clone(),
                release_grant,
                Duration::from_secs(60),
            )));
            let participant = Arc::new(Participant::new(
                Arc::new(engine),
                Journal::open(&root.join("journal"), 64).map_err(failure)?,
                Arc::new(SystemRandom),
            ));
            participant.recover(&DeferToServices).map_err(failure)?;
            hosted_service = Some(Arc::new(
                ServiceProvider::new(participant, BUDGET, 65536).map_err(failure)?,
            ));
        }
        let family = Arc::new(
            Client::new(
                hosted_definition.clone(),
                &hosted_catalogue,
                placements,
                BUDGET,
            )
            .map_err(failure)?,
        );
        registry
            .register(
                &sc,
                family,
                hosted_service
                    .as_ref()
                    .map(|s| -> Arc<dyn services::handler::Provider> { s.clone() }),
            )
            .map_err(failure)?;
    }

    // The feed family: a direct publisher serves it from its own durable feed, a reader only requests it.
    let (feed_raw, feed_parsed) = feed_value(local)?;
    let feed_definition = feed_catalogue.definition(&feed_parsed).map_err(failure)?;
    let mut feed_service = None;
    let mut feed = None;
    if matches!(role, Role::Direct | Role::Reader) {
        if role == Role::Direct {
            let terms = FeedTerms::parse(&feed_parsed).map_err(failure)?;
            let store = Arc::new(
                FeedStore::open(&root.join("feed"), local, terms.limits, 256).map_err(failure)?,
            );
            let publisher = FeedPublisher::new(
                signer.clone(),
                Arc::new(SystemRandom),
                Arc::new(SystemClock),
                store.clone(),
            )
            .map_err(failure)?;
            feed_service = Some(Arc::new(
                FeedProvider::new(
                    local,
                    store.clone(),
                    Journal::open(&root.join("feed-journal"), 64).map_err(failure)?,
                    Arc::new(SystemRandom),
                    BUDGET,
                    65536,
                )
                .map_err(failure)?,
            ));
            feed = Some((store, publisher));
        }
        let family = Arc::new(
            FeedClient::new(feed_definition.clone(), &feed_catalogue, BUDGET).map_err(failure)?,
        );
        registry
            .register(
                &sc,
                family,
                feed_service
                    .as_ref()
                    .map(|s| -> Arc<dyn services::handler::Provider> { s.clone() }),
            )
            .map_err(failure)?;
    }

    let policy = ledger::terms::Policy {
        requester_credits: true,
        third_party: false,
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
                limits: Default::default(),
            },
            &services::contract::Context {
                grant: &register,
                ..sc
            },
            services::linux::FileStore::open(&root.join("services"), Default::default(), true)
                .map_err(failure)?,
            accounting,
            registry.clone(),
            true,
        )
        .map_err(failure)?,
    );
    // Startup recovery runs after the coordinator opens and before anything is offered.
    let recovery_context = services::contract::Context {
        grant: &coordinate,
        ..sc
    };
    if let Some(service) = &hosted_service {
        resume(&runtime, &recovery_context, service.as_ref()).map_err(failure)?;
    }
    if let Some(service) = &feed_service {
        resume_feed(&runtime, &recovery_context, service.as_ref()).map_err(failure)?;
    }

    let ba = Arc::new(board::authority::Authority::new());
    let board = Arc::new(
        board::state::Provider::open(
            local,
            ba.clone(),
            Default::default(),
            registry.clone(),
            Box::new(
                board::linux::FileStore::open(&root.join("board"), Default::default())
                    .map_err(failure)?,
            ),
        )
        .map_err(failure)?,
    );
    let publish = ba
        .grant(local, board::authority::Action::Publish, 16_777_216)
        .map_err(failure)?;
    let (offered, definitions) = match role {
        Role::Host => (
            Some(hosted_raw),
            BTreeMap::from([(
                HOSTED_OFFERING.to_string(),
                hosted_definition.document.bytes().to_vec(),
            )]),
        ),
        Role::Direct => (
            Some(feed_raw),
            BTreeMap::from([(
                FEED_OFFERING.to_string(),
                feed_definition.document.bytes().to_vec(),
            )]),
        ),
        Role::Publisher | Role::Reader => (None, BTreeMap::new()),
    };
    let raw = serde_json::to_vec(&serde_json::json!({
        "version":1,"providedServices":offered.into_iter().collect::<Vec<_>>(),"wantedServices":[]
    }))
    .map_err(failure)?;
    // The offering is published only now that recovery finished and the handler is registered.
    let prepared = board::prepared::Prepared::new(
        local,
        &raw,
        &definitions,
        Default::default(),
        registry.as_ref(),
    )
    .map_err(failure)?;
    board
        .publish(
            &board::contract::Context {
                grant: &publish,
                deadline,
                cancelled: false,
            },
            prepared,
        )
        .map_err(failure)?;

    let gate = Arc::new(
        peer::admission::LedgerGate::new(local, account.clone(), read, policy).map_err(failure)?,
    );
    let endpoint = Endpoint::new(peer::engine::endpoint::Config {
        local,
        authority: Arc::new(peer::authority::Authority::new()),
        services: services.clone(),
        board,
        board_authority: ba,
        registry: registry.clone(),
        runtime: runtime.clone(),
        ledger: account.clone(),
        ledger_authority: la.clone(),
        gate,
        transfer_policy: Arc::new(peer::ledger_control::transfer::Fixed(0)),
        claims: None,
        wanted: None,
        resources: Default::default(),
        limits: peer::contract::Limits {
            exchanges: 4,
            bodies: 16,
            nodes: 4096,
            quotes: 4,
            state_bytes: 1_048_576,
            ..Default::default()
        },
        service_limits: Default::default(),
    })
    .map_err(failure)?;
    Ok(Owners {
        endpoint,
        registry,
        runtime,
        services,
        account,
        ledger_authority: la,
        feed,
    })
}
