//! Computation commands: buy one computation from a provider and check a kept one by running it again locally.
//!
//! Callers: the control dispatch. `compute` spends at most the provider's maximum price at the requested time limit,
//! which must not exceed the command's `maximum`; the settled price is the metered one. The validated input and record are
//! kept so `compute-check` can run the same input on this node's own worker with the same limit (CR2SE Computation section
//! 11). A check never contacts or pays the provider and refunds nothing; a pass or a fail is recorded as a local trust
//! observation of the provider. Source, results and diagnostics are returned as JSON strings and never interpreted.
use super::{Handler, hex};
use crate::{
    composition::{
        node::{
            client::computations::{Kept, valid_operation},
            control::protocol::{Code, ControlError, Request},
            families::{computation::WORKER_COMMAND, config::Family},
        },
        policy::Event,
    },
    modules::{
        computation::{
            self,
            check::{Verdict, check},
            completion::{Completion, Outcome},
            input::Input,
            runtime::{self, launcher::Worker, pair::RuntimePair},
            terms::Terms,
            wire::Remote,
        },
        cryptography::primitives::hash,
        identity::{api::Contact, text},
        services::contract::OperationKey,
    },
};
use serde_json::{Value, json};
use std::{ffi::OsString, time::Instant};

/// Address-space limit of a local check worker, in bytes: the default provider bound.
const CHECK_MEMORY_BYTES: u64 = 268_435_456;

impl Handler {
    /// Run one Computation command and journal how it ended.
    pub(super) fn compute_operation(&self, request: &Request) -> Result<Value, ControlError> {
        tracing::trace!("Running a Computation command");
        self.begin(request);
        let start = Instant::now();
        let result = match request.op.as_str() {
            "compute-check" => self.compute_check(request),
            _ => self.compute(request, start),
        };
        self.note(request, None, &result);
        result
    }

    // Buy one computation, keep its input and record, and return the record.
    fn compute(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let contacts = self.contacts(request, "via")?;
        let [provider] = contacts.as_slice() else {
            return Err(ControlError::new(
                Code::Invalid,
                "give exactly one provider contact",
            ));
        };
        let installed = runtime::installed().remove(0);
        let pair = RuntimePair::new(
            request
                .optional_text("language")?
                .unwrap_or(&installed.language),
            request
                .optional_text("languageVersion")?
                .unwrap_or(&installed.version),
        )
        .ok_or_else(|| {
            ControlError::new(Code::Invalid, "the language or its version is malformed")
        })?;
        let input = Input {
            pair,
            source: request.text("source")?.to_string(),
            limit_ms: request.u64("maxMilliseconds")?,
        };
        let maximum = request.u64("maximum")?;
        let remote = self.computation_remote(provider, start)?;
        let (plan, bound) = remote.invoke(&input, maximum).map_err(computation_error)?;
        let (output, charged, key) = self.paid(provider, plan, bound, maximum, start)?;
        let record =
            Completion::parse(&output, remote.terms(), &input).map_err(computation_error)?;
        let operation = operation_id(key)?;
        let kept = Kept {
            operation: operation.clone(),
            provider: provider.expected_id,
            input,
            record: record.clone(),
            result_bytes: remote.terms().maximum_result_bytes,
        };
        if self.owners.client.computations.keep(kept).is_err() {
            tracing::warn!("A paid computation could not be kept; it cannot be checked later");
        }
        let mut reply = record_json(&record);
        reply["operation"] = operation.into();
        reply["provider"] = text::format(provider.expected_id).into();
        reply["price"] = charged.into();
        reply["maximumPrice"] = bound.into();
        Ok(reply)
    }

    // Run a kept computation again on this node and compare result texts.
    fn compute_check(&self, request: &Request) -> Result<Value, ControlError> {
        let operation = request.text("operation")?;
        if !valid_operation(operation) {
            return Err(ControlError::new(
                Code::Invalid,
                "operation must be 32 lowercase hex characters",
            ));
        }
        let kept = self
            .owners
            .client
            .computations
            .get(operation)
            .ok_or_else(|| {
                ControlError::new(Code::Refused, "no kept computation has that operation")
            })?;
        let deterministic = request.params.get("deterministic").is_some();
        let worker = self.check_worker()?;
        let found = check(
            &worker,
            &kept.input,
            &kept.record,
            deterministic,
            kept.result_bytes,
            CHECK_MEMORY_BYTES,
        );
        match found.verdict {
            Verdict::Pass => self.owners.observe(kept.provider, Event::CheckPassed),
            Verdict::Fail => self.owners.observe(kept.provider, Event::CheckFailed),
            Verdict::Inconclusive => {}
        }
        let mut reply = json!({
            "operation": operation, "provider": text::format(kept.provider), "outcome": found.verdict.name(),
            "deterministic": deterministic,
        });
        if let Some(checked) = &found.checked {
            reply["checkedOutcome"] = outcome_name(checked).into();
            if let Outcome::Result(text) = checked {
                reply["checkedResult"] = text.clone().into();
            }
        }
        Ok(reply)
    }

