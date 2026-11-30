//! One evaluation of JavaScript source with the Boa engine (CR2SE Computation section 2).
//!
//! Callers: the worker process, and tests. The source is evaluated as a script; its completion value is converted with the
//! ECMAScript `String` operation, which may run requester code (a `toString` method) and is therefore part of the
//! computation. The engine has no file, network, timer or process facilities: only the ECMAScript standard library.
//! A result text longer than the offering's bound is reported as such, never returned. A JavaScript string that is not
//! valid Unicode (a lone surrogate) cannot become UTF-8 result text and is reported as a language-level error.
use boa_engine::{Context, Source};

/// Longest diagnostic kept, in bytes; longer text is truncated at a character boundary.
pub const MAXIMUM_DIAGNOSTIC_BYTES: usize = 1024;

/// How one evaluation ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Evaluation {
    /// The result text, at most the requested bound.
    Result(String),
    /// A language-level error, with an untrusted diagnostic.
    Error(Option<String>),
    /// The result text was longer than the bound.
    TooLarge,
}

/// Evaluate `source` and convert its value to text no longer than `result_bytes`.
pub fn evaluate(source: &str, result_bytes: u64) -> Evaluation {
    tracing::trace!("Evaluating a Computation source");
    let mut context = Context::default();
    let value = match context.eval(Source::from_bytes(source)) {
        Ok(value) => value,
        Err(error) => return Evaluation::Error(Some(truncate(&error.to_string()))),
    };
    let text = match value.to_string(&mut context) {
        Ok(text) => text,
        Err(error) => return Evaluation::Error(Some(truncate(&error.to_string()))),
    };
    let Ok(text) = text.to_std_string() else {
        return Evaluation::Error(Some("the result is not valid Unicode text".into()));
    };
    if text.len() as u64 > result_bytes {
        return Evaluation::TooLarge;
    }
    Evaluation::Result(text)
}

/// `text` cut to at most [`MAXIMUM_DIAGNOSTIC_BYTES`] at a character boundary.
pub fn truncate(text: &str) -> String {
    let mut end = text.len().min(MAXIMUM_DIAGNOSTIC_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The specification's example and the fixture: `1+1` is "2", the CO fixture "42"; an empty source is "undefined".
    #[test]
    fn values_convert_with_the_string_operation() {
        assert_eq!(evaluate("1+1", 100), Evaluation::Result("2".into()));
        assert_eq!(evaluate("6*7", 100), Evaluation::Result("42".into()));
        assert_eq!(evaluate("", 100), Evaluation::Result("undefined".into()));
        assert_eq!(
            evaluate("'é'.repeat(2)", 100),
            Evaluation::Result("éé".into())
        );
        assert_eq!(
            evaluate("[1,[2,3]]", 100),
            Evaluation::Result("1,2,3".into())
        );
        assert_eq!(
            evaluate("({toString() { return 'mine' }})", 100),
            Evaluation::Result("mine".into())
        );
    }

    // Syntax errors, thrown values and a throwing conversion are language-level errors with a diagnostic; a lone surrogate
    // is an error too; a result one byte over the bound is too large and exactly at it is returned.
    #[test]
    fn errors_and_bounds() {
        assert!(matches!(evaluate("1 +", 100), Evaluation::Error(Some(_))));
        assert!(
            matches!(evaluate("throw new Error('boom')", 100), Evaluation::Error(Some(d)) if d.contains("boom"))
        );
        assert!(matches!(
            evaluate("({toString() { throw 1 }})", 100),
            Evaluation::Error(_)
        ));
        assert!(matches!(evaluate("'\\uD800'", 100), Evaluation::Error(_)));
        assert_eq!(
            evaluate("'x'.repeat(16)", 16),
            Evaluation::Result("x".repeat(16))
        );
        assert_eq!(evaluate("'x'.repeat(17)", 16), Evaluation::TooLarge);
    }

    // No host facility is reachable: there is no require, process, fetch, file or timer API.
    #[test]
    fn no_host_facilities_exist() {
        for name in [
            "require",
            "process",
            "fetch",
            "setTimeout",
            "Deno",
            "XMLHttpRequest",
            "import.meta",
        ] {
            let source = format!("typeof {name}");
            match evaluate(&source, 100) {
                Evaluation::Result(text) => assert_eq!(text, "undefined", "{name}"),
                Evaluation::Error(_) => {}
                Evaluation::TooLarge => panic!("{name}"),
            }
        }
    }

    // Diagnostics are cut at a character boundary.
    #[test]
    fn diagnostics_are_truncated() {
        let long = "é".repeat(MAXIMUM_DIAGNOSTIC_BYTES);
        let cut = truncate(&long);
        assert!(cut.len() <= MAXIMUM_DIAGNOSTIC_BYTES && cut.chars().all(|c| c == 'é'));
    }
}
