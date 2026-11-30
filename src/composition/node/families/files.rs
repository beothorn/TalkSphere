//! Public File Sharing in a node: the host when `node.json` configures it, and the requester client on every node.
//!
//! Callers: owner opening, in the same order as the other families: open the share store, catalog and journal, build the
//! engine, recover the participant deferring to Services, register provider and client, and resume unfinished operations
//! ([`Installed::resume`]) after the Services coordinator opens and before the Board publishes the offering. Dependencies: the
//! File Sharing module's public contracts (CR2SE cbe4e31), the node identity authority and the downloader's piece store, whose
//! verified manifests price this node's own downloads. The host's files live under `files/` in the node root.
use super::config::{Family, Section};
use crate::{
    composition::{
        messaging::{SystemClock, SystemRandom},
        node::owners::Runtime,
    },
    modules::{
        discovery::codec::ShareId,
        file_sharing::{
            download::Pieces,
            host::{Catalog, Engine, Store, store},
            manifest::{Limits as ManifestLimits, Manifest},
            service::{
                client::{Client, Manifests},
                journal::Journal,
                participant::Participant,
                provider::{ServiceProvider, regenerate},
                recovery,
            },
            standard::Catalogue,
            terms::Terms,
        },
        identity::api::IdentityId,
        messaging::ports::Signer,
        services::{self, value::Budget},
    },
};
use std::{path::Path, sync::Arc};

/// Retained journal entries of finished File Sharing operations. A committed read is answered once on its original stream
/// and generic invocations have no replay, so only a few are kept; each may hold a 4 MiB result.
const JOURNAL_ENTRIES: usize = 16;
/// Lifetime of the host's signed share records, in seconds (one week), within the offering's maximum.
const RECORD_LIFETIME_SECONDS: u64 = 604_800;

/// What a node installed for File Sharing.
pub struct Installed {
    /// The provider adapter, present only when the node hosts shares.
    pub provider: Option<Arc<ServiceProvider>>,
    /// The host engine, for local sharing, withdrawal and records.
    pub engine: Option<Arc<Engine>>,
}

/// Everything File Sharing composition needs from owner opening.
pub struct Inputs<'a> {
    /// Directory holding the host's `shares`, `records` and `journal`.
    pub dir: &'a Path,
    /// The node identity.
    pub local: IdentityId,
    /// Signs the host's share records.
    pub signer: Arc<dyn Signer>,
    /// The pinned File Sharing catalogue.
    pub catalogue: &'a Catalogue,
    /// The downloader's verified manifests and pieces.
    pub pieces: Arc<Pieces>,
    /// Value bounds of every result.
    pub budget: Budget,
    /// How many downloads each requester may have in progress at this host.
    pub download_limit: crate::modules::file_sharing::service::provider::DownloadLimit,
}

/// Open, recover and register File Sharing. `section` selects the host; the client is always registered.
/// # Errors
/// A message naming the stage when a store, recovery, terms or registration fails; nothing is published.
pub fn install(
    section: Option<&Section>,
    inputs: Inputs<'_>,
    registry: &services::registry::Registry,
    context: &services::contract::Context<'_>,
) -> Result<Installed, String> {
    tracing::trace!("Installing the Public File Sharing family");
    let failed = |stage: &str| format!("File Sharing {stage} failed");
    let terms_section = section
        .cloned()
        .unwrap_or_else(|| Section::defaults(Family::Files));
    // Version 1 and version 2 are separate offerings; one engine and participant serve both.
    let offerings = terms_section
        .offerings(inputs.local)
        .map_err(|_| failed("terms"))?;
    let (engine, participant) = match section {
        None => (None, None),
        Some(section) => {
            let (engine, participant) = open_host(section, &offerings[0], &inputs)?;
            (Some(engine), Some(participant))
        }
    };
    let manifests: Arc<dyn Manifests> = Arc::new(Routed {
        host: engine.clone(),
        pieces: inputs.pieces.clone(),
    });
    let mut providers = Vec::new();
    for offering in &offerings {
        let definition = inputs
            .catalogue
            .definition(offering)
            .map_err(|_| failed("definition"))?;
        let client = Arc::new(
            Client::new(
                definition,
                inputs.catalogue,
                manifests.clone(),
                inputs.budget,
            )
            .map_err(|_| failed("client"))?,
        );
        let provider = match (&engine, &participant) {
            (Some(engine), Some(participant)) => {
                let terms = Terms::parse(offering, inputs.local).map_err(|_| failed("terms"))?;
                Some(Arc::new(
                    ServiceProvider::new(
                        engine.clone(),
                        participant.clone(),
                        inputs.budget,
                        inputs.budget.bytes,
                    )
                    .map_err(|_| failed("host"))?
                    .with_terms(terms),
                ))
            }
            _ => None,
        };
        registry
            .register(
                context,
                client,
                provider
                    .as_ref()
                    .map(|p| -> Arc<dyn services::handler::Provider> { p.clone() }),
            )
            .map_err(|_| failed("registration"))?;
        providers.extend(provider);
    }
    let provider = providers.first().cloned();
    Ok(Installed { provider, engine })
}

