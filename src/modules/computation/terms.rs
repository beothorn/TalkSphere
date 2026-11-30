//! Validation of a Computation offering into exact limits, runtimes and a metered price (CR2SE Computation sections 5 to 7).
//!
//! Callers: provider registration, quoting, the requester client and completion validation. The final price is
//! `max(minimumPrice, ceil(billed × numerator / denominator))` and the maximum price is the same formula at the requested
//! limit, both exact. An offering whose maximum price at its own maximum time would exceed uint64 is refused.
use super::{error::Error, runtime::pair::RuntimePair};
use crate::modules::{
    board::offering::{Offering, integer},
    identity::api::IdentityId,
    messaging::pricing::{self, Rate},
};
use serde_json::Value;

/// Service identifier.
pub const SERVICE: &str = "cr2se.computation";
/// The only service version.
pub const VERSION: u32 = 1;
/// The only pricing model.
pub const PRICING_MODEL: &str = "cr2se.computation.v1";

/// Validated Computation terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terms {
    /// Floor of every final price.
    pub minimum_price: u64,
    /// Credits per billed millisecond, as an exact fraction.
    pub execution_time: Rate,
    /// Smallest requested time limit, in milliseconds.
    pub minimum_execution_ms: u64,
    /// Largest requested time limit, in milliseconds.
    pub maximum_execution_ms: u64,
    /// Largest UTF-8 source, in bytes.
    pub maximum_source_bytes: u64,
    /// Largest UTF-8 result text, in bytes; a longer result is a billed `executionError`.
    pub maximum_result_bytes: u64,
    /// The advertised runtime pairs, without duplicates, in offering order.
    pub runtimes: Vec<RuntimePair>,
}

impl Terms {
    /// Validate a provided offering published by `publisher`.
    /// # Errors
    /// `Unsupported` for another service, version or model; `Invalid` for a missing, mistyped or out-of-range field, a fixed
    /// `price` or a `checkPrice`, a missing `cr2se.identity` precondition, an issuer other than the publisher, an empty or
    /// duplicated runtime list or a malformed runtime; `Limit` when the maximum price at the advertised maximum time exceeds
    /// uint64.
    pub fn parse(offering: &Offering, publisher: IdentityId) -> Result<Self, Error> {
        tracing::trace!("Validating a Computation offering and its maximum price");
        let v = &offering.source;
        if offering.service != SERVICE
            || offering.version != VERSION
            || v["pricing"]["model"] != PRICING_MODEL
        {
            return Err(Error::Unsupported);
        }
        if v.get("price").is_some()
            || v.get("checkPrice").is_some()
            || offering.issuer != publisher
            || !v["preconditions"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == "cr2se.identity"))
        {
            return Err(Error::Invalid);
        }
        let (p, i) = (&v["pricing"], &v["info"]);
        let factor = &p["executionTimeFactor"];
        let terms = Self {
            minimum_price: positive(p, "minimumPrice")?,
            execution_time: Rate {
                numerator: number(factor, "numerator")?,
                denominator: positive(factor, "denominator")?,
            },
            minimum_execution_ms: positive(i, "minimumExecutionMilliseconds")?,
            maximum_execution_ms: positive(i, "maximumExecutionMilliseconds")?,
            maximum_source_bytes: positive(i, "maximumSourceBytes")?,
            maximum_result_bytes: positive(i, "maximumResultBytes")?,
            runtimes: runtimes(&i["runtimes"])?,
        };
        if terms.minimum_execution_ms > terms.maximum_execution_ms {
            return Err(Error::Invalid);
        }
        terms.price_for(terms.maximum_execution_ms)?;
        Ok(terms)
    }

    /// The price of `billed_ms` billed milliseconds: `max(minimumPrice, ceil(billed × rate))`.
    /// # Errors
    /// `Invalid` for zero milliseconds; `Limit` when the price exceeds uint64.
    pub fn price_for(&self, billed_ms: u64) -> Result<u64, Error> {
        tracing::trace!("Calculating an exact Computation price");
        Ok(pricing::recover(
            billed_ms,
            self.execution_time,
            self.minimum_price,
        )?)
    }

    /// The maximum price of a request with time limit `limit_ms`, which must be within the advertised range.
    /// # Errors
    /// `Invalid` outside the range; as [`Terms::price_for`].
    pub fn maximum_price(&self, limit_ms: u64) -> Result<u64, Error> {
        if limit_ms < self.minimum_execution_ms || limit_ms > self.maximum_execution_ms {
            return Err(Error::Invalid);
        }
        self.price_for(limit_ms)
    }

    /// Whether `pair` is advertised.
    pub fn offers(&self, pair: &RuntimePair) -> bool {
        self.runtimes.contains(pair)
    }
}

// An exact unsigned integer member.
fn number(object: &Value, name: &str) -> Result<u64, Error> {
    object.get(name).and_then(integer).ok_or(Error::Invalid)
}

// An exact positive integer member.
fn positive(object: &Value, name: &str) -> Result<u64, Error> {
    number(object, name).and_then(|n| if n == 0 { Err(Error::Invalid) } else { Ok(n) })
}

// The non-empty, duplicate-free runtime list.
fn runtimes(value: &Value) -> Result<Vec<RuntimePair>, Error> {
    let items = value
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or(Error::Invalid)?;
    let mut pairs: Vec<RuntimePair> = Vec::with_capacity(items.len());
    for item in items {
        let language = item["language"].as_str().ok_or(Error::Invalid)?;
        let version = item["languageVersion"].as_str().ok_or(Error::Invalid)?;
        let pair = RuntimePair::new(language, version).ok_or(Error::Invalid)?;
        if pairs.contains(&pair) {
            return Err(Error::Invalid);
        }
        pairs.push(pair);
    }
    Ok(pairs)
}

#[cfg(test)]
#[path = "terms_tests.rs"]
pub(crate) mod tests;
