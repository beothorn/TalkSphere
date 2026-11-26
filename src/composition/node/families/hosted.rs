//! Hosted Publications in a node: the host when `node.json` configures it, and the publisher and reader client on every node.
//!
//! Callers: owner opening, in the order the [Hosted Publications handoff](../../../modules/hosted_publications/HANDOFF.md)
//! requires: open the placement store and journal, build the engine with release credits and the per-publisher limit,
//! recover the participant against Services decisions, register provider and client, and resume unfinished operations
//! ([`Installed::resume`]) after the Services coordinator opens and before the Board publishes the offering. Dependencies: the
//! Hosted Publications module's public contracts (version 1, accepted upstream in CR2SE 3219a71), the node Ledger and peer
//! policy. The host's files live under `hostedPublications/` in the node root.
use super::config::{Family, Section};
use crate::{
    composition::{
        messaging::{SystemClock, SystemRandom},
        node::owners::{Account, Runtime},
        policy::Policy,
    },
    modules::{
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
                recovery,
            },
            standard::Catalogue,
            store::{Limits, Store},
            terms::Terms,
        },
        identity::api::IdentityId,
        ledger,
        messaging::{ports::FixedLimits, service::release::LedgerIssuer},
        services::{self, contract::OperationKey, value::Budget},
    },
};
use std::{path::Path, sync::Arc, time::Duration};

/// Longest one release-credit issuance may wait for the Ledger.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(60);
/// Retained journal entries of finished hosted operations.
const JOURNAL_ENTRIES: usize = 256;

/// What a node installed for Hosted Publications.
pub struct Installed {
    /// The host adapter, present only when the node hosts publications.
    pub provider: Option<Arc<ServiceProvider>>,
    /// The host's placement store, for inspection and replica protection.
    pub store: Option<Arc<Store>>,
}

/// Everything Hosted Publications composition needs from owner opening.
pub struct Inputs<'a> {
    /// Directory holding the host's `placements` and `journal`.
    pub dir: &'a Path,
    /// The node identity.
    pub local: IdentityId,
    /// The node Ledger, which issues release credits once per removal.
    pub account: Arc<Account>,
    /// Peer policy, which chooses release amounts.
    pub policy: &'a Policy,
    /// The pinned Hosted Publications catalogue.
    pub catalogue: &'a Catalogue,
    /// Placements this node stored elsewhere, the publisher's own record (refuses everything until the client catalog exists).
    pub requester: Arc<dyn Placements>,
    /// Value bounds of every hosted result.
    pub budget: Budget,
}

