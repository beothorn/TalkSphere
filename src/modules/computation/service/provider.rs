//! The Services provider adapter for Computation: admission, exactly-once execution and the staged completion record.
//!
//! Callers: node composition (registration with the Services registry) and the coordinator. Running requester-supplied
//! code is the riskiest service a node offers, so assessment refuses, before acceptance and without a charge, any input the
//! offering or this node cannot run and any requester the operator does not trust; at most `per_identity` computations run
//! for one requester and `node_wide` on the node. Execution journals `Started` before the worker starts, runs it exactly
//! once through the [`Executor`] and stages the completion record; a worker that fails is an uncharged service failure.
//! After a crash an attempt that started without a record is never run again: it is aborted without a charge (CO-09).
//! There is no remote check: the requester checks by re-executing locally.
use super::journal::{Entry, Journal};
use crate::modules::{
    board::offering::{Direction, Offering},
    computation::{
        completion::Completion as Record,
        input::Input,
        runtime::{self, launcher::Executor, worker::Request},
        terms::Terms,
    },
    cryptography::primitives::hash,
    identity::api::IdentityId,
    messaging::ports::Entropy,
    services::{
        self, Error,
        checks::Invocation as CheckInvocation,
        contract::OperationKey,
        handler::{Assessment, Blob, Completion, Invocation, Peer, Status},
        value::{Budget, Value},
    },
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};

/// Whether an identity is trusted enough to run code here; composition decides from local trust and `minimumTrust`.
pub type Trusted = Arc<dyn Fn(IdentityId) -> bool + Send + Sync>;

/// Who may run computations, how many at once and with what local resources.
#[derive(Clone)]
pub struct Admission {
    /// The trust decision.
    pub trusted: Trusted,
    /// Running computations allowed for one requester.
    pub per_identity: usize,
    /// Running computations allowed on the node.
    pub node_wide: usize,
    /// Largest source this node accepts, in bytes, whatever the offering says.
    pub source_bytes: u64,
    /// Address-space limit of one worker, in bytes.
    pub memory_bytes: u64,
}

/// The installed provider adapter for one provider identity.
pub struct ComputationProvider {
    identity: IdentityId,
    executor: Arc<dyn Executor>,
    journal: Journal,
    entropy: Arc<dyn Entropy>,
    admission: Admission,
    budget: Budget,
    maximum_bytes: usize,
    // Running computations per requester.
    running: Mutex<BTreeMap<IdentityId, usize>>,
}

