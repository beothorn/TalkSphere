// Completion record tests: outcome selection from observations (CO-03 to CO-06, CO-07A) and record validation (CO-07).
use super::*;
use crate::modules::computation::{
    runtime::{self, engine::Evaluation},
    terms::tests::{PROVIDER, source, terms, try_offering},
};

// The accepted input: a 60 s limit.
fn input() -> Input {
    Input {
        pair: runtime::installed().remove(0),
        source: "6*7".into(),
        limit_ms: 60_000,
    }
}

// An observation of `event` after `micros` microseconds.
fn seen(event: Event, micros: u64) -> Observation {
    Observation {
        event,
        elapsed: Duration::from_micros(micros),
    }
}

// Terms whose results are at most 16 bytes.
fn small() -> Terms {
    let mut o = source();
    o["info"]["maximumResultBytes"] = 16.into();
    Terms::parse(&try_offering(o).unwrap(), PROVIDER).unwrap()
}

// CO-03, CO-04 and CO-05: a result at 1200.1 ms bills 1201 ms for 2 credits; 0.1 ms and 0 ms bill 1 ms for 1 credit; a
// language error at 1201 ms is a billed execution error.
#[test]
fn results_and_errors_bill_measured_time() {
    let (t, i) = (terms(), input());
    let result = |text: &str| Event::Evaluated(Evaluation::Result(text.into()));
    let found = Completion::from_observation(&t, &i, &seen(result("42"), 1_200_100)).unwrap();
    assert_eq!(
        found,
        Completion {
            outcome: Outcome::Result("42".into()),
            billed_ms: 1201,
            price: 2
        }
    );
    for micros in [100, 0] {
        let found = Completion::from_observation(&t, &i, &seen(result("42"), micros)).unwrap();
        assert_eq!((found.billed_ms, found.price), (1, 1));
    }
    let error = Event::Evaluated(Evaluation::Error(Some("SyntaxError".into())));
    let found = Completion::from_observation(&t, &i, &seen(error, 1_201_000)).unwrap();
    assert_eq!(
        found,
        Completion {
            outcome: Outcome::ExecutionError(Some("SyntaxError".into())),
            billed_ms: 1201,
            price: 2
        }
    );
}

// CO-06: a reached limit bills the limit at the maximum price even when observed late; a worker failure is not a
// completion but an uncharged service failure (CO-08).
#[test]
fn limits_and_failures() {
    let (t, i) = (terms(), input());
    for micros in [60_000_000, 65_000_000, 0] {
        let found =
            Completion::from_observation(&t, &i, &seen(Event::LimitReached, micros)).unwrap();
        assert_eq!(
            found,
            Completion {
                outcome: Outcome::TimeLimitReached,
                billed_ms: 60_000,
                price: 60
            }
        );
    }
    let late = Event::Evaluated(Evaluation::Result("42".into()));
    assert_eq!(
        Completion::from_observation(&t, &i, &seen(late, 70_000_000))
            .unwrap()
            .billed_ms,
        60_000
    );
    assert_eq!(
        Completion::from_observation(&t, &i, &seen(Event::Failed, 5)),
        Err(Error::Unavailable)
    );
}

// CO-07A: a 16-byte result is a result; 17 bytes or a worker's too-large report become a billed execution error.
#[test]
fn oversized_results_are_execution_errors() {
    let (t, i) = (small(), input());
    let result = |n: usize| Event::Evaluated(Evaluation::Result("x".repeat(n)));
    let found = Completion::from_observation(&t, &i, &seen(result(16), 1000)).unwrap();
    assert_eq!(found.outcome, Outcome::Result("x".repeat(16)));
    for event in [result(17), Event::Evaluated(Evaluation::TooLarge)] {
        let found = Completion::from_observation(&t, &i, &seen(event, 1_200_100)).unwrap();
        assert_eq!(
            found,
            Completion {
                outcome: Outcome::ExecutionError(Some(TOO_LARGE.into())),
                billed_ms: 1201,
                price: 2
            }
        );
    }
    let record = Completion {
        outcome: Outcome::Result("x".repeat(17)),
        billed_ms: 1,
        price: 1,
    };
    assert_eq!(
        Completion::parse(&record.value(), &t, &i),
        Err(Error::Invalid)
    );
}

// CO-07: every outcome round-trips, an empty result and an extension field are valid, and each mutated record is refused.
#[test]
fn records_are_validated() {
    let (t, i) = (terms(), input());
    let records = [
        Completion {
            outcome: Outcome::Result(String::new()),
            billed_ms: 1201,
            price: 2,
        },
        Completion {
            outcome: Outcome::TimeLimitReached,
            billed_ms: 60_000,
            price: 60,
        },
        Completion {
            outcome: Outcome::ExecutionError(None),
            billed_ms: 1,
            price: 1,
        },
        Completion {
            outcome: Outcome::ExecutionError(Some("e".into())),
            billed_ms: 1,
            price: 1,
        },
    ];
    for record in &records {
        assert_eq!(
            Completion::parse(&record.value(), &t, &i).as_ref(),
            Ok(record)
        );
    }
    let with = |record: &Completion, name: &str, value: Value| {
        let Value::Object(mut fields) = record.value() else {
            unreachable!()
        };
        fields.retain(|(n, _)| n != name);
        fields.push((name.into(), value));
        Value::Object(fields)
    };
    let text = |s: &str| Value::String(s.into());
    let [result, limit, error, _] = &records;
    assert!(Completion::parse(&with(result, "x-extension", text("ok")), &t, &i).is_ok());
    let refused = [
        with(result, "outcome", text("finished")),
        with(result, "outcome", text("")),
        Value::Object(vec![
            ("outcome".into(), text("result")),
            ("billedMilliseconds".into(), Value::Uint64(1)),
            ("price".into(), Value::Uint64(1)),
        ]),
        with(result, "diagnostic", text("d")),
        with(error, "result", text("r")),
        with(limit, "result", text("r")),
        with(limit, "diagnostic", text("d")),
        with(limit, "billedMilliseconds", Value::Uint64(59_999)),
        with(result, "billedMilliseconds", Value::Uint64(0)),
        with(result, "billedMilliseconds", Value::Uint64(60_001)),
        with(result, "price", Value::Uint64(3)),
        with(limit, "price", Value::Uint64(61)),
        with(result, "price", Value::Uint32(2)),
        text("not an object"),
    ];
    for value in refused {
        assert_eq!(
            Completion::parse(&value, &t, &i),
            Err(Error::Invalid),
            "{value:?}"
        );
    }
}