/// Open, recover and register Hosted Publications. `section` selects the host; the client is always registered.
/// `release_grant` is a Coordinate grant over the node Ledger, used only by a host to issue release credits.
/// # Errors
/// A message naming the stage when a store, recovery, terms or registration fails; nothing is published.
pub fn install(
    section: Option<&Section>,
    inputs: Inputs<'_>,
    release_grant: ledger::authority::Grant,
    registry: &services::registry::Registry,
    context: &services::contract::Context<'_>,
) -> Result<Installed, String> {
    tracing::trace!("Installing the Hosted Publications family");
    let failed = |stage: &str| format!("Hosted Publications {stage} failed");
    let terms_section = section
        .cloned()
        .unwrap_or_else(|| Section::defaults(Family::Hosted));
    let offering = terms_section
        .offering(inputs.local)
        .map_err(|_| failed("terms"))?;
    let definition = inputs
        .catalogue
        .definition(&offering)
        .map_err(|_| failed("definition"))?;
    let (provider, store) = match section {
        None => (None, None),
        Some(section) => {
            let (provider, store) = open_host(section, &offering, &inputs, release_grant)?;
            (Some(provider), Some(store))
        }
    };
    let placements: Arc<dyn Placements> = Arc::new(Routed {
        local: inputs.local,
        provider: store.clone().map(StorePlacements),
        requester: inputs.requester.clone(),
    });
    let client = Arc::new(
        Client::new(definition, inputs.catalogue, placements, inputs.budget)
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
    Ok(Installed { provider, store })
}

impl Installed {
    /// Resume unfinished host operations through the Services coordinator; nothing to do without a host.
    /// # Errors
    /// A message naming the stage when recovery fails; startup must stop.
    pub fn resume(
        &self,
        coordinator: &Runtime,
        context: &services::contract::Context<'_>,
    ) -> Result<(), String> {
        tracing::trace!("Resuming unfinished hosted publication operations");
        let Some(provider) = &self.provider else {
            return Ok(());
        };
        recovery::resume(coordinator, context, provider.as_ref())
            .map(|_| ())
            .map_err(|_| "Hosted Publications recovery failed".to_string())
    }
}

// Open the host's durable state, build the engine, recover the participant and build the adapter.
fn open_host(
    section: &Section,
    offering: &crate::modules::board::offering::Offering,
    inputs: &Inputs<'_>,
    release_grant: ledger::authority::Grant,
) -> Result<(Arc<ServiceProvider>, Arc<Store>), String> {
    tracing::trace!("Opening the hosted publication host");
    let failed = |stage: &str| format!("Hosted Publications {stage} failed");
    let capacity = |name: &str| section.capacity(name).ok_or_else(|| failed("capacity"));
    let store = Arc::new(
        Store::open(
            &inputs.dir.join("placements"),
            Limits {
                placements: count(capacity("placements")?)?,
                content_bytes: capacity("contentBytes")?,
            },
        )
        .map_err(|_| failed("placement store"))?,
    );
    let terms = Terms::parse(offering, inputs.local).map_err(|_| failed("terms"))?;
    let per_publisher = count(capacity("perPublisher")?)?;
    let credit = inputs.policy.credit.clone();
    let engine = Engine::new(
        terms,
        store.clone(),
        Arc::new(SystemClock),
        Arc::new(SystemRandom),
        // A publisher's active placements are bounded per publisher; the recipient bound does not apply to publications.
        Arc::new(FixedLimits {
            per_sender: per_publisher,
            per_recipient: per_publisher,
        }),
    )
    .with_release_policy(Arc::new(move |payments: u64, minimum: u64| {
        credit.release(payments, minimum)
    }))
    .with_release_issuer(Arc::new(LedgerIssuer::new(
        inputs.account.clone(),
        release_grant,
        RELEASE_TIMEOUT,
    )));
    let participant = Arc::new(Participant::new(
        Arc::new(engine),
        Journal::open(&inputs.dir.join("journal"), JOURNAL_ENTRIES)
            .map_err(|_| failed("journal"))?,
        Arc::new(SystemRandom),
    ));
    participant
        .recover(&DeferToServices)
        .map_err(|_| failed("participant recovery"))?;
    let provider = ServiceProvider::new(participant, inputs.budget, inputs.budget.bytes)
        .map_err(|_| failed("host"))?;
    Ok((Arc::new(provider), store))
}

// A configured count as a platform size.
fn count(value: u64) -> Result<usize, String> {
    tracing::trace!("Converting a hosted capacity count");
    usize::try_from(value).map_err(|_| "Hosted Publications capacity is too large".to_string())
}

// Content sizes by role: this node's own placements come from its store, anything stored elsewhere from the publisher's
// record, so neither role can price from the other's state.
struct Routed {
    local: IdentityId,
    provider: Option<StorePlacements>,
    requester: Arc<dyn Placements>,
}

impl Placements for Routed {
    // Route by the provider the quote names.
    fn content_size(
        &self,
        key: OperationKey,
        provider: IdentityId,
        placement: PlacementId,
    ) -> Result<u64, services::Error> {
        tracing::trace!("Routing a hosted content size by provider role");
        match &self.provider {
            Some(own) if provider == self.local => own.content_size(key, provider, placement),
            _ => self.requester.content_size(key, provider, placement),
        }
    }
}

/// A publisher record that knows no placements, so every size lookup is refused (`Denied`) and nothing is priced from a
/// guess. It stands in until the client catalog records placements.
pub struct NoPlacements;

impl Placements for NoPlacements {
    // Nothing is known.
    fn content_size(
        &self,
        _: OperationKey,
        _: IdentityId,
        _: PlacementId,
    ) -> Result<u64, services::Error> {
        tracing::trace!("Refusing an unknown hosted content size");
        Err(services::Error::Denied)
    }
}