impl ComputationProvider {
    /// Bind the provider identity, the worker executor, the durable journal and the admission policy to the value bounds
    /// Services uses for results (`budget`, and `maximum_bytes` for one encoded completion record).
    /// # Errors
    /// `Invalid` for a zero bound or capacity.
    pub fn new(
        identity: IdentityId,
        executor: Arc<dyn Executor>,
        journal: Journal,
        entropy: Arc<dyn Entropy>,
        admission: Admission,
        budget: Budget,
        maximum_bytes: usize,
    ) -> Result<Self, Error> {
        tracing::trace!("Binding the Computation provider adapter");
        let zero =
            budget.depth == 0 || budget.nodes == 0 || budget.bytes == 0 || maximum_bytes == 0;
        if zero
            || admission.per_identity == 0
            || admission.node_wide == 0
            || admission.memory_bytes == 0
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            identity,
            executor,
            journal,
            entropy,
            admission,
            budget,
            maximum_bytes,
            running: Mutex::new(BTreeMap::new()),
        })
    }

    /// Fail every attempt that started before a restart without recording a completion, returning how many: the source
    /// is never run again and nothing is charged. Run once at startup, before the coordinator resumes.
    /// # Errors
    /// `Storage` when an entry cannot be written.
    pub fn recover(&self) -> Result<usize, Error> {
        tracing::trace!("Failing Computation attempts interrupted by a restart");
        let interrupted = self.journal.started();
        for key in &interrupted {
            tracing::warn!(
                "A computation was interrupted by a restart; it fails without a charge and is not run again"
            );
            self.journal
                .put(*key, Entry::Aborted)
                .map_err(Error::from)?;
        }
        Ok(interrupted.len())
    }

    // The input judged against the offering and this node: validated, advertised, installed and within the local bound.
    fn admit_input(&self, offering: &Offering, input: &Value) -> Result<(Terms, Input), Error> {
        let terms = Terms::parse(offering, self.identity).map_err(Error::from)?;
        let input = Input::parse(input).map_err(Error::from)?;
        input
            .check(&terms, &runtime::installed(), self.admission.source_bytes)
            .map_err(Error::from)?;
        Ok((terms, input))
    }

    // Whether another computation of `requester` may run now: it is trusted and both capacities have room. An untrusted
    // requester is refused as a resource limit, which says nothing more about why.
    fn room_for(&self, requester: IdentityId) -> Result<(), Error> {
        if !(self.admission.trusted)(requester) {
            tracing::debug!(
                "A computation request from an identity below the trust threshold was refused"
            );
            return Err(Error::Limit);
        }
        let running = self.running();
        let total: usize = running.values().sum();
        if total >= self.admission.node_wide
            || running.get(&requester).copied().unwrap_or(0) >= self.admission.per_identity
        {
            return Err(Error::Limit);
        }
        Ok(())
    }

    // Take one running slot for `requester`, released when the guard drops.
    fn slot(&self, requester: IdentityId) -> Result<Slot<'_>, Error> {
        self.room_for(requester)?;
        *self.running().entry(requester).or_default() += 1;
        Ok(Slot {
            provider: self,
            requester,
        })
    }

    fn running(&self) -> MutexGuard<'_, BTreeMap<IdentityId, usize>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    // The staged Services completion of an encoded record.
    fn completion_of(&self, record: &[u8]) -> Result<Completion, Error> {
        let output = services::codec::decode(record, self.budget, self.maximum_bytes)?;
        let price = services::fields::Fields::new(&output)?.u64("price")?;
        Ok(Completion {
            output,
            result: Blob::new(record.to_vec(), self.maximum_bytes)?,
            price,
            effect: Blob::new(digest(record)?.to_vec(), 32)?,
        })
    }

    // Run the accepted input once and stage its record; the journal says `Started` before the worker starts.
    fn run(&self, key: OperationKey, terms: &Terms, input: &Input) -> Result<Completion, Error> {
        self.journal.put(key, Entry::Started).map_err(Error::from)?;
        tracing::debug!(
            limit_ms = input.limit_ms,
            source_bytes = input.source.len(),
            "Starting a computation"
        );
        let request = Request::new(
            &input.source,
            terms.maximum_result_bytes,
            self.admission.memory_bytes,
            input.limit_ms,
        );
        let observation = self.executor.run(&request, input.limit_ms);
        let record = match Record::from_observation(terms, input, &observation) {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!(
                    "The computation worker failed; the invocation fails without a charge"
                );
                self.journal
                    .replace(key, &Entry::Started, Entry::Aborted)
                    .map_err(Error::from)?;
                return Err(Error::from(error));
            }
        };
        tracing::debug!(
            billed_ms = record.billed_ms,
            price = record.price,
            "A computation completed"
        );
        let bytes = services::codec::encode(&record.value(), self.budget, self.maximum_bytes)?;
        let mut token = [0u8; 32];
        self.entropy
            .fill(&mut token)
            .map_err(|_| Error::Unavailable)?;
        let staged = Entry::Prepared {
            record: bytes.clone(),
            token,
        };
        // The coordinator may have aborted the attempt while it ran; an aborted attempt is never charged.
        if !self
            .journal
            .replace(key, &Entry::Started, staged)
            .map_err(Error::from)?
        {
            return Err(Error::Conflict);
        }
        self.completion_of(&bytes)
    }
}

// A running computation's claim on capacity.
struct Slot<'a> {
    provider: &'a ComputationProvider,
    requester: IdentityId,
}

impl Drop for Slot<'_> {
    // Give the slot back, forgetting requesters with nothing running.
    fn drop(&mut self) {
        let mut running = self.provider.running();
        if let Some(count) = running.get_mut(&self.requester) {
            *count -= 1;
            if *count == 0 {
                running.remove(&self.requester);
            }
        }
    }
}

// The SHA-256 of a record: the staged effect a commit token is bound to.
fn digest(record: &[u8]) -> Result<[u8; 32], Error> {
    hash::sha256(record, record.len()).map_err(|_| Error::Limit)
}

// The token bytes of a participant token blob.
fn token(blob: &Blob) -> Result<[u8; 32], Error> {
    blob.bytes().try_into().map_err(|_| Error::Invalid)
}

impl services::handler::Provider for ComputationProvider {
    // Refuse before acceptance anything this node will not run: a foreign or wanted offering, an input the offering or this
    // node cannot run, an untrusted requester, or no capacity.
    fn assess(&self, peer: Peer, offering: &Offering, input: &Value) -> Result<Assessment, Error> {
        tracing::trace!("Assessing a Computation request");
        if peer.local != self.identity
            || peer.remote != peer.key.requester
            || offering.direction != Direction::Provided
        {
            return Err(Error::Denied);
        }
        self.admit_input(offering, input)?;
        self.room_for(peer.remote)?;
        let input_bytes = u64::try_from(input.byte_len(self.budget)?).map_err(|_| Error::Limit)?;
        Ok(Assessment {
            metadata: input.clone(),
            factors: Value::Object(vec![]),
            input_bytes,
            pin: None,
        })
    }

