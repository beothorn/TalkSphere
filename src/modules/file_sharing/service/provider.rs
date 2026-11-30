//! The Services provider adapter for Public File Sharing.
//!
//! Assessment judges a request completely before acceptance (a share not hosted is refused here, uncharged) and states the
//! exact `manifestBytes` or `downloadBytes` factor. Execution reads the verified result once and journals it; completion,
//! preparation and commitment answer only from the journal, so a recovered operation repeats exactly the charged reply. The
//! service has no remote check. Dependencies: the host engine, the participant, the codecs and Services.
use super::participant::{Participant, Status as ParticipantStatus};
use crate::modules::identity::api::IdentityId;
use crate::modules::{
    board::offering::{Direction, Offering},
    file_sharing::{
        error::Error as FileError, host::Engine, request::Request, response::Response, terms::Terms,
    },
    services::{
        self, Error,
        checks::Invocation as CheckInvocation,
        contract::OperationKey,
        handler::{Assessment, Blob, Completion, Invocation, Peer, Status},
        value::{Budget, Value},
    },
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

/// Settlement effects remembered, one per recent operation.
const DIGEST_CACHE: usize = 32;

/// How many downloads one requester may have in progress at once, decided by the host's policy (for example by trust).
pub type DownloadLimit = Arc<dyn Fn(IdentityId) -> usize + Send + Sync>;

/// The installed provider adapter. The participant must have recovered before construction.
pub struct ServiceProvider {
    engine: Arc<Engine>,
    /// The terms of the offering this adapter serves; its version decides which shares it serves and whether downloads
    /// carry proofs.
    terms: Terms,
    participant: Arc<Participant>,
    budget: Budget,
    maximum_bytes: usize,
    /// (operation, result length, SHA-256) of recent results; a staged result never changes, so its hash is reused.
    digests: Mutex<VecDeque<(OperationKey, usize, [u8; 32])>>,
    /// The most downloads each requester may have in progress.
    limit: DownloadLimit,
    /// Downloads in progress, from execution to commit or abort, by operation.
    active: Mutex<BTreeMap<OperationKey, IdentityId>>,
}

impl ServiceProvider {
    /// Bind the engine and participant to the value bounds Services uses for results.
    /// # Errors
    /// `Invalid` for a zero bound; `Unavailable` until the participant has recovered.
    pub fn new(
        engine: Arc<Engine>,
        participant: Arc<Participant>,
        budget: Budget,
        maximum_bytes: usize,
    ) -> Result<Self, Error> {
        tracing::trace!("Binding the File Sharing provider adapter");
        if budget.depth == 0 || budget.nodes == 0 || budget.bytes == 0 || maximum_bytes == 0 {
            return Err(Error::Invalid);
        }
        if !participant.is_ready() {
            return Err(Error::Unavailable);
        }
        Ok(Self {
            terms: *engine.terms(),
            engine,
            participant,
            budget,
            maximum_bytes,
            digests: Mutex::new(VecDeque::new()),
            limit: Arc::new(|_| usize::MAX),
            active: Mutex::new(BTreeMap::new()),
        })
    }

    /// Bound how many downloads each requester may have in progress. A download is up to 4 MiB of reading, hashing and
    /// journaling, so a host limits peers it does not trust to fewer at a time; a request beyond the limit is refused
    /// before acceptance with `resource_limit` and costs nothing.
    pub fn with_download_limit(mut self, limit: DownloadLimit) -> Self {
        self.limit = limit;
        self
    }

    // Downloads `requester` has in progress.
    fn in_progress(&self, requester: IdentityId) -> usize {
        self.active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .filter(|r| **r == requester)
            .count()
    }

    // Forget a finished download.
    fn finished(&self, key: OperationKey) {
        self.active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&key);
    }

    /// Serve the offering whose validated terms are `terms` instead of the engine's own, for example version 2 beside a
    /// version 1 offering sharing the same store.
    pub fn with_terms(mut self, terms: Terms) -> Self {
        self.terms = terms;
        self
    }

    // The settlement effect of a result, computed once per operation: a 4 MiB result would otherwise be hashed again at every
    // step that rebuilds its completion.
    fn effect_of(&self, key: OperationKey, result: &[u8]) -> Result<[u8; 32], Error> {
        let mut cache = self.digests.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, length, hash)) = cache.iter().find(|(k, _, _)| *k == key)
            && *length == result.len()
        {
            return Ok(*hash);
        }
        let hash = digest(result)?;
        if cache.len() >= DIGEST_CACHE {
            cache.pop_front();
        }
        cache.push_back((key, result.len(), hash));
        Ok(hash)
    }

    // Forget a remembered effect, when its result was not staged.
    fn forget_effect(&self, key: OperationKey) {
        self.digests
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|(k, _, _)| *k != key);
    }

    // The staged completion of a journaled result.
    fn completion_of(&self, key: OperationKey, result: Vec<u8>) -> Result<Completion, Error> {
        let output = services::codec::decode(&result, self.budget, self.maximum_bytes)?;
        let price = Response::parse(&output).map_err(map)?.price();
        // The settlement effect names the staged result by its hash; the Ledger and coordinator then hold 32 bytes instead
        // of a copy of up to 4 MiB of piece data.
        let effect = Blob::new(self.effect_of(key, &result)?.to_vec(), 32)?;
        let result = Blob::new(result, self.maximum_bytes)?;
        Ok(Completion {
            output,
            price,
            effect,
            result,
        })
    }

    // The journaled result of an operation.
    fn staged(&self, key: OperationKey) -> Result<Vec<u8>, Error> {
        self.participant.result(key).ok_or(Error::Denied)
    }
}

