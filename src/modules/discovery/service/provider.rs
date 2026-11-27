//! The Services provider adapter for Discovery.
//!
//! Services stages, prepares, finalizes and commits in separate calls, possibly across restarts. `execute` validates the
//! request completely and journals its effect as prepared: an index batch with placement identifiers fixed now, or a query
//! with its exact staged result. An index result is a *template* (acceptance and storage end times zero) that `finalize` fills
//! with the coordinator's decision time and `commit_finalized` applies at exactly that time, so acceptance is never reported
//! before the batch is durable. Queries commit as staged. The included retention check returns the exact retained bytes, or
//! `EvidenceUnavailable` (`discovery_record_unavailable`) when they can no longer be read.
//! Dependencies: the participant (and through it the indexer), the request, response and check codecs, and Services.
use super::{
    client::{CheckInput, evidence_value},
    journal::Effect,
    participant::{Participant, Status as ParticipantStatus},
    project::{self, map},
};
use crate::modules::{
    board::offering::{Direction, Offering},
    discovery::{request::Request, response::Response},
    services::{
        self, Error,
        checks::Invocation as CheckInvocation,
        contract::OperationKey,
        handler::{Assessment, Blob, Completion, Invocation, Peer, Status},
        input::Input,
        value::{Budget, Value},
    },
};
use std::sync::Arc;

/// The installed provider adapter. The participant must have recovered before construction.
pub struct ServiceProvider {
    participant: Arc<Participant>,
    budget: Budget,
    maximum_bytes: usize,
}

impl ServiceProvider {
    /// Bind the participant to the value bounds Services uses for results.
    /// # Errors
    /// `Invalid` for a zero bound; `Unavailable` until the participant has recovered.
    pub fn new(
        participant: Arc<Participant>,
        budget: Budget,
        maximum_bytes: usize,
    ) -> Result<Self, Error> {
        tracing::trace!("Binding the Discovery provider adapter");
        if budget.depth == 0 || budget.nodes == 0 || budget.bytes == 0 || maximum_bytes == 0 {
            return Err(Error::Invalid);
        }
        if !participant.is_ready() {
            return Err(Error::Unavailable);
        }
        Ok(Self {
            participant,
            budget,
            maximum_bytes,
        })
    }

    // Validate and describe a request without any effect: only requests addressed to this provider's offering are served, and
    // the projection prices exactly as the requester will.
    fn assess_input(
        &self,
        peer: Peer,
        offering: &Offering,
        input: &Input,
        budget: Budget,
    ) -> Result<Assessment, Error> {
        tracing::trace!("Assessing a Discovery request before quoting");
        if peer.local != offering.issuer
            || peer.remote != peer.key.requester
            || offering.direction != Direction::Provided
        {
            return Err(Error::Denied);
        }
        let budget = bounded(budget, self.budget);
        let declared = u64::try_from(input.bounded(budget)?).map_err(|_| Error::Limit)?;
        let value = with_placeholders(input)?;
        let metadata = project::metadata(&value, budget)?;
        project::price(&metadata, self.participant.indexer().terms())?;
        if !matches!(Request::parse(&value).map_err(map)?, Request::Index(_)) {
            // Lookups and listings are judged completely now, so a result-limit rejection happens before acceptance.
            let now = self.participant.indexer().now().map_err(map)?;
            self.participant
                .indexer()
                .answer(&Request::parse(&value).map_err(map)?, now)
                .map_err(map)?;
        }
        Ok(Assessment {
            metadata,
            factors: Value::Object(vec![]),
            input_bytes: declared,
            pin: None,
        })
    }

    // The staged completion of an effect at decision time `at` (zero for a template).
    fn completion_of(&self, effect: &Effect, at: u64) -> Result<Completion, Error> {
        let response = self.participant.result(effect, at).map_err(map)?;
        let output = response.value();
        let result = services::codec::encode(&output, self.budget, self.maximum_bytes)?;
        Ok(Completion {
            result: Blob::new(result, self.maximum_bytes)?,
            output,
            price: response.price(),
            effect: Blob::new(effect.encode(), self.maximum_bytes)?,
        })
    }

