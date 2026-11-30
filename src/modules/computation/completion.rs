//! Completion records: choosing the outcome of an attempt and validating a received record (CR2SE Computation sections 3,
//! 4, 7 and 10).
//!
//! Callers: the provider (which builds a record from the launcher's observation) and the requester client (which validates
//! one). The billed time is the measured time rounded up to whole milliseconds, at least one and at most the limit; a
//! reached limit bills the limit at the maximum price. A result text above `maximumResultBytes` is a billed
//! `executionError`. A worker that failed is not a completion at all: the provider fails the invocation uncharged.
use super::{
    error::Error,
    input::Input,
    runtime::{
        engine::Evaluation,
        launcher::{Event, Observation},
    },
    terms::Terms,
};
use crate::modules::services::{
    fields::{Fields, Out},
    value::Value,
};
use std::time::Duration;

// The outcome-specific text fields; each outcome forbids the ones it does not allow.
const TEXTS: [&str; 2] = ["result", "diagnostic"];

/// The diagnostic of a result text above the offering's bound.
pub const TOO_LARGE: &str = "result text exceeds maximumResultBytes";

/// How an accepted computation ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// A result text, at most `maximumResultBytes`.
    Result(String),
    /// The limit was reached before a result or error.
    TimeLimitReached,
    /// A language-level error or an oversized result, with an untrusted diagnostic.
    ExecutionError(Option<String>),
}

/// A completion record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// The outcome.
    pub outcome: Outcome,
    /// The billed milliseconds.
    pub billed_ms: u64,
    /// The final price.
    pub price: u64,
}

impl Completion {
    /// The record of an attempt observed by the launcher.
    /// # Errors
    /// `Unavailable` when the worker failed (an uncharged service failure); `Limit` when the price overflows.
    pub fn from_observation(
        terms: &Terms,
        input: &Input,
        observation: &Observation,
    ) -> Result<Self, Error> {
        tracing::trace!("Choosing the outcome of a Computation attempt");
        let outcome =
            outcome_of(&observation.event, terms.maximum_result_bytes).ok_or(Error::Unavailable)?;
        let billed_ms = match outcome {
            Outcome::TimeLimitReached => input.limit_ms,
            _ => ceil_ms(observation.elapsed).clamp(1, input.limit_ms),
        };
        Ok(Self {
            outcome,
            billed_ms,
            price: terms.price_for(billed_ms)?,
        })
    }

    /// Encode as an invocation output value.
    pub fn value(&self) -> Value {
        let mut out = Out::new();
        let name = match &self.outcome {
            Outcome::Result(_) => "result",
            Outcome::TimeLimitReached => "timeLimitReached",
            Outcome::ExecutionError(_) => "executionError",
        };
        out.text("outcome", name);
        out.u64("billedMilliseconds", self.billed_ms);
        out.u64("price", self.price);
        match &self.outcome {
            Outcome::Result(text) => out.text("result", text),
            Outcome::ExecutionError(Some(diagnostic)) => out.text("diagnostic", diagnostic),
            _ => {}
        }
        out.finish()
    }

    /// Decode and validate a record against the accepted terms and input (pseudocode section 9).
    /// # Errors
    /// Unknown extension fields are ignored. `Invalid` for an unknown outcome, a forbidden or missing field, a billed time outside `1 ..= limit`, a reached limit
    /// that does not bill the limit, a result above `maximumResultBytes` or a price that is not the exact formula.
    pub fn parse(value: &Value, terms: &Terms, input: &Input) -> Result<Self, Error> {
        tracing::trace!("Validating a Computation completion record");
        let f = Fields::new(value)?;
        let billed_ms = f.u64("billedMilliseconds")?;
        let price = f.u64("price")?;
        if billed_ms == 0 || billed_ms > input.limit_ms {
            return Err(Error::Invalid);
        }
        let outcome = match f.text("outcome")? {
            "result" => {
                f.only(&TEXTS, &["result"])?;
                let text = f.text("result")?;
                if text.len() as u64 > terms.maximum_result_bytes {
                    return Err(Error::Invalid);
                }
                Outcome::Result(text.to_string())
            }
            "timeLimitReached" => {
                f.only(&TEXTS, &[])?;
                if billed_ms != input.limit_ms {
                    return Err(Error::Invalid);
                }
                Outcome::TimeLimitReached
            }
            "executionError" => {
                f.only(&TEXTS, &["diagnostic"])?;
                let diagnostic = f
                    .has("diagnostic")
                    .then(|| f.text("diagnostic"))
                    .transpose()?;
                Outcome::ExecutionError(diagnostic.map(str::to_string))
            }
            _ => return Err(Error::Invalid),
        };
        let maximum = terms.maximum_price(input.limit_ms)?;
        if price != terms.price_for(billed_ms)?
            || (outcome == Outcome::TimeLimitReached && price != maximum)
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            outcome,
            billed_ms,
            price,
        })
    }
}

/// The outcome an observed event stands for, with results above `result_bytes` turned into an execution error; `None`
/// for a worker failure, which is not an outcome.
pub fn outcome_of(event: &Event, result_bytes: u64) -> Option<Outcome> {
    Some(match event {
        Event::Failed => return None,
        Event::LimitReached => Outcome::TimeLimitReached,
        Event::Evaluated(Evaluation::Result(text)) if text.len() as u64 <= result_bytes => {
            Outcome::Result(text.clone())
        }
        Event::Evaluated(Evaluation::Result(_) | Evaluation::TooLarge) => {
            Outcome::ExecutionError(Some(TOO_LARGE.into()))
        }
        Event::Evaluated(Evaluation::Error(diagnostic)) => {
            Outcome::ExecutionError(diagnostic.clone())
        }
    })
}

// A duration rounded up to whole milliseconds.
fn ceil_ms(duration: Duration) -> u64 {
    let nanos = duration.as_nanos();
    u64::try_from(nanos.div_ceil(1_000_000)).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "completion_tests.rs"]
mod tests;