/// The journal's way to produce a download result again from its source: decode the request, answer it from the
/// immutable share and encode the response exactly as staging did.
/// # Errors
/// The request or answer fails, as when the share was withdrawn; the journal then refuses rather than guess.
pub fn regenerate(
    engine: &Engine,
    budget: Budget,
    maximum_bytes: usize,
    source: &[u8],
) -> Result<Vec<u8>, FileError> {
    tracing::trace!("Regenerating a journaled File Sharing result");
    let input =
        services::codec::decode(source, budget, maximum_bytes).map_err(|_| FileError::Storage)?;
    let request = Request::parse(&input)?;
    let response = engine.answer(&request)?;
    services::codec::encode(&response.value(), budget, maximum_bytes)
        .map_err(|_| FileError::Storage)
}

// The SHA-256 of a staged result, its settlement effect.
fn digest(result: &[u8]) -> Result<[u8; 32], Error> {
    crate::modules::cryptography::primitives::hash::sha256(result, result.len())
        .map_err(|_| Error::Invalid)
}

// The token bytes of a participant token blob.
fn token(blob: &Blob) -> Result<[u8; 32], Error> {
    blob.bytes().try_into().map_err(|_| Error::Invalid)
}

// A module error as a Services error.
fn map(error: FileError) -> Error {
    Error::from(error)
}

impl services::handler::Provider for ServiceProvider {
    // Only requests addressed to this host's own provided offering by the authenticated requester are judged.
    fn assess(&self, peer: Peer, offering: &Offering, input: &Value) -> Result<Assessment, Error> {
        tracing::trace!("Assessing a File Sharing request before quoting");
        if peer.local != offering.issuer
            || peer.remote != peer.key.requester
            || offering.direction != Direction::Provided
        {
            return Err(Error::Denied);
        }
        let input_bytes = u64::try_from(input.byte_len(self.budget)?).map_err(|_| Error::Limit)?;
        let request = Request::parse(input).map_err(map)?;
        if matches!(request, Request::Download { .. })
            && self.in_progress(peer.remote) >= (self.limit)(peer.remote)
        {
            tracing::debug!("A requester has as many downloads in progress as the host allows it");
            return Err(Error::Limit);
        }
        let quote = self.engine.quote_for(&self.terms, &request).map_err(map)?;
        let factors = quote
            .factor
            .map(|(name, n)| vec![(name.to_string(), Value::Uint64(n))])
            .unwrap_or_default();
        Ok(Assessment {
            metadata: input.clone(),
            factors: Value::Object(factors),
            input_bytes,
            pin: None,
        })
    }

