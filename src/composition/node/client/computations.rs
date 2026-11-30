//! The client's kept computations: the input each paid computation ran and the record it returned, for later checks.
//!
//! Callers: the `compute` command, which keeps every validated completion, and `compute-check`, which re-runs one locally
//! (CR2SE Computation section 11: the requester retains the original input and completion if it may check later; the
//! provider need not). Entries are kept in a [`Durable`] list, oldest evicted first when full. Source, results and
//! diagnostics are the requester's own data and peer text: they are stored and printed, never interpreted.
use super::durable::{CatalogError, Durable};
use crate::modules::{
    computation::{
        completion::{Completion, Outcome},
        input::Input,
        runtime::pair::RuntimePair,
    },
    identity::{api::IdentityId, text},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Most computations kept for checks.
pub const MAXIMUM_KEPT: usize = 32;
/// Largest catalog file: every kept computation at the profile's 64 KiB source and result, with room for escaping.
const MAXIMUM_FILE_BYTES: u64 = 16 * 1_048_576;

/// One paid computation kept for a later check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The operation identifier printed by `compute`: 32 lowercase hex characters.
    pub operation: String,
    /// The provider that ran it.
    pub provider: IdentityId,
    /// The exact input sent.
    pub input: Input,
    /// The validated completion record returned.
    pub record: Completion,
    /// The provider's result bound, which a local check applies too.
    pub result_bytes: u64,
}

/// The durable kept computations of one identity.
pub struct Computations {
    kept: Durable<Kept>,
    work: PathBuf,
}

impl Computations {
    /// Open the catalog `computations.json` in `dir` for `owner`; local checks run their workers in `dir/work`.
    /// # Errors
    /// As [`Durable::open`].
    pub fn open(dir: &Path, owner: IdentityId) -> Result<Self, CatalogError> {
        tracing::trace!("Opening the kept computations");
        Ok(Self {
            kept: Durable::open(
                &dir.join("computations.json"),
                owner,
                MAXIMUM_KEPT,
                MAXIMUM_FILE_BYTES,
                encode,
                decode,
            )?,
            work: dir.join("work"),
        })
    }

    /// Keep a computation, evicting the oldest when full; keeping an operation again replaces it.
    /// # Errors
    /// `Full` when the entry alone exceeds the file bound, or `Write`.
    pub fn keep(&self, kept: Kept) -> Result<(), CatalogError> {
        tracing::trace!("Keeping a computation for later checks");
        self.kept.update(|entries| {
            entries.retain(|entry| entry.operation != kept.operation);
            if entries.len() >= MAXIMUM_KEPT {
                entries.remove(0);
            }
            entries.push(kept);
            Ok(())
        })
    }

    /// The kept computation of `operation`, if any.
    pub fn get(&self, operation: &str) -> Option<Kept> {
        self.kept
            .list()
            .into_iter()
            .find(|entry| entry.operation == operation)
    }

    /// The directory local check workers run in.
    pub fn work_dir(&self) -> &Path {
        &self.work
    }
}

// The stored form of one entry.
fn encode(kept: &Kept) -> Value {
    let (outcome, result, diagnostic) = match &kept.record.outcome {
        Outcome::Result(text) => ("result", Some(text), None),
        Outcome::TimeLimitReached => ("timeLimitReached", None, None),
        Outcome::ExecutionError(diagnostic) => ("executionError", None, diagnostic.as_ref()),
    };
    json!({
        "operation": kept.operation,
        "provider": text::format(kept.provider),
        "language": kept.input.pair.language,
        "languageVersion": kept.input.pair.version,
        "source": kept.input.source,
        "maxExecutionMilliseconds": kept.input.limit_ms,
        "outcome": outcome,
        "result": result,
        "diagnostic": diagnostic,
        "billedMilliseconds": kept.record.billed_ms,
        "price": kept.record.price,
        "maximumResultBytes": kept.result_bytes,
    })
}