    // The worker a local check runs: this executable's hidden worker command in the client's private work directory.
    fn check_worker(&self) -> Result<Worker, ControlError> {
        let unavailable = || {
            ControlError::new(
                Code::Unavailable,
                "the local computation worker is unavailable",
            )
        };
        let directory = self.owners.client.computations.work_dir().to_path_buf();
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&directory)
                .map_err(|_| unavailable())?;
        }
        Ok(Worker {
            program: std::env::current_exe().map_err(|_| unavailable())?,
            arguments: vec![OsString::from(WORKER_COMMAND)],
            directory,
        })
    }

    /// The Computation remote of one provider.
    fn computation_remote(
        &self,
        contact: &Contact,
        start: Instant,
    ) -> Result<Remote, ControlError> {
        tracing::trace!("Preparing a Computation remote");
        let (selection, cache) = self.family_selection(contact, Family::Computation, start)?;
        let terms = Terms::parse(selection.offering(), contact.expected_id).map_err(|_| {
            ControlError::new(Code::Refused, "the peer's Computation terms are not usable")
        })?;
        Ok(Remote::new(terms, selection, cache))
    }
}

// A completion record as JSON: the outcome, billed time and the text field it carries.
fn record_json(record: &Completion) -> Value {
    let mut value =
        json!({"outcome": outcome_name(&record.outcome), "billedMilliseconds": record.billed_ms});
    match &record.outcome {
        Outcome::Result(text) => value["result"] = text.clone().into(),
        Outcome::ExecutionError(Some(diagnostic)) => {
            value["diagnostic"] = diagnostic.clone().into()
        }
        _ => {}
    }
    value
}

// The specification's name of an outcome.
fn outcome_name(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Result(_) => "result",
        Outcome::TimeLimitReached => "timeLimitReached",
        Outcome::ExecutionError(_) => "executionError",
    }
}

// The identifier a requester uses for one operation: the first 16 bytes of the SHA-256 of its key, in hex.
fn operation_id(key: OperationKey) -> Result<String, ControlError> {
    let mut bytes = key.requester.0.to_vec();
    bytes.extend_from_slice(&key.connection);
    bytes.extend_from_slice(&key.stream.to_be_bytes());
    let digest = hash::sha256(&bytes, bytes.len())
        .map_err(|_| ControlError::new(Code::Unavailable, "the operation could not be named"))?;
    Ok(hex(&digest[..16]))
}

// A Computation failure as a control error that names no value.
fn computation_error(error: computation::Error) -> ControlError {
    use computation::Error as E;
    match error {
        E::Unsupported => ControlError::new(
            Code::Unsupported,
            "the provider does not offer that language version",
        ),
        E::Invalid => ControlError::new(
            Code::Invalid,
            "the time limit is outside the offering or the reply is not valid",
        ),
        E::Limit => ControlError::new(Code::Limit, "the source exceeds the provider's bound"),
        E::Insufficient => ControlError::new(
            Code::Insufficient,
            "the maximum price exceeds the spending bound",
        ),
        E::Unknown => ControlError::new(Code::UnknownOutcome, "the outcome is unknown"),
        _ => ControlError::new(Code::Refused, "the computation was refused"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::identity::api::IdentityId;

    // Records render their outcome, billed time and only their own text field; operation identifiers are stable, 32 hex
    // characters and differ per stream; Computation errors map to codes without values.
    #[test]
    fn records_identifiers_and_errors_render() {
        let record = |outcome| Completion {
            outcome,
            billed_ms: 7,
            price: 1,
        };
        assert_eq!(
            record_json(&record(Outcome::Result("42".into()))),
            json!({"outcome": "result", "billedMilliseconds": 7, "result": "42"})
        );
        assert_eq!(
            record_json(&record(Outcome::ExecutionError(Some("e".into())))),
            json!({"outcome": "executionError", "billedMilliseconds": 7, "diagnostic": "e"})
        );
        assert_eq!(
            record_json(&record(Outcome::TimeLimitReached)),
            json!({"outcome": "timeLimitReached", "billedMilliseconds": 7})
        );
        let key = |stream| OperationKey {
            requester: IdentityId([1; 32]),
            connection: [2; 32],
            stream,
        };
        let id = operation_id(key(1)).unwrap();
        assert!(valid_operation(&id));
        assert_eq!(operation_id(key(1)).unwrap(), id);
        assert_ne!(operation_id(key(2)).unwrap(), id);
        for (error, code) in [
            (computation::Error::Unsupported, Code::Unsupported),
            (computation::Error::Invalid, Code::Invalid),
            (computation::Error::Limit, Code::Limit),
            (computation::Error::Insufficient, Code::Insufficient),
            (computation::Error::Unknown, Code::UnknownOutcome),
            (computation::Error::Storage, Code::Refused),
        ] {
            assert_eq!(computation_error(error).code, code);
        }
    }
}
