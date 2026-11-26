//! Messaging in a node: the provider when `node.json` configures it, and the requester client on every node.
//!
//! Callers: owner opening, in the order the [Messaging handoff](../../../modules/messaging/HANDOFF.md) requires: open the
//! placement store and journal, recover the participant against Services decisions, register provider and client, and,
//! once the Services coordinator is open, resume unfinished operations ([`Installed::resume`]) before the Board publishes the
//! offering. Dependencies: the Messaging module's public contracts, the node Ledger (release credits), the node authority
//! (receipt signatures) and peer policy (release amounts). The provider's files live under `messaging/` in the node root.
use super::config::{Family, Section};
use crate::{
    composition::{
        messaging::{SystemClock, SystemRandom},
        node::{authority::NodeAuthority, owners::Account},
        policy::Policy,
    },
    modules::{
        identity::api::IdentityId,
        ledger,
        messaging::{
            ids::PlacementId,
            journal::Journal,
            participant::Participant,
            ports::FixedLimits,
            provider::Provider as Engine,
            recovery::DeferToServices,
            service::{
                client::{Client, Placements},
                placements::StorePlacements,
                provider::ServiceProvider,
                recovery,
                release::LedgerIssuer,
            },
            staging::Staging,
            standard::Catalogue,
            store::{Limits, Store},
            terms::Terms,
        },
        services::{self, contract::OperationKey, value::Budget},
    },
};
use std::{path::Path, sync::Arc, time::Duration};

/// Most simultaneous incomplete uploads a Messaging provider stages in memory.
const STAGED_UPLOADS: usize = 8;
/// Longest one release-credit issuance may wait for the Ledger.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(60);
/// Retained journal entries of finished Messaging operations.
const JOURNAL_ENTRIES: usize = 256;

/// What a node installed for Messaging.
pub struct Installed {
    /// The provider adapter, present only when the node provides Messaging.
    pub provider: Option<Arc<ServiceProvider>>,
    /// The provider's placement store, for inspection and replica protection.
    pub store: Option<Arc<Store>>,
}

/// Everything Messaging composition needs from owner opening.
pub struct Inputs<'a> {
    /// Directory holding the provider's `placements` and `journal`.
    pub dir: &'a Path,
    /// The node's identity, which signs receipts.
    pub authority: Arc<dyn NodeAuthority>,
    /// The node Ledger, which issues release credits once per removal.
    pub account: Arc<Account>,
    /// Peer policy, which chooses release amounts.
    pub policy: &'a Policy,
    /// The pinned Messaging catalogue.
    pub catalogue: &'a Catalogue,
    /// Placements this node bought elsewhere, the requester's own record (refuses everything until the client catalog exists).
    pub requester: Arc<dyn Placements>,
    /// Value bounds of every Messaging result.
    pub budget: Budget,
}