// One stored entry, strictly.
fn decode(value: &Value) -> Option<Kept> {
    let text_of = |name: &str| value[name].as_str();
    let number = |name: &str| value[name].as_u64();
    let operation = text_of("operation").filter(|o| valid_operation(o))?;
    let optional = |name: &str| match &value[name] {
        Value::Null => Some(None),
        Value::String(text) => Some(Some(text.clone())),
        _ => None,
    };
    let outcome = match text_of("outcome")? {
        "result" => Outcome::Result(optional("result")??),
        "timeLimitReached" => Outcome::TimeLimitReached,
        "executionError" => Outcome::ExecutionError(optional("diagnostic")?),
        _ => return None,
    };
    Some(Kept {
        operation: operation.to_string(),
        provider: text::parse(text_of("provider")?).ok()?,
        input: Input {
            pair: RuntimePair::new(text_of("language")?, text_of("languageVersion")?)?,
            source: text_of("source")?.to_string(),
            limit_ms: number("maxExecutionMilliseconds")?,
        },
        record: Completion {
            outcome,
            billed_ms: number("billedMilliseconds")?,
            price: number("price")?,
        },
        result_bytes: number("maximumResultBytes")?,
    })
}

/// Whether `operation` is a well-formed operation identifier: 32 lowercase hex characters.
pub fn valid_operation(operation: &str) -> bool {
    operation.len() == 32
        && operation
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::computation::runtime;

    // A unique owner-only directory for one case.
    fn dir(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "talksphere-computations-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    // A kept computation with operation number `n` and `outcome`.
    fn kept(n: u8, outcome: Outcome) -> Kept {
        Kept {
            operation: format!("{n:032x}"),
            provider: IdentityId([2; 32]),
            input: Input {
                pair: runtime::installed().remove(0),
                source: "6*7 // \"quoted\"\n".into(),
                limit_ms: 1000,
            },
            record: Completion {
                outcome,
                billed_ms: 3,
                price: 1,
            },
            result_bytes: 16,
        }
    }

    // Every outcome survives a reopen; keeping one again replaces it; the oldest is evicted when full; another owner's
    // file and a malformed entry are refused.
    #[test]
    fn kept_computations_survive_and_stay_bounded() {
        let path = dir("kept");
        let owner = IdentityId([1; 32]);
        let store = Computations::open(&path, owner).unwrap();
        let outcomes = [
            Outcome::Result("42".into()),
            Outcome::TimeLimitReached,
            Outcome::ExecutionError(None),
            Outcome::ExecutionError(Some("boom".into())),
        ];
        for (n, outcome) in outcomes.iter().enumerate() {
            store.keep(kept(n as u8, outcome.clone())).unwrap();
        }
        store.keep(kept(0, Outcome::Result("43".into()))).unwrap();
        let reopened = Computations::open(&path, owner).unwrap();
        assert_eq!(
            reopened.get(&format!("{:032x}", 0)),
            Some(kept(0, Outcome::Result("43".into())))
        );
        assert_eq!(
            reopened.get(&format!("{:032x}", 3)),
            Some(kept(3, outcomes[3].clone()))
        );
        assert_eq!(reopened.work_dir(), path.join("work"));
        for n in 10..(10 + MAXIMUM_KEPT as u8) {
            reopened.keep(kept(n, Outcome::TimeLimitReached)).unwrap();
        }
        assert_eq!(reopened.get(&format!("{:032x}", 1)), None);
        assert!(Computations::open(&path, IdentityId([9; 32])).is_err());
        let mut bad = encode(&kept(1, Outcome::TimeLimitReached));
        bad["outcome"] = "finished".into();
        assert_eq!(decode(&bad), None);
        bad["outcome"] = "result".into();
        assert_eq!(decode(&bad), None);
        let _ = std::fs::remove_dir_all(&path);
    }

    // Operation identifiers are exactly 32 lowercase hex characters.
    #[test]
    fn operation_identifiers_are_checked() {
        assert!(valid_operation(&"a1".repeat(16)));
        assert!(!valid_operation(&"A1".repeat(16)));
        assert!(!valid_operation("a1"));
    }
}
