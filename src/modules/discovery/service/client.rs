//! The Discovery requester contract, installed for both the requester and the provider role, and the included retention
//! check rules.
//!
//! Services validates quotes, inputs, results and checks through one installed requester per contract. This client holds the
//! pinned definition, prices every operation from the offering and the byte-free projection, and judges results with the
//! local checks of [`crate::modules::discovery::check`] at its own clock: a lookup or listing whose local check does not pass
//! is refused, as is an index result that does not match the submitted records. The retention check is the one included check
//! per placement: price zero, scope the placement identifier and at most one complete evidence response, which Services
//! counts. Whether a placement exists for the requester comes through the [`Placements`] port: from the indexer's store on the
//! provider, and from the requester's own catalog when this node is the requester.
use super::project::{self, map};
use crate::modules::{
    board::{
        definition::Definition,
        offering::{Direction, Offering},
    },
    discovery::{
        check,
        codec::RecordId,
        currency::Window,
        error::Error as DiscoveryError,
        fields::{Fields, Out},
        index::store::IndexId,
        request::Request,
        response::Response,
        standard::Catalogue,
        terms::Terms,
    },
    identity::api::IdentityId,
    messaging::ports::Clock,
    services::{
        Error,
        checks::{Invocation as CheckInvocation, Mode, Rules, Timing},
        contract::OperationKey,
        handler::{Blob, Check, Invocation, Requester},
        pricing::Price,
        validation::{self, Semantics},
        value::{Budget, Value},
    },
};
use std::sync::Arc;

/// Which index placements a requester holds, never taken from a provider's reply.
pub trait Placements: Send + Sync {
    /// Confirm that `key.requester` holds the active placement `index_id` of record `record_id` at `provider`.
    /// # Errors
    /// `Denied` when no such active placement is known; other errors for unavailable local state.
    fn held(
        &self,
        key: OperationKey,
        provider: IdentityId,
        index_id: IndexId,
        record_id: RecordId,
    ) -> Result<(), Error>;
}

/// The remote retention check input: `{operation: "index", indexId, recordId}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckInput {
    /// The placement checked.
    pub index_id: IndexId,
    /// The record it must hold.
    pub record_id: RecordId,
}

impl CheckInput {
    /// Decode a remote check input.
    /// # Errors
    /// `Invalid` for anything but exactly a retention check: lookup and listing checks are local only and are never callable
    /// remotely.
    pub fn parse(value: &Value) -> Result<Self, DiscoveryError> {
        let f = Fields::new(value)?;
        if f.text("operation")? != "index" || f.0.len() != 3 {
            return Err(DiscoveryError::Invalid);
        }
        Ok(Self {
            index_id: IndexId(f.array("indexId")?),
            record_id: RecordId(f.array("recordId")?),
        })
    }

    /// Encode as a check input value.
    pub fn value(&self) -> Value {
        let mut out = Out::new();
        out.text("operation", "index");
        out.bytes("indexId", &self.index_id.0);
        out.bytes("recordId", &self.record_id.0);
        out.finish()
    }
}

/// The provider evidence of a retention check: `{indexId, recordId, record}`.
pub fn evidence_value(challenge: &CheckInput, record: &[u8]) -> Value {
    let mut out = Out::new();
    out.bytes("indexId", &challenge.index_id.0);
    out.bytes("recordId", &challenge.record_id.0);
    out.bytes("record", record);
    out.finish()
}

/// The requester implementation; construction registers nothing and publishes nothing.
pub struct Client {
    definition: Definition,
    placements: Arc<dyn Placements>,
    clock: Arc<dyn Clock>,
    values: Budget,
}

impl Client {
    /// Build the client for a definition the catalogue recognizes as the pinned Discovery contract.
    /// # Errors
    /// `Invalid` for unusable value bounds; `Unsupported` or `Invalid` when the catalogue does not recognize the definition.
    pub fn new(
        definition: Definition,
        catalogue: &Catalogue,
        placements: Arc<dyn Placements>,
        clock: Arc<dyn Clock>,
        values: Budget,
    ) -> Result<Self, Error> {
        tracing::trace!("Constructing the Discovery requester client");
        if values.depth == 0 || values.depth > 31 || values.nodes == 0 || values.bytes == 0 {
            return Err(Error::Invalid);
        }
        use crate::modules::services::registry::Standards;
        catalogue.validate(&definition)?;
        Ok(Self {
            definition,
            placements,
            clock,
            values,
        })
    }

    // Both budgets apply; neither can enlarge the other.
    fn budget(&self, caller: Budget) -> Budget {
        Budget {
            depth: caller.depth.min(self.values.depth),
            nodes: caller.nodes.min(self.values.nodes),
            bytes: caller.bytes.min(self.values.bytes),
        }
    }

