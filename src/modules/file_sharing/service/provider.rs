//! The Services provider adapter for Public File Sharing.
//!
//! Assessment judges a request completely before acceptance (a share not hosted is refused here, uncharged) and states the
//! exact `manifestBytes` or `downloadBytes` factor. Execution reads the verified result once and journals it; completion,
//! preparation and commitment answer only from the journal, so a recovered operation repeats exactly the charged reply. The
//! service has no remote check. Dependencies: the host engine, the participant, the codecs and Services.
use super::participant::{Participant, Status as ParticipantStatus};
use crate::modules::{
    board::offering::{Direction, Offering},
    file_sharing::{error::Error as FileError, host::Engine, request::Request, response::Response},
    services::{
        self, Error,
        checks::Invocation as CheckInvocation,
        contract::OperationKey,
        handler::{Assessment, Blob, Completion, Invocation, Peer, Status},
        value::{Budget, Value},
    },
};
use std::sync::Arc;

/// The installed provider adapter. The participant must have recovered before construction.
pub struct ServiceProvider {
    engine: Arc<Engine>,
    participant: Arc<Participant>,
    budget: Budget,
    maximum_bytes: usize,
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
            engine,
            participant,
            budget,
            maximum_bytes,
        })
    }

    // The staged completion of a journaled result.
    fn completion_of(&self, result: Vec<u8>) -> Result<Completion, Error> {
        let output = services::codec::decode(&result, self.budget, self.maximum_bytes)?;
        let price = Response::parse(&output).map_err(map)?.price();
        let blob = Blob::new(result, self.maximum_bytes)?;
        Ok(Completion {
            output,
            price,
            effect: blob.clone(),
            result: blob,
        })
    }

    // The journaled result of an operation.
    fn staged(&self, key: OperationKey) -> Result<Vec<u8>, Error> {
        self.participant.result(key).ok_or(Error::Denied)
    }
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
        let quote = self.engine.quote(&request).map_err(map)?;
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
            return self.completion_of(prior);
        }
        let request = Request::parse(input).map_err(map)?;
        let response = self.engine.answer(&request).map_err(map)?;
        // A share that changed between acceptance and execution is a failure, never a different charge.
        if response.price() > invocation.maximum {
            return Err(Error::Conflict);
        }
        let result = services::codec::encode(&response.value(), self.budget, self.maximum_bytes)?;
        self.participant
            .prepare(invocation.key, &result)
            .map_err(map)?;
        self.completion_of(result)
    }

    // Rebuild the staged completion from the journal without reading the share again.
    fn completion(&self, key: OperationKey) -> Result<Completion, Error> {
        match self.participant.result(key) {
            Some(result) => self.completion_of(result),
            None => Err(Error::Unknown),
        }
    }

    // Confirm the effect is exactly the staged one and return its token.
    fn prepare(&self, key: OperationKey, effect: &Blob) -> Result<Blob, Error> {
        let staged = self.staged(key)?;
        if staged != effect.bytes() {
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
        let expected = self.completion_of(self.staged(invocation.key)?)?;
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
        self.participant
            .commit(key, &token(token_blob)?)
            .map_err(map)
    }

    // Release a staged read only on an explicit abort.
    fn abort(&self, key: OperationKey, token_blob: Option<&Blob>) -> Result<(), Error> {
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