/// Open, recover and register Messaging. `section` selects the provider; the requester client is always registered.
/// `release_grant` is a Coordinate grant over the node Ledger, used only by a provider to issue release credits.
/// # Errors
/// A message naming the stage when a store, recovery, terms or registration fails; nothing is published.
pub fn install(
    section: Option<&Section>,
    inputs: Inputs<'_>,
    release_grant: ledger::authority::Grant,
    registry: &services::registry::Registry,
    context: &services::contract::Context<'_>,
) -> Result<Installed, String> {
    tracing::trace!("Installing the Messaging family");
    let failed = |stage: &str| format!("Messaging {stage} failed");
    let local = inputs.authority.identity();
    let terms_section = section
        .cloned()
        .unwrap_or_else(|| Section::defaults(Family::Messaging));
    let offering = terms_section.offering(local).map_err(|_| failed("terms"))?;
    let definition = inputs
        .catalogue
        .definition(&offering)
        .map_err(|_| failed("definition"))?;
    let (provider, store) = match section {
        None => (None, None),
        Some(section) => {
            let (provider, store) = open_provider(section, &offering, &inputs, release_grant)?;
            (Some(provider), Some(store))
        }
    };
    let placements: Arc<dyn Placements> = Arc::new(Routed {
        local,
        provider: store.clone().map(StorePlacements),
        requester: inputs.requester.clone(),
    });
    let client = Arc::new(
        Client::new(definition, inputs.catalogue, placements, inputs.budget)
            .map_err(|_| failed("requester"))?,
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
    /// Resume unfinished provider operations through the Services coordinator; nothing to do without a provider.
    /// # Errors
    /// A message naming the stage when recovery fails; startup must stop.
    pub fn resume(
        &self,
        coordinator: &crate::composition::node::owners::Runtime,
        context: &services::contract::Context<'_>,
    ) -> Result<(), String> {
        tracing::trace!("Resuming unfinished Messaging operations");
        let Some(provider) = &self.provider else {
            return Ok(());
        };
        recovery::resume(coordinator, context, provider.as_ref())
            .map(|_| ())
            .map_err(|_| "Messaging recovery failed".to_string())
    }
}

// Open the provider's durable state, recover the participant and build the adapter.
fn open_provider(
    section: &Section,
    offering: &crate::modules::board::offering::Offering,
    inputs: &Inputs<'_>,
    release_grant: ledger::authority::Grant,
) -> Result<(Arc<ServiceProvider>, Arc<Store>), String> {
    tracing::trace!("Opening the Messaging provider");
    let failed = |stage: &str| format!("Messaging {stage} failed");
    let capacity = |name: &str| section.capacity(name).ok_or_else(|| failed("capacity"));
    let payload_bytes = capacity("payloadBytes")?;
    let store = Arc::new(
        Store::open(
            &inputs.dir.join("placements"),
            Limits {
                placements: count(capacity("placements")?)?,
                payload_bytes,
            },
        )
        .map_err(|_| failed("placement store"))?,
    );
    let clock = Arc::new(SystemClock);
    let participant = Arc::new(
        Participant::new(
            store.clone(),
            Journal::open(&inputs.dir.join("journal"), JOURNAL_ENTRIES)
                .map_err(|_| failed("journal"))?,
            Arc::new(SystemRandom),
            clock.clone(),
            inputs.authority.clone(),
        )
        .with_release_issuer(Arc::new(LedgerIssuer::new(
            inputs.account.clone(),
            release_grant,
            RELEASE_TIMEOUT,
        ))),
    );
    participant
        .recover(&DeferToServices)
        .map_err(|_| failed("participant recovery"))?;
    let terms = Terms::parse(offering, inputs.authority.identity()).map_err(|_| failed("terms"))?;
    let credit = inputs.policy.credit.clone();
    let engine = Engine::new(
        terms,
        participant,
        clock,
        Staging::new(payload_bytes, STAGED_UPLOADS),
    )
    .with_release_policy(Arc::new(move |payments: u64, minimum: u64| {
        credit.release(payments, minimum)
    }))
    .with_pending_limits(Arc::new(FixedLimits {
        per_sender: count(capacity("perSender")?)?,
        per_recipient: count(capacity("perRecipient")?)?,
    }));
    let provider = ServiceProvider::new(Arc::new(engine), inputs.budget, inputs.budget.bytes)
        .map_err(|_| failed("provider"))?;
    Ok((Arc::new(provider), store))
}

// A configured count as a platform size.
fn count(value: u64) -> Result<usize, String> {
    tracing::trace!("Converting a Messaging capacity count");
    usize::try_from(value).map_err(|_| "Messaging capacity is too large".to_string())
}

// Placement sizes by role: this node's own placements come from its store, anything bought elsewhere from the requester's
// record, so neither role can price from the other's state.
struct Routed {
    local: IdentityId,
    provider: Option<StorePlacements>,
    requester: Arc<dyn Placements>,
}

impl Placements for Routed {
    // Route by the provider the quote names.
    fn payload_size(
        &self,
        key: OperationKey,
        provider: IdentityId,
        placement: PlacementId,
    ) -> Result<u64, services::Error> {
        tracing::trace!("Routing a Messaging placement size by provider role");
        match &self.provider {
            Some(own) if provider == self.local => own.payload_size(key, provider, placement),
            _ => self.requester.payload_size(key, provider, placement),
        }
    }
}

/// A requester record that knows no placements, so every size lookup is refused (`Denied`) and nothing is priced from a
/// guess. It stands in until the client catalog records placements.
pub struct NoPlacements;

impl Placements for NoPlacements {
    // Nothing is known.
    fn payload_size(
        &self,
        _: OperationKey,
        _: IdentityId,
        _: PlacementId,
    ) -> Result<u64, services::Error> {
        tracing::trace!("Refusing an unknown Messaging placement size");
        Err(services::Error::Denied)
    }
}
