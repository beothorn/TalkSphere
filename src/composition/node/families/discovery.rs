//! Discovery in a node: the indexer when `node.json` configures it, and the requester client on every node.
//!
//! Callers: owner opening, in the same order as the other families: open the placement store and journal, build the indexer,
//! recover the participant deferring to Services, register provider and client, and resume unfinished operations
//! ([`Installed::resume`]) after the Services coordinator opens and before the Board publishes the offering. An indexer also
//! believes itself to offer Discovery, so its own address record (once published) is returned as a candidate. Dependencies:
//! the Discovery module's public contracts (CR2SE 554246b) and the client catalog of placements this node indexed elsewhere.
//! The indexer's files live under `discovery/` in the node root.
use super::config::{Family, Section};
use crate::{
    composition::{
        messaging::{SystemClock, SystemRandom},
        node::owners::Runtime,
    },
    modules::{
        discovery::{
            codec::RecordId,
            index::{
                Indexer,
                cache::{self, Cache},
                store::{IndexId, Limits, Store},
            },
            service::{
                client::{Client, Placements},
                journal::Journal,
                participant::Participant,
                provider::ServiceProvider,
                recovery,
            },
            standard::Catalogue,
            terms::Terms,
        },
        identity::api::IdentityId,
        services::{self, contract::OperationKey, value::Budget},
    },
};
use std::{path::Path, sync::Arc};

/// Retained journal entries of finished Discovery operations.
const JOURNAL_ENTRIES: usize = 256;

/// What a node installed for Discovery.
pub struct Installed {
    /// The provider adapter, present only when the node is an indexer.
    pub provider: Option<Arc<ServiceProvider>>,
    /// The indexer engine, for observations, the cache and inspection.
    pub indexer: Option<Arc<Indexer>>,
}

/// Everything Discovery composition needs from owner opening.
pub struct Inputs<'a> {
    /// Directory holding the indexer's `placements` and `journal`.
    pub dir: &'a Path,
    /// The node identity.
    pub local: IdentityId,
    /// The pinned Discovery catalogue.
    pub catalogue: &'a Catalogue,
    /// Placements this node indexed elsewhere (the client Discovery catalog).
    pub requester: Arc<dyn Placements>,
    /// Value bounds of every Discovery result.
    pub budget: Budget,
}

/// Open, recover and register Discovery. `section` selects the indexer; the client is always registered.
/// # Errors
/// A message naming the stage when a store, recovery, terms or registration fails; nothing is published.
pub fn install(
    section: Option<&Section>,
    inputs: Inputs<'_>,
    registry: &services::registry::Registry,
    context: &services::contract::Context<'_>,
) -> Result<Installed, String> {
    tracing::trace!("Installing the Discovery family");
    let failed = |stage: &str| format!("Discovery {stage} failed");
    let terms_section = section
        .cloned()
        .unwrap_or_else(|| Section::defaults(Family::Discovery));
    let offering = terms_section
        .offering(inputs.local)
        .map_err(|_| failed("terms"))?;
    let definition = inputs
        .catalogue
        .definition(&offering)
        .map_err(|_| failed("definition"))?;
    let (provider, indexer) = match section {
        None => (None, None),
        Some(section) => {
            let (provider, indexer) = open_indexer(section, &offering, &inputs)?;
            (Some(provider), Some(indexer))
        }
    };
    let placements: Arc<dyn Placements> = Arc::new(Routed {
        local: inputs.local,
        indexer: indexer.clone(),
        requester: inputs.requester.clone(),
    });
    let client = Arc::new(
        Client::new(
            definition,
            inputs.catalogue,
            placements,
            Arc::new(SystemClock),
            inputs.budget,
        )
        .map_err(|_| failed("client"))?,
    );
    registry
        .register(
            context,
            client,
            provider
                .as_ref()
                .map(|p| -> Arc<dyn services::handler::Provider> { p.clone() }),
        )
        .map_err(|_| failed("registration"))?;
    Ok(Installed { provider, indexer })
}

impl Installed {
    /// Resume unfinished indexer operations through the Services coordinator; nothing to do without an indexer.
    /// # Errors
    /// A message when recovery fails; startup must stop.
    pub fn resume(
        &self,
        coordinator: &Runtime,
        context: &services::contract::Context<'_>,
    ) -> Result<(), String> {
        tracing::trace!("Resuming unfinished Discovery operations");
        let Some(provider) = &self.provider else {
            return Ok(());
        };
        recovery::resume(coordinator, context, provider.as_ref())
            .map(|_| ())
            .map_err(|_| "Discovery recovery failed".to_string())
    }
}

// Open the indexer's durable state, build the engine, recover the participant and build the adapter.
fn open_indexer(
    section: &Section,
    offering: &crate::modules::board::offering::Offering,
    inputs: &Inputs<'_>,
) -> Result<(Arc<ServiceProvider>, Arc<Indexer>), String> {
    tracing::trace!("Opening the Discovery indexer");
    let failed = |stage: &str| format!("Discovery {stage} failed");
    let capacity = |name: &str| section.capacity(name).ok_or_else(|| failed("capacity"));
    let count = |name: &str| {
        capacity(name).and_then(|v| usize::try_from(v).map_err(|_| failed("capacity")))
    };
    let store = Store::open(
        &inputs.dir.join("placements"),
        Limits {
            placements: count("placements")?,
            bytes: capacity("bytes")?,
            per_requester: count("perRequester")?,
            per_signer: count("perSigner")?,
            per_key: count("perKey")?,
        },
    )
    .map_err(|_| failed("placement store"))?;
    let terms = Terms::parse(offering, inputs.local).map_err(|_| failed("terms"))?;
    let indexer = Arc::new(Indexer::new(
        inputs.local,
        offering.id.clone(),
        terms,
        store,
        Cache::new(cache::Limits {
            records: count("records")?,
            ..cache::Limits::default()
        }),
        Arc::new(SystemClock),
        Arc::new(SystemRandom),
    ));
    indexer.note_indexer(inputs.local, true);
    let participant = Arc::new(Participant::new(
        indexer.clone(),
        Journal::open(&inputs.dir.join("journal"), JOURNAL_ENTRIES)
            .map_err(|_| failed("journal"))?,
        Arc::new(SystemRandom),
        inputs.budget,
    ));
    participant.recover();
    let provider = ServiceProvider::new(participant, inputs.budget, inputs.budget.bytes)
        .map_err(|_| failed("indexer"))?;
    Ok((Arc::new(provider), indexer))
}

// Placements by role: checks of this node's own placements are answered from its store, anything indexed elsewhere from the
// client catalog, so neither role can authorize from the other's state.
struct Routed {
    local: IdentityId,
    indexer: Option<Arc<Indexer>>,
    requester: Arc<dyn Placements>,
}

impl Placements for Routed {
    // Route by the provider the check names.
    fn held(
        &self,
        key: OperationKey,
        provider: IdentityId,
        index: IndexId,
        record: RecordId,
    ) -> Result<(), services::Error> {
        match &self.indexer {
            Some(own) if provider == self.local => {
                let now = own.now().map_err(services::Error::from)?;
                own.entitlement(key.requester, index, record, now)
                    .map_err(|_| services::Error::Denied)
            }
            _ => self.requester.held(key, provider, index, record),
        }
    }
}