    // Run an accepted computation exactly once. A recorded completion is returned as it is; an attempt that started without
    // one is unknown and never started again. Trust and capacity are checked again, uncharged, before the worker starts.
    fn execute(&self, invocation: &Invocation, input: &Value) -> Result<Completion, Error> {
        tracing::trace!("Executing an accepted computation");
        let key = invocation.key;
        match self.journal.get(key) {
            Some(Entry::Prepared { record, .. } | Entry::Committed { record }) => {
                return self.completion_of(&record);
            }
            Some(Entry::Started) => return Err(Error::Unknown),
            Some(Entry::Aborted) => return Err(Error::Conflict),
            None => {}
        }
        let (terms, input) = self.admit_input(&invocation.offering, input)?;
        let _slot = self.slot(invocation.requester)?;
        self.run(key, &terms, &input)
    }

    // The staged or committed record; an attempt without one has no reliable completion.
    fn completion(&self, key: OperationKey) -> Result<Completion, Error> {
        tracing::trace!("Recovering a staged Computation completion");
        match self.journal.get(key) {
            Some(Entry::Prepared { record, .. } | Entry::Committed { record }) => {
                self.completion_of(&record)
            }
            _ => Err(Error::Unknown),
        }
    }

    // The record is already durably staged; confirm the effect is exactly it and return its token.
    fn prepare(&self, key: OperationKey, effect: &Blob) -> Result<Blob, Error> {
        tracing::trace!("Preparing a staged Computation record");
        match self.journal.get(key) {
            Some(Entry::Prepared { record, token }) => {
                if digest(&record)?.as_slice() != effect.bytes() {
                    return Err(Error::Conflict);
                }
                Blob::new(token.to_vec(), 32)
            }
            _ => Err(Error::Denied),
        }
    }

    // A result must be exactly the staged record.
    fn validate_local_result(
        &self,
        invocation: &Invocation,
        _input: &Value,
        result: &Completion,
    ) -> Result<bool, Error> {
        tracing::trace!("Validating a Computation result against the staged record");
        let original = self.completion(invocation.key)?;
        if original.output != result.output
            || original.result != result.result
            || original.price != result.price
            || original.effect != result.effect
        {
            return Err(Error::Conflict);
        }
        Ok(true)
    }

    // Commit once; a lost reply is then answered from the journaled record.
    fn commit(&self, key: OperationKey, token_blob: &Blob) -> Result<(), Error> {
        tracing::trace!("Committing a computation");
        match self.journal.get(key) {
            None | Some(Entry::Started) => Err(Error::Denied),
            Some(Entry::Aborted) => Err(Error::Conflict),
            Some(Entry::Committed { .. }) => Ok(()),
            Some(Entry::Prepared {
                token: expected, ..
            }) if expected != token(token_blob)? => Err(Error::Denied),
            Some(Entry::Prepared { record, .. }) => self
                .journal
                .put(key, Entry::Committed { record })
                .map_err(Error::from),
        }
    }

    // Release an attempt the coordinator aborted, including one that started without a record; aborting an absent or
    // aborted attempt changes nothing.
    fn abort(&self, key: OperationKey, token_blob: Option<&Blob>) -> Result<(), Error> {
        tracing::trace!("Aborting a computation");
        match self.journal.get(key) {
            None | Some(Entry::Aborted) => Ok(()),
            Some(Entry::Committed { .. }) => Err(Error::Conflict),
            Some(Entry::Prepared {
                token: expected, ..
            }) if token_blob
                .map(token)
                .transpose()?
                .is_some_and(|given| given != expected) =>
            {
                Err(Error::Denied)
            }
            Some(Entry::Prepared { .. } | Entry::Started) => {
                self.journal.put(key, Entry::Aborted).map_err(Error::from)
            }
        }
    }

    // The durable state; an attempt that started without a record has nothing prepared.
    fn status(&self, key: OperationKey) -> Result<Status, Error> {
        tracing::trace!("Reading a Computation operation status");
        Ok(match self.journal.get(key) {
            None | Some(Entry::Started) => Status::Absent,
            Some(Entry::Prepared { token, .. }) => Status::Prepared(Blob::new(token.to_vec(), 32)?),
            Some(Entry::Committed { .. }) => Status::Committed,
            Some(Entry::Aborted) => Status::Aborted,
        })
    }

    // The Computation check is the requester's own re-execution: there is no remote evidence.
    fn evidence(&self, _invocation: &CheckInvocation, _input: &Value) -> Result<Value, Error> {
        tracing::trace!("Refusing remote evidence for the local Computation check");
        Err(Error::Unsupported)
    }
}