    // The exact terms of a provided offering, whose issuer is its publisher.
    fn parsed(&self, offering: &Offering) -> Result<Terms, Error> {
        Terms::parse(offering, offering.issuer).map_err(map)
    }

    // Price a projection with no provider factors.
    fn price(
        &self,
        offering: &Offering,
        metadata: &Value,
        factors: &Value,
    ) -> Result<Price, Error> {
        metadata.bounded(self.values)?;
        if !matches!(factors, Value::Object(fields) if fields.is_empty()) {
            return Err(Error::Invalid);
        }
        project::price(metadata, &self.parsed(offering)?).map(Price::Fixed)
    }
}

impl Semantics for Client {
    // Apply the operation rules to this installed contract's own descriptors only.
    fn validate(&self, descriptor: &serde_json::Value, value: &Value) -> Result<(), Error> {
        let definition = self.definition.document.value();
        value.bounded(self.values)?;
        if descriptor == &definition["input"] {
            Request::parse(value).map(|_| ()).map_err(map)
        } else if descriptor == &definition["output"] {
            Response::parse(value).map(|_| ()).map_err(map)
        } else if descriptor == &definition["check"]["input"] {
            CheckInput::parse(value).map(|_| ()).map_err(map)
        } else if descriptor == &definition["check"]["output"] {
            check_output(value)
        } else {
            Err(Error::Unsupported)
        }
    }

    // No Discovery operation interprets floating-point values.
    fn nonfinite(&self) -> bool {
        false
    }
}