    // The effect an operation key was staged with.
    fn staged(&self, key: OperationKey) -> Result<Effect, Error> {
        self.participant.effect(key).ok_or(Error::Denied)
    }
}

// The caller's budget intersected with the installed one, so neither can enlarge the other.
fn bounded(caller: Budget, installed: Budget) -> Budget {
    Budget {
        depth: caller.depth.min(installed.depth),
        nodes: caller.nodes.min(installed.nodes),
        bytes: caller.bytes.min(installed.bytes),
    }
}

// A complete value in which an unresolved bytes body is a zero-filled placeholder of its declared length, so an index batch is
// priced from its record count and lengths before the bodies arrive. Execution re-validates the complete records.
fn with_placeholders(input: &Input) -> Result<Value, Error> {
    match input {
        Input::Complete(value) => Ok(value.clone()),
        Input::Object(fields) => Ok(Value::Object(
            fields
                .iter()
                .map(|(name, value)| Ok((name.clone(), with_placeholders(value)?)))
                .collect::<Result<_, Error>>()?,
        )),
        Input::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(with_placeholders)
                .collect::<Result<_, Error>>()?,
        )),
        Input::Body {
            length,
            text: false,
        } => Ok(Value::Bytes(vec![
            0;
            usize::try_from(*length)
                .map_err(|_| Error::Limit)?
        ])),
        _ => Err(Error::Invalid),
    }
}

// The token bytes of a participant token blob.
fn token(blob: &Blob) -> Result<[u8; 32], Error> {
    blob.bytes().try_into().map_err(|_| Error::Invalid)
}

// The decision time a finalized index result carries.
fn decision_time(output: &Value) -> Result<u64, Error> {
    match Response::parse(output).map_err(map)? {
        Response::Index { accepted_at, .. } => Ok(accepted_at),
        _ => Err(Error::Invalid),
    }
}

impl services::handler::Provider for ServiceProvider {
    // Complete values are assessed like unresolved ones.
    fn assess(&self, peer: Peer, offering: &Offering, input: &Value) -> Result<Assessment, Error> {
        self.assess_input(peer, offering, &Input::Complete(input.clone()), self.budget)
    }

    // An index batch is assessed from its record count and lengths without receiving the records.
    fn assess_metadata(
        &self,
        peer: Peer,
        offering: &Offering,
        input: &Input,
        budget: Budget,
    ) -> Result<Assessment, Error> {
        self.assess_input(peer, offering, input, budget)
    }

    // Validate the complete request and journal its effect as prepared; a repeated call returns the same staged result.
    fn execute(&self, invocation: &Invocation, input: &Value) -> Result<Completion, Error> {
        tracing::trace!("Staging an accepted Discovery operation");
        let key = invocation.key;
        if let Some(prior) = self.participant.effect(key) {
            return self.completion_of(&prior, 0);
        }
        let indexer = self.participant.indexer();
        let now = indexer.now().map_err(map)?;
        let request = Request::parse(input).map_err(map)?;
        let effect = match &request {
            Request::Index(records) => {
                let plan = indexer
                    .plan_index(invocation.requester, records, now)
                    .map_err(map)?;
                Effect::Index {
                    ids: indexer.new_index_ids(plan.records.len()).map_err(map)?,
                    records: records.clone(),
                    price: plan.price,
                }
            }
            _ => {
                let response = indexer.answer(&request, now).map_err(map)?;
                Effect::Query {
                    result: services::codec::encode(
                        &response.value(),
                        self.budget,
                        self.maximum_bytes,
                    )?,
                }
            }
        };
        self.participant.prepare(key, &effect).map_err(map)?;
        self.completion_of(&effect, 0)
    }

    // Rebuild the staged completion from the journal without doing the work again.
    fn completion(&self, key: OperationKey) -> Result<Completion, Error> {
        match self.participant.effect(key) {
            Some(effect) => self.completion_of(&effect, 0),
            None => Err(Error::Unknown),
        }
    }

