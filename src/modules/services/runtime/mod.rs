//! Durable local invocation coordinator for work and evidence checks over explicit module contracts.
use super::{
    Error,
    accounting::Accounting,
    authority::{Action, Authority},
    codec,
    contract::{Context, Limits, OperationKey},
    journal::Journal,
    operation::{self, Operation},
    persistence::Persistence,
    quote::Accepted,
    registry::{Registered, Registry},
    value::{Budget, Value},
};
use crate::modules::{identity::api::IdentityId, ledger::terms::Terms};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

pub use super::operation::Phase;

/// Finite local runtime ownership and authority, supplied by composition.
pub struct Config {
    /// Identity whose journal and Ledger participant are coordinated.
    pub local: IdentityId,
    /// Services authority domain, independent of Ledger grants.
    pub authority: Arc<Authority>,
    /// Positive finite runtime capacities.
    pub limits: Limits,
}
/// Explicit immutable payment binding; third-party fees count inside the accepted spending ceiling.
#[derive(Clone, Copy, Default)]
pub struct Payment {
    /// Fresh third-party transfer identity, absent for two-party/internal work.
    pub transfer: Option<[u8; 16]>,
    /// Exact agreed issuer fee, absent outside third-party work.
    pub fee: Option<u64>,
}
/// Immutable coordinator decision; it does not assert remote receipt or payment success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Deliver the exact already prepared successful local effects.
    Commit,
    /// Release uncommitted local resources without charging.
    Abort,
}
/// Complete original-provider result event, authenticated and assembled by the peer adapter.
pub struct RemoteResult {
    /// Complete typed logical output after peer decoding and explicit stream success/end.
    pub output: Value,
    /// Complete immutable original result bytes, independent of client session lifetime.
    pub bytes: super::handler::Blob,
    /// Exact reported final price, independently recalculated by Services.
    pub price: u64,
}
struct State {
    records: BTreeMap<OperationKey, Operation>,
    pins: BTreeMap<OperationKey, Registered>,
    /// Keys whose finished records were released with the phase they ended in, oldest first and bounded by the operations
    /// limit.
    retired: std::collections::VecDeque<(OperationKey, Phase)>,
    /// The canonical encoding of `records` and `retired`, kept so checks and saves do not encode a large image again.
    image: Vec<u8>,
}
impl State {
    // The phase a released key ended in, if it was released and is still remembered.
    fn retired_phase(&self, key: OperationKey) -> Option<Phase> {
        self.retired
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, phase)| *phase)
    }
}
/// Single-writer recoverable coordinator over a real accounting participant and installed family ports.
pub struct Coordinator<P: Persistence> {
    domain: Arc<()>,
    config: Config,
    journal: Journal<P>,
    accounting: Arc<dyn Accounting>,
    registry: Arc<Registry>,
    state: Mutex<State>,
}
impl<P: Persistence> Coordinator<P> {
    /// Read the configured local owner without granting operation, payload or accounting access.
    pub fn local_identity(&self) -> IdentityId {
        tracing::trace!("Reading Services coordinator local owner");
        self.config.local
    }