    // Read the verified result once and journal it; a repeated call returns the same staged result.
    fn execute(&self, invocation: &Invocation, input: &Value) -> Result<Completion, Error> {
        tracing::trace!("Staging an accepted File Sharing operation");
        if let Some(prior) = self.participant.result(invocation.key) {
            return self.completion_of(invocation.key, prior);
        }
        let request = Request::parse(input).map_err(map)?;
        if matches!(request, Request::Download { .. }) {
            self.active
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(invocation.key, invocation.requester);
        }
        let response = self.engine.answer_for(&self.terms, &request).map_err(map)?;
        // A share that changed between acceptance and execution is a failure, never a different charge.
        if response.price() > invocation.maximum {
            return Err(Error::Conflict);
        }
        let result = services::codec::encode(&response.value(), self.budget, self.maximum_bytes)?;
        // A download reads immutable share bytes, so the journal keeps its request and regenerates the result if it must;
        // other results (a catalog depends on the time) are journaled whole.
        let source = match request {
            Request::Download { .. } => Some(services::codec::encode(
                input,
                self.budget,
                self.maximum_bytes,
            )?),
            _ => None,
        };
        if let Err(error) =
            self.participant
                .prepare_from(invocation.key, &result, source.as_deref())
        {
            self.forget_effect(invocation.key);
            return Err(map(error));
        }
        self.completion_of(invocation.key, result)
    }

    // Rebuild the staged completion from the journal without reading the share again.
    fn completion(&self, key: OperationKey) -> Result<Completion, Error> {
        match self.participant.result(key) {
            Some(result) => self.completion_of(key, result),
            None => Err(Error::Unknown),
        }
    }

    // Confirm the effect is exactly the staged one and return its token.
    fn prepare(&self, key: OperationKey, effect: &Blob) -> Result<Blob, Error> {
        let staged = self.staged(key)?;
        if self.effect_of(key, &staged)?.as_slice() != effect.bytes() {
            return Err(Error::Conflict);
        }
        let token = self.participant.prepare(key, &staged).map_err(map)?;
        Blob::new(token.to_vec(), 32)
    }

    // Results are exactly the journaled ones.
    fn validate_local_result(
        &self,
        invocation: &Invocation,
        _input: &Value,
        result: &Completion,
    ) -> Result<bool, Error> {
        let expected = self.completion_of(invocation.key, self.staged(invocation.key)?)?;
        if expected.output != result.output
            || expected.result != result.result
            || expected.price != result.price
            || expected.effect != result.effect
        {
            return Err(Error::Conflict);
        }
        Ok(true)
    }

    // Commit the staged read.
    fn commit(&self, key: OperationKey, token_blob: &Blob) -> Result<(), Error> {
        self.finished(key);
        self.participant
            .commit(key, &token(token_blob)?)
            .map_err(map)
    }

    // Release a staged read only on an explicit abort.
    fn abort(&self, key: OperationKey, token_blob: Option<&Blob>) -> Result<(), Error> {
        self.finished(key);
        let token = token_blob.map(token).transpose()?;
        self.participant.abort(key, token.as_ref()).map_err(map)
    }

    // The durable participant state.
    fn status(&self, key: OperationKey) -> Result<Status, Error> {
        Ok(match self.participant.status(key) {
            ParticipantStatus::Absent => Status::Absent,
            ParticipantStatus::Prepared(token) => Status::Prepared(Blob::new(token.to_vec(), 32)?),
            ParticipantStatus::Committed => Status::Committed,
            ParticipantStatus::Aborted => Status::Aborted,
        })
    }

    // The service has no remote check.
    fn evidence(&self, _: &CheckInvocation, _: &Value) -> Result<Value, Error> {
        Err(Error::Unsupported)
    }
}