// The requester-owned logical check conclusion: an outcome and, for a retention check, the returned bytes.
fn check_output(value: &Value) -> Result<(), Error> {
    let f = Fields::new(value).map_err(map)?;
    let outcome_ok = matches!(f.text("outcome"), Ok("pass" | "fail" | "inconclusive"));
    let record_ok = !f.has("record") || f.bytes("record").is_ok();
    if outcome_ok && record_ok {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}

impl Requester for Client {
    // The exact definition installed with this code.
    fn definition(&self) -> &Definition {
        &self.definition
    }

    // Economic understanding is independent of any placement.
    fn terms(&self, offering: &Offering) -> Result<(), Error> {
        self.parsed(offering).map(|_| ())
    }

    // Every Discovery price follows from the offering and the projection.
    fn pricing_for(
        &self,
        offering: &Offering,
        metadata: &Value,
        factors: &Value,
    ) -> Result<Price, Error> {
        self.price(offering, metadata, factors)
    }

    // The byte-free projection.
    fn assessment_metadata(&self, input: &Value, budget: Budget) -> Result<Value, Error> {
        project::metadata(input, self.budget(budget))
    }

    // The provider's metadata must be exactly the requester's own projection and price exactly.
    fn validate_assessment(
        &self,
        input: &Value,
        metadata: &Value,
        factors: &Value,
        budget: Budget,
    ) -> Result<(), Error> {
        if project::metadata(input, self.budget(budget))? != *metadata {
            return Err(Error::Invalid);
        }
        factors.bounded(self.budget(budget))?;
        if !matches!(factors, Value::Object(fields) if fields.is_empty()) {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    // The complete input must match the accepted projection.
    fn validate_input(&self, metadata: &Value, input: &Value, budget: Budget) -> Result<(), Error> {
        let budget = self.budget(budget);
        validation::complete(
            input,
            &self.definition.document.value()["input"],
            budget,
            self,
        )?;
        if project::metadata(input, budget)? != *metadata {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    // A result must pass its local check against the original request at this requester's clock.
    fn validate_result(
        &self,
        invocation: &Invocation,
        input: &Value,
        output: &Value,
    ) -> Result<(), Error> {
        tracing::trace!("Locally checking a Discovery result before accepting it");
        let terms = self.parsed(&invocation.offering)?;
        let request = Request::parse(input).map_err(map)?;
        let response = Response::parse(output).map_err(map)?;
        let outcome = match &request {
            Request::Index(records) => check::verify_index(records, &response, &terms),
            _ => {
                let now = self.clock.now().map_err(|_| Error::Unavailable)?;
                check::verify(&request, &response, &terms, Window::from(&terms), now)
            }
        };
        if outcome == Check::Pass {
            Ok(())
        } else {
            Err(Error::Invalid)
        }
    }

    // The included retention check.
    fn checks(&self) -> Option<&dyn Rules> {
        Some(self)
    }

    // Results are judged in `validate_result`; no further context-free conclusion exists.
    fn verify(&self, _: &Value, _: &Blob, _: &Value, _: Option<&Value>) -> Result<Check, Error> {
        Ok(Check::Inconclusive)
    }
}

impl Rules for Client {
    // One included complete evidence response per placement, scoped by its identifier.
    fn mode(&self, offering: &Offering, challenge: &Value) -> Result<Mode, Error> {
        self.shape(challenge)?;
        if offering.direction != Direction::Provided {
            return Err(Error::Denied);
        }
        self.parsed(offering)?;
        let challenge = CheckInput::parse(challenge).map_err(map)?;
        Ok(Mode::Included {
            scope: Blob::new(challenge.index_id.0.to_vec(), 32)?,
            maximum: 1,
        })
    }

    // The offered seconds as milliseconds.
    fn response_milliseconds(&self, offering: &Offering) -> Result<u64, Error> {
        self.parsed(offering)?
            .check_response_seconds
            .checked_mul(1000)
            .ok_or(Error::Limit)
    }

    // Only a retention check is callable remotely.
    fn shape(&self, challenge: &Value) -> Result<(), Error> {
        validation::validate(
            challenge,
            &self.definition.document.value()["check"]["input"],
            self.values,
            false,
        )?;
        CheckInput::parse(challenge).map(|_| ()).map_err(map)
    }

    // The requester must hold the active placement, at price zero and the offered response interval.
    fn challenge(&self, invocation: &CheckInvocation, challenge: &Value) -> Result<(), Error> {
        tracing::trace!("Authorizing a Discovery retention check");
        self.shape(challenge)?;
        if !self.definition.same_contract(&invocation.definition)
            || invocation.key.requester != invocation.requester
        {
            return Err(Error::Invalid);
        }
        if invocation.price != 0
            || invocation.response_milliseconds
                != self.response_milliseconds(&invocation.offering)?
        {
            return Err(Error::Invalid);
        }
        let challenge = CheckInput::parse(challenge).map_err(map)?;
        self.placements.held(
            invocation.key,
            invocation.provider,
            challenge.index_id,
            challenge.record_id,
        )
    }

    // Provider evidence carries the identifiers and exact bytes, never the requester-owned conclusion.
    fn evidence_schema(&self) -> Result<serde_json::Value, Error> {
        Ok(serde_json::json!({"type":"object","fields":{
            "indexId":{"type":"bytes","description":"Placement that was checked."},
            "recordId":{"type":"bytes","description":"Record ID of the accepted placement."},
            "record":{"type":"bytes","description":"Exact retained record bytes."}
        }}))
    }

    // Evidence must answer exactly this challenge; its correctness is judged by `outcome`.
    fn evidence(&self, challenge: &Value, evidence: &Value) -> Result<(), Error> {
        let challenge = CheckInput::parse(challenge).map_err(map)?;
        let f = Fields::new(evidence).map_err(map)?;
        let matches = f.array::<32>("indexId").ok() == Some(challenge.index_id.0)
            && f.array::<32>("recordId").ok() == Some(challenge.record_id.0)
            && f.bytes("record").is_ok_and(|b| !b.is_empty())
            && f.0.len() == 3;
        if matches { Ok(()) } else { Err(Error::Invalid) }
    }

    // A timely `discovery_record_unavailable` report for a placement the requester knows is active is a failure.
    fn unavailable_outcome(
        &self,
        challenge: &Value,
        expectations: Option<&Value>,
        timing: Timing,
    ) -> Check {
        let (Ok(challenge), Some(expected)) = (
            CheckInput::parse(challenge),
            expectations.and_then(expected_record),
        ) else {
            return Check::Inconclusive;
        };
        check::retention(
            &expected,
            challenge.record_id,
            None,
            true,
            matches!(timing, Timing::Within(_)),
        )
    }

    // Pass only for the exact original bytes, timely.
    fn outcome(
        &self,
        challenge: &Value,
        evidence: Option<&Value>,
        expectations: Option<&Value>,
        timing: Timing,
    ) -> Check {
        let (Ok(challenge), Some(expected)) = (
            CheckInput::parse(challenge),
            expectations.and_then(expected_record),
        ) else {
            return Check::Inconclusive;
        };
        let record = evidence.and_then(|e| {
            Fields::new(e)
                .ok()?
                .bytes("record")
                .ok()
                .map(<[u8]>::to_vec)
        });
        check::retention(
            &expected,
            challenge.record_id,
            record.as_deref(),
            false,
            matches!(timing, Timing::Within(_)),
        )
    }
}

/// The requester-private expectation of a retention check: `{record}`, the exact bytes originally indexed.
pub fn expectation_value(record: &[u8]) -> Value {
    let mut out = Out::new();
    out.bytes("record", record);
    out.finish()
}

// The expected record bytes of an expectation value.
fn expected_record(value: &Value) -> Option<Vec<u8>> {
    Fields::new(value)
        .ok()?
        .bytes("record")
        .ok()
        .map(<[u8]>::to_vec)
}