    // The effect is already durably prepared; confirm it is exactly the staged one and return its token.
    fn prepare(&self, key: OperationKey, effect: &Blob) -> Result<Blob, Error> {
        let staged = self.staged(key)?;
        if staged.encode() != effect.bytes() {
            return Err(Error::Conflict);
        }
        let token = self.participant.prepare(key, &staged).map_err(map)?;
        Blob::new(token.to_vec(), 32)
    }

    // A finalized index result may differ from its template only in the decision-time fields; any other result must equal the
    // staged one exactly.
    fn validate_local_result(
        &self,
        invocation: &Invocation,
        input: &Value,
        result: &Completion,
    ) -> Result<bool, Error> {
        let effect = self.staged(invocation.key)?;
        let at = if self.requires_finalization(invocation, input) {
            decision_time(&result.output)?
        } else {
            0
        };
        let expected = self.completion_of(&effect, at)?;
        if expected.output != result.output
            || expected.result != result.result
            || expected.price != result.price
            || expected.effect != result.effect
        {
            return Err(Error::Conflict);
        }
        Ok(true)
    }

    // Only an index batch carries decision-time fields.
    fn requires_finalization(&self, _: &Invocation, input: &Value) -> bool {
        matches!(Request::parse(input), Ok(Request::Index(_)))
    }

    // A template is valid when its effect belongs to this request and its output is exactly what that effect stages.
    fn validate_template(
        &self,
        _invocation: &Invocation,
        input: &Value,
        template: &Completion,
    ) -> Result<(), Error> {
        let request = Request::parse(input).map_err(map)?;
        let effect = Effect::decode(template.effect.bytes()).map_err(map)?;
        let belongs = match (&request, &effect) {
            (
                Request::Index(records),
                Effect::Index {
                    records: staged, ..
                },
            ) => records == staged,
            (Request::Index(_), _) | (_, Effect::Index { .. }) => false,
            (_, Effect::Query { .. }) => true,
        };
        let expected = self.completion_of(&effect, 0)?;
        if !belongs || expected.output != template.output || expected.price != template.price {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    // Sample the decision time and fill the template; nothing durable is applied.
    fn finalize(
        &self,
        key: OperationKey,
        token_blob: &Blob,
        _template: &Completion,
    ) -> Result<Completion, Error> {
        tracing::trace!("Finalizing a Discovery index result at the decision time");
        let effect = self.staged(key)?;
        match self.participant.status(key) {
            ParticipantStatus::Prepared(expected) if expected == token(token_blob)? => {}
            _ => return Err(Error::Denied),
        }
        let at = self.participant.indexer().now().map_err(map)?;
        self.completion_of(&effect, at)
    }

    // Apply the batch at the retained decision time and check it produced exactly the finalized result.
    fn commit_finalized(
        &self,
        key: OperationKey,
        token_blob: &Blob,
        _template: &Completion,
        finalized: &Completion,
    ) -> Result<(), Error> {
        tracing::trace!("Committing a finalized Discovery index batch");
        let at = decision_time(&finalized.output)?;
        let response = self
            .participant
            .commit_at(key, &token(token_blob)?, at)
            .map_err(map)?;
        if response.value() != finalized.output {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    // Queries commit as staged.
    fn commit(&self, key: OperationKey, token_blob: &Blob) -> Result<(), Error> {
        self.participant
            .commit_at(key, &token(token_blob)?, 0)
            .map(|_| ())
            .map_err(map)
    }

    // Release a prepared effect only on an explicit abort.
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

    // The exact retained bytes of an entitled placement, or the distinct unavailability report.
    fn evidence(&self, invocation: &CheckInvocation, input: &Value) -> Result<Value, Error> {
        tracing::trace!("Reading Discovery retention-check evidence");
        let challenge = CheckInput::parse(input).map_err(map)?;
        let indexer = self.participant.indexer();
        let now = indexer.now().map_err(map)?;
        let record = indexer
            .evidence(
                invocation.requester,
                challenge.index_id,
                challenge.record_id,
                now,
            )
            .map_err(map)?;
        Ok(evidence_value(&challenge, &record))
    }
}
