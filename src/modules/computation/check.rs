//! The requester's independent check: running the same input again locally and comparing result texts (CR2SE
//! Computation section 11).
//!
//! Callers: the `node-ctl compute-check` command. The original provider is never contacted or paid, and nothing is
//! refunded. Only two `result` outcomes can be compared; any other combination, or a runtime this node does not have, is
//! inconclusive. A difference is a failure only when the requester says the source is deterministic. A pass proves byte
//! agreement of two result texts, not the billed duration or the program's safety.
use super::{
    completion::{Completion, Outcome, outcome_of},
    input::Input,
    runtime::{self, launcher::Executor, worker::Request},
};

/// The verdict of a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Both results are the same bytes.
    Pass,
    /// The results differ and the source is deterministic.
    Fail,
    /// Nothing can be concluded.
    Inconclusive,
}

impl Verdict {
    /// The specification's name for the verdict.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Inconclusive => "inconclusive",
        }
    }
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// The verdict.
    pub verdict: Verdict,
    /// The local outcome, or `None` when the runtime is missing or the local worker failed.
    pub checked: Option<Outcome>,
}

/// Run `input` once on `executor` with the same time limit and compare with the provider's `original` completion.
/// `result_bytes` bounds the local result text and `memory_bytes` the local worker's address space; `deterministic` is the
/// requester's own judgment about the source.
pub fn check(
    executor: &dyn Executor,
    input: &Input,
    original: &Completion,
    deterministic: bool,
    result_bytes: u64,
    memory_bytes: u64,
) -> Check {
    tracing::trace!("Checking a Computation result by local re-execution");
    let inconclusive = |checked| Check {
        verdict: Verdict::Inconclusive,
        checked,
    };
    if !runtime::installed().contains(&input.pair) {
        return inconclusive(None);
    }
    let request = Request::new(&input.source, result_bytes, memory_bytes, input.limit_ms);
    let observation = executor.run(&request, input.limit_ms);
    let checked = outcome_of(&observation.event, result_bytes);
    let (Outcome::Result(original_text), Some(Outcome::Result(checked_text))) =
        (&original.outcome, &checked)
    else {
        return inconclusive(checked);
    };
    let verdict = if original_text.as_bytes() == checked_text.as_bytes() {
        Verdict::Pass
    } else if deterministic {
        Verdict::Fail
    } else {
        Verdict::Inconclusive
    };
    Check { verdict, checked }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::computation::{
        runtime::{
            engine::Evaluation,
            launcher::{Event, Observation},
            pair::RuntimePair,
        },
        terms::tests::terms,
    };
    use std::time::Duration;

    // An executor that reports one fixed event.
    struct Fixed(Event);

    impl Executor for Fixed {
        // Report the fixed event after one millisecond.
        fn run(&self, _: &Request, _: u64) -> Observation {
            Observation {
                event: self.0.clone(),
                elapsed: Duration::from_millis(1),
            }
        }
    }

    // A provider completion with `outcome`.
    fn completion(outcome: Outcome) -> Completion {
        Completion {
            outcome,
            billed_ms: 1,
            price: terms().price_for(1).unwrap(),
        }
    }

    // The checked input.
    fn input() -> Input {
        Input {
            pair: runtime::installed().remove(0),
            source: "6*7".into(),
            limit_ms: 60_000,
        }
    }

    // CO-10: equal results pass; different results fail only when deterministic; a provider error, a local time limit, a
    // local failure and a missing runtime are inconclusive.
    #[test]
    fn the_check_matrix() {
        let result = |text: &str| Outcome::Result(text.into());
        let evaluated = |text: &str| Event::Evaluated(Evaluation::Result(text.into()));
        let cases = [
            (result("42"), evaluated("42"), true, Verdict::Pass),
            (result("42"), evaluated("43"), true, Verdict::Fail),
            (result("42"), evaluated("43"), false, Verdict::Inconclusive),
            (
                result("42"),
                Event::LimitReached,
                false,
                Verdict::Inconclusive,
            ),
            (
                Outcome::ExecutionError(None),
                evaluated("42"),
                true,
                Verdict::Inconclusive,
            ),
            (result("42"), Event::Failed, true, Verdict::Inconclusive),
        ];
        for (original, local, deterministic, expected) in cases {
            let found = check(
                &Fixed(local),
                &input(),
                &completion(original),
                deterministic,
                16,
                1 << 30,
            );
            assert_eq!(found.verdict, expected);
        }
        let missing = Input {
            pair: RuntimePair::new("python", "3.12").unwrap(),
            ..input()
        };
        let found = check(
            &Fixed(evaluated("42")),
            &missing,
            &completion(result("42")),
            true,
            16,
            1 << 30,
        );
        assert_eq!(
            found,
            Check {
                verdict: Verdict::Inconclusive,
                checked: None
            }
        );
        assert_eq!(
            [Verdict::Pass, Verdict::Fail, Verdict::Inconclusive].map(Verdict::name),
            ["pass", "fail", "inconclusive"]
        );
    }
}
