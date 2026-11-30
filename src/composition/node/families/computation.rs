//! Computation in a node: the provider when `node.json` configures it, and the requester client on every node.
//!
//! Callers: owner opening, in the same order as the other families: open the journal, fail attempts interrupted by a
//! restart, register provider and client, and resume unfinished operations ([`Installed::resume`]) after the Services
//! coordinator opens and before the Board publishes the offering. Each computation runs in a worker process started from
//! this executable (`talksphere compute-worker`) in an owner-only directory under `computation/work`. Dependencies: the
//! Computation module's public contracts (CR2SE e8efdd6) and the trust decision supplied by owner opening.
use super::config::{Family, Section};
use crate::{
    composition::messaging::SystemRandom,
    modules::{
        computation::{
            runtime::launcher::Worker,
            service::{
                client::Client,
                journal::Journal,
                provider::{Admission, ComputationProvider, Trusted},
                recovery,
            },
            standard::Catalogue,
            terms::Terms,
        },
        identity::api::IdentityId,
        services::{self, value::Budget},
    },
};
use std::{ffi::OsString, path::Path, sync::Arc};

/// Retained journal entries of finished computations; a record is answered once on its original stream.
const JOURNAL_ENTRIES: usize = 64;
/// The hidden command that runs one evaluation.
pub const WORKER_COMMAND: &str = "compute-worker";

/// What a node installed for Computation.
pub struct Installed {
    /// The provider adapter, present only when the node offers computation.
    pub provider: Option<Arc<ComputationProvider>>,
}

/// Everything Computation composition needs from owner opening.
pub struct Inputs<'a> {
    /// Directory holding the provider's `journal` and `work` directories.
    pub dir: &'a Path,
    /// The node identity.
    pub local: IdentityId,
    /// The pinned Computation catalogue.
    pub catalogue: &'a Catalogue,
    /// Value bounds of every input and record.
    pub budget: Budget,
    /// Whether a requester's local trust reaches the section's `minimumTrust`.
    pub trusted: Trusted,
    /// The program a worker runs, normally this executable.
    pub program: &'a Path,
}

/// Open, recover and register Computation. `section` selects the provider; the client is always registered.
/// # Errors
/// A message naming the stage when the journal, recovery, terms or registration fails; nothing is published.
pub fn install(
    section: Option<&Section>,
    inputs: Inputs<'_>,
    registry: &services::registry::Registry,
    context: &services::contract::Context<'_>,
) -> Result<Installed, String> {
    tracing::trace!("Installing the Computation family");
    let failed = |stage: &str| format!("Computation {stage} failed");
    let terms_section = section
        .cloned()
        .unwrap_or_else(|| Section::defaults(Family::Computation));
    let offering = terms_section
        .offering(inputs.local)
        .map_err(|_| failed("terms"))?;
    let definition = inputs
        .catalogue
        .definition(&offering)
        .map_err(|_| failed("definition"))?;
    let client = Arc::new(
        Client::new(definition, inputs.catalogue, inputs.budget).map_err(|_| failed("client"))?,
    );
    let provider = match section {
        None => None,
        Some(section) => Some(open_provider(section, &offering, &inputs)?),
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
    Ok(Installed { provider })
}

impl Installed {
    /// Resume unfinished computations through the Services coordinator; nothing to do without a provider.
    /// # Errors
    /// A message when recovery fails; startup must stop.
    pub fn resume(
        &self,
        coordinator: &super::super::owners::Runtime,
        context: &services::contract::Context<'_>,
    ) -> Result<(), String> {
        tracing::trace!("Resuming unfinished computations");
        let Some(provider) = &self.provider else {
            return Ok(());
        };
        recovery::resume(coordinator, context, provider.as_ref())
            .map(|_| ())
            .map_err(|_| "Computation recovery failed".to_string())
    }
}

// Open the provider's journal and worker directory, fail interrupted attempts and build the adapter.
fn open_provider(
    section: &Section,
    offering: &crate::modules::board::offering::Offering,
    inputs: &Inputs<'_>,
) -> Result<Arc<ComputationProvider>, String> {
    tracing::trace!("Opening the Computation provider");
    let failed = |stage: &str| format!("Computation {stage} failed");
    let terms = Terms::parse(offering, inputs.local).map_err(|_| failed("terms"))?;
    let capacity = |name: &str| {
        section
            .capacity(name)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| failed("capacity"))
    };
    let work = inputs.dir.join("work");
    private_dir(&work).map_err(|_| failed("work directory"))?;
    let journal = Journal::open(&inputs.dir.join("journal"), JOURNAL_ENTRIES)
        .map_err(|_| failed("journal"))?;
    let worker = Worker {
        program: inputs.program.to_path_buf(),
        arguments: vec![OsString::from(WORKER_COMMAND)],
        directory: work,
    };
    let admission = Admission {
        trusted: inputs.trusted.clone(),
        per_identity: capacity("perIdentity")?,
        node_wide: capacity("running")?,
        source_bytes: terms.maximum_source_bytes,
        memory_bytes: section
            .capacity("memoryBytes")
            .ok_or_else(|| failed("capacity"))?,
    };
    let provider = ComputationProvider::new(
        inputs.local,
        Arc::new(worker),
        journal,
        Arc::new(SystemRandom),
        admission,
        inputs.budget,
        inputs.budget.bytes,
    )
    .map_err(|_| failed("provider"))?;
    provider.recover().map_err(|_| failed("recovery"))?;
    Ok(Arc::new(provider))
}

// Create `path` (and its parents) readable only by this user, so no other account can plant files where workers run.
fn private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}