    /// Initialize absent state explicitly or reopen only complete versioned records and retained implementations.
    /// # Errors
    /// Missing/corrupt/foreign state, unsupported recovery implementations, authority and storage failures gate startup.
    pub fn open(
        config: Config,
        context: &Context<'_>,
        store: P,
        accounting: Arc<dyn Accounting>,
        registry: Arc<Registry>,
        initialize: bool,
    ) -> Result<Self, Error> {
        tracing::trace!("Opening durable Services invocation coordinator");
        config.limits.validate()?;
        if !registry.belongs_to(config.local, &config.authority) {
            return Err(Error::Denied);
        }
        let initial = operation::encode(&BTreeMap::new(), &Default::default(), config.limits)?;
        let journal = Journal::open(
            context,
            config.local,
            config.authority.clone(),
            config.limits,
            store,
            initialize.then_some(initial.clone()),
        )?;
        let bytes = if initialize {
            initial
        } else {
            journal.read(context, Action::Recover)?
        };
        let operation::Image { records, retired } =
            operation::decode(&bytes, config.local, config.limits)?;
        let mut pins = BTreeMap::new();
        for (key, op) in &records {
            if op.terms.requester != config.local && op.terms.provider != config.local {
                return Err(Error::Denied);
            }
            let pin = registry.recover(context, &op.service, op.version)?;
            if op.terms.provider == config.local {
                pin.provider().map_err(|_| Error::Unavailable)?;
            }
            let definition = if op.check.is_some() {
                op.check_invocation(config.limits, context.deadline)?
                    .definition
            } else {
                op.invocation(config.limits)?.definition
            };
            if !pin.requester().definition().same_contract(&definition) {
                return Err(Error::Unsupported);
            }
            let budget = Budget {
                depth: 31,
                nodes: config.limits.nodes,
                bytes: config.limits.state_bytes,
            };
            if op.check.is_some() {
                let rules = pin.requester().checks().ok_or(Error::Unsupported)?;
                rules.shape(&op.metadata)?;
                if let Some(input) = &op.input
                    && input != &op.metadata
                {
                    return Err(Error::Invalid);
                }
                if let Some(c) = &op.completion {
                    rules.evidence(&op.metadata, &c.output)?;
                }
            } else {
                if let Some(input) = &op.input {
                    crate::modules::services::validation::complete(
                        input,
                        &definition.document.value()["input"],
                        budget,
                        pin.requester(),
                    )?;
                }
                let template = if op.terms.provider == config.local && op.completion.is_some() {
                    let provider = pin.provider()?;
                    let invocation = op.invocation(config.limits)?;
                    let input = op.input.as_ref().ok_or(Error::Invalid)?;
                    if provider.requires_finalization(&invocation, input) {
                        provider.validate_template(
                            &invocation,
                            input,
                            op.completion.as_ref().ok_or(Error::Invalid)?,
                        )?;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if op.finalized.is_some()
                    != (template && matches!(op.phase, Phase::Commit | Phase::Committed))
                {
                    return Err(Error::Invalid);
                }
                let output = if template {
                    op.finalized.as_ref()
                } else {
                    op.completion.as_ref()
                };
                if let Some(c) = output {
                    crate::modules::services::validation::complete(
                        &c.output,
                        &definition.document.value()["output"],
                        budget,
                        pin.requester(),
                    )?;
                }
            }
            pins.insert(*key, pin);
        }
        // The canonical re-encoding, not the stored bytes: a non-canonical image then fails every check instead of passing.
        let image = operation::encode(&records, &retired, config.limits)?;
        Ok(Self {
            domain: Arc::new(()),
            config,
            journal,
            accounting,
            registry,
            state: Mutex::new(State {
                records,
                pins,
                retired,
                image,
            }),
        })
    }
    // Reject poisoned, uncertain or divergent images before effects, and recheck caller authority under serialization.
    fn check(&self, context: &Context<'_>, action: Action, state: &State) -> Result<(), Error> {
        context.check(&self.config.authority, self.config.local, action, 0)?;
        if !self.journal.matches(context, action, &state.image)? {
            return Err(Error::Unknown);
        }
        Ok(())
    }
    // Publish a new complete in-memory record set only after authoritative synchronized journal acknowledgement.
    fn save(&self, context: &Context<'_>, state: &mut State, op: Operation) -> Result<(), Error> {
        let mut records = state.records.clone();
        records.insert(op.key, op);
        let retired = state.retired.clone();
        self.store(context, state, records, retired)
    }
    // Replace the durable image with these records and retired keys, publishing them in memory only after the journal
    // acknowledges the write.
    fn store(
        &self,
        context: &Context<'_>,
        state: &mut State,
        records: BTreeMap<OperationKey, Operation>,
        retired: std::collections::VecDeque<(OperationKey, Phase)>,
    ) -> Result<(), Error> {
        let bytes = operation::encode(&records, &retired, self.config.limits)?;
        self.journal.replace(context, &state.image, bytes.clone())?;
        state.records = records;
        state.retired = retired;
        state.image = bytes;
        Ok(())
    }
}

mod admission;
mod checks;
mod compaction;
mod execution;
mod inspection;
mod payment;
mod recovery;
mod settlement;

mod replay;
