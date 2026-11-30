//! The invocation input and its validation before acceptance (CR2SE Computation section 8).
//!
//! Callers: the requester client, the provider's assessment and the local check. The input names one runtime pair, the
//! UTF-8 source and the requested time limit. Before acceptance the provider requires a valid language identifier, an
//! advertised and installed pair, a source within both the offering's and the local bound, a limit within the offering's
//! range and a representable maximum price. Nothing is executed during validation.
use super::{error::Error, runtime::pair::RuntimePair, terms::Terms};
use crate::modules::services::{
    fields::{Fields, Out},
    value::Value,
};

/// One validated request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    /// The selected runtime pair.
    pub pair: RuntimePair,
    /// The source to evaluate.
    pub source: String,
    /// The requested maximum execution time, in milliseconds.
    pub limit_ms: u64,
}

impl Input {
    /// Decode an invocation input: `language`, `languageVersion`, `source` and `maxExecutionMilliseconds`. Unknown fields
    /// follow the Services compatible-extension rule and are ignored.
    /// # Errors
    /// `Invalid` for a missing or mistyped field, a malformed language or an empty version.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        tracing::trace!("Decoding a Computation input");
        let f = Fields::new(value)?;
        let pair = RuntimePair::new(f.text("language")?, f.text("languageVersion")?)
            .ok_or(Error::Invalid)?;
        Ok(Self {
            pair,
            source: f.text("source")?.to_string(),
            limit_ms: f.u64("maxExecutionMilliseconds")?,
        })
    }

    /// Encode as an invocation input value.
    pub fn value(&self) -> Value {
        let mut out = Out::new();
        out.text("language", &self.pair.language);
        out.text("languageVersion", &self.pair.version);
        out.text("source", &self.source);
        out.u64("maxExecutionMilliseconds", self.limit_ms);
        out.finish()
    }

    /// Check the input against the offering and this node's `installed` runtimes and `local_source_bytes` bound, returning
    /// the maximum price.
    /// # Errors
    /// `Unsupported` for a pair that is not advertised or not installed; `Limit` for a source above either bound; `Invalid`
    /// for a limit outside the range; `Limit` when the maximum price overflows.
    pub fn check(
        &self,
        terms: &Terms,
        installed: &[RuntimePair],
        local_source_bytes: u64,
    ) -> Result<u64, Error> {
        tracing::trace!("Validating a Computation input before acceptance");
        let maximum = self.fits(terms)?;
        if !installed.contains(&self.pair) {
            return Err(Error::Unsupported);
        }
        if self.source.len() as u64 > local_source_bytes {
            return Err(Error::Limit);
        }
        Ok(maximum)
    }

    /// Check the input against the offering alone, as a requester does, returning the maximum price.
    /// # Errors
    /// `Unsupported` for a pair the offering does not advertise; `Limit` for a source above its bound or a maximum price
    /// that overflows; `Invalid` for a limit outside its range.
    pub fn fits(&self, terms: &Terms) -> Result<u64, Error> {
        tracing::trace!("Checking a Computation input against the offering");
        if !terms.offers(&self.pair) {
            return Err(Error::Unsupported);
        }
        if self.source.len() as u64 > terms.maximum_source_bytes {
            return Err(Error::Limit);
        }
        terms.maximum_price(self.limit_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::computation::{runtime, terms::tests::terms};

    // A valid request.
    fn input() -> Input {
        Input {
            pair: runtime::installed().remove(0),
            source: "6*7".into(),
            limit_ms: 60_000,
        }
    }

    // CO-01: the exact advertised pair is accepted with its maximum price; an unadvertised version, a case-changed or
    // malformed language, a source beyond either bound and a limit outside the range are refused; empty source is
    // accepted because the runtime defines its value, and an unknown extension field is ignored.
    #[test]
    fn inputs_are_validated_before_acceptance() {
        let (t, installed) = (terms(), runtime::installed());
        assert_eq!(input().check(&t, &installed, 1 << 20), Ok(60));
        assert_eq!(Input::parse(&input().value()), Ok(input()));
        let version = Input {
            pair: RuntimePair::new("javascript", "ECMAScript 2023").unwrap(),
            ..input()
        };
        assert_eq!(
            version.check(&t, &installed, 1 << 20),
            Err(Error::Unsupported)
        );
        let mut cased = input().value();
        if let Value::Object(fields) = &mut cased {
            fields[0].1 = Value::String("JavaScript".into());
        }
        assert_eq!(Input::parse(&cased), Err(Error::Invalid));
        assert_eq!(input().check(&t, &[], 1 << 20), Err(Error::Unsupported));
        assert_eq!(input().check(&t, &installed, 2), Err(Error::Limit));
        for limit_ms in [0, 60_001] {
            assert_eq!(
                Input {
                    limit_ms,
                    ..input()
                }
                .check(&t, &installed, 1 << 20),
                Err(Error::Invalid)
            );
        }
        let empty = Input {
            source: String::new(),
            ..input()
        };
        assert_eq!(empty.check(&t, &installed, 1 << 20), Ok(60));
        let mut extra = input().value();
        if let Value::Object(fields) = &mut extra {
            fields.push(("operation".into(), Value::String("x".into())));
        }
        assert_eq!(Input::parse(&extra), Ok(input()));
    }
}
