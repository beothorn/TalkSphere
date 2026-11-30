//! Runtime pairs: a language identifier and an exact language version (CR2SE Computation section 2).
//!
//! Callers: offering validation, input validation, the provider's runtime table and the local check. A language is a
//! non-empty lowercase ASCII identifier of letters, digits, full stops, hyphens and underscores that begins with a letter
//! or digit; a version is any non-empty UTF-8 string. Both are compared byte for byte: a version is never interpreted as a
//! nearby one.

/// One `(language, languageVersion)` pair.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuntimePair {
    /// Lowercase language identifier, for example `javascript`.
    pub language: String,
    /// Exact advertised version, for example `ECMAScript 2024`.
    pub version: String,
}

impl RuntimePair {
    /// A pair from its parts, when the language identifier is valid and the version non-empty.
    pub fn new(language: &str, version: &str) -> Option<Self> {
        (valid_language(language) && !version.is_empty()).then(|| Self {
            language: language.to_string(),
            version: version.to_string(),
        })
    }
}

/// Whether `language` has the identifier syntax of section 2.
pub fn valid_language(language: &str) -> bool {
    let mut bytes = language.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && bytes.all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Identifiers start with a letter or digit and continue with lowercase letters, digits, dots, hyphens and underscores;
    // uppercase, non-ASCII, whitespace, other punctuation and empty strings are refused.
    #[test]
    fn language_identifiers_follow_the_syntax() {
        for good in ["javascript", "python", "lua", "9lang", "a.b-c_d", "x"] {
            assert!(valid_language(good), "{good}");
        }
        for bad in [
            "",
            "JavaScript",
            "java script",
            "-js",
            ".js",
            "_js",
            "jávascript",
            "js!",
            "js/2",
        ] {
            assert!(!valid_language(bad), "{bad}");
        }
        assert!(RuntimePair::new("javascript", "").is_none());
        assert_eq!(
            RuntimePair::new("lua", "5.4.7").map(|p| p.version),
            Some("5.4.7".into())
        );
    }
}