impl Installed {
    /// Resume unfinished host operations through the Services coordinator; nothing to do without a host.
    /// # Errors
    /// A message when recovery fails; startup must stop.
    pub fn resume(
        &self,
        coordinator: &Runtime,
        context: &services::contract::Context<'_>,
    ) -> Result<(), String> {
        tracing::trace!("Resuming unfinished File Sharing operations");
        let Some(provider) = &self.provider else {
            return Ok(());
        };
        recovery::resume(coordinator, context, provider.as_ref())
            .map(|_| ())
            .map_err(|_| "File Sharing recovery failed".to_string())
    }
}

// Open the host's durable state, build the engine and recover the participant shared by both offerings.
fn open_host(
    section: &Section,
    offering: &crate::modules::board::offering::Offering,
    inputs: &Inputs<'_>,
) -> Result<(Arc<Engine>, Arc<Participant>), String> {
    tracing::trace!("Opening the File Sharing host");
    let failed = |stage: &str| format!("File Sharing {stage} failed");
    let capacity = |name: &str| section.capacity(name).ok_or_else(|| failed("capacity"));
    let terms = Terms::parse(offering, inputs.local).map_err(|_| failed("terms"))?;
    let shares = Store::open(
        &inputs.dir.join("shares"),
        store::Limits {
            shares: usize::try_from(capacity("shares")?).map_err(|_| failed("capacity"))?,
            bytes: capacity("bytes")?,
            manifest: ManifestLimits {
                bytes: terms.maximum_manifest_bytes,
                files: terms.maximum_files,
            },
        },
    )
    .map_err(|_| failed("share store"))?;
    let catalog = Catalog::open(
        &inputs.dir.join("records"),
        RECORD_LIFETIME_SECONDS.min(terms.maximum_catalog_record_lifetime_seconds),
        &terms,
    )
    .map_err(|_| failed("catalog"))?;
    let engine = Arc::new(Engine::new(
        terms,
        shares,
        catalog,
        inputs.signer.clone(),
        Arc::new(SystemClock),
    ));
    let participant = Arc::new(Participant::new(
        Journal::open_with(&inputs.dir.join("journal"), JOURNAL_ENTRIES, &|source| {
            regenerate(&engine, inputs.budget, inputs.budget.bytes, source)
        })
        .map_err(|_| failed("journal"))?,
        Arc::new(SystemRandom),
    ));
    participant.recover();
    Ok((engine, participant))
}

// Manifests by role: the host's own shares, otherwise the downloader's. A share ID is the hash of its manifest, so either
// copy of one share is the same.
struct Routed {
    host: Option<Arc<Engine>>,
    pieces: Arc<Pieces>,
}

impl Manifests for Routed {
    fn manifest(&self, share: ShareId) -> Option<Arc<Manifest>> {
        self.host
            .as_ref()
            .and_then(|engine| engine.store().manifest(share))
            .or_else(|| Manifests::manifest(self.pieces.as_ref(), share))
    }
}
