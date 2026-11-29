//! Canonical share paths (CR2SE Public File Sharing sections 3 and 5).
//!
//! Callers: manifest decoding and building, and extraction. A path is relative to the share root: one or more UTF-8
//! components of 1 to 255 bytes that are not `.` or `..` and hold no control character, slash or reverse solidus. Paths
//! order component by component in unsigned byte order, a shorter matching path first, and no path may repeat or be the
//! prefix of another, so a share never holds both a file and a directory of one name.
use crate::modules::file_sharing::error::Error;

/// Longest UTF-8 path component, in bytes.
pub const MAXIMUM_COMPONENT_BYTES: usize = 255;

/// A validated relative file path. Its ordering is the canonical file order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FilePath(Vec<String>);

impl FilePath {
    /// Validate components into a path.
    /// # Errors
    /// `Invalid` for no components or a component that breaks a rule above.
    pub fn new(components: Vec<String>) -> Result<Self, Error> {
        tracing::trace!("Validating a canonical share path");
        if components.is_empty() {
            return Err(Error::Invalid);
        }
        components
            .iter()
            .try_for_each(|c| component(c.as_bytes()).map(|_| ()))?;
        Ok(Self(components))
    }

    /// The components from the share root.
    pub fn components(&self) -> &[String] {
        &self.0
    }

    /// Whether this path is a proper prefix of `other`.
    pub fn is_prefix_of(&self, other: &Self) -> bool {
        other.0.len() > self.0.len() && other.0.starts_with(&self.0)
    }
}

/// One validated component from its raw bytes.
/// # Errors
/// `Invalid` for a length outside 1 to 255, invalid or non-shortest UTF-8, `.`, `..`, a control character (U+0000 to U+001F
/// or U+007F), a slash or a reverse solidus.
pub fn component(bytes: &[u8]) -> Result<&str, Error> {
    if bytes.is_empty() || bytes.len() > MAXIMUM_COMPONENT_BYTES {
        return Err(Error::Invalid);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error::Invalid)?;
    let forbidden = |b: u8| b < 0x20 || b == 0x7f || b == b'/' || b == b'\\';
    if text == "." || text == ".." || bytes.iter().any(|b| forbidden(*b)) {
        return Err(Error::Invalid);
    }
    Ok(text)
}

/// Require strictly ascending canonical order with no duplicate and no path that prefixes another.
/// # Errors
/// `Invalid` at the first violation. The input is never reordered.
pub fn check_order<'a>(paths: impl IntoIterator<Item = &'a FilePath>) -> Result<(), Error> {
    tracing::trace!("Checking the canonical order of share paths");
    let mut previous: Option<&FilePath> = None;
    for path in paths {
        // A path prefixing a later one sorts immediately before the first path under it, so neighbours suffice.
        if previous.is_some_and(|p| p >= path || p.is_prefix_of(path)) {
            return Err(Error::Invalid);
        }
        previous = Some(path);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A path from its components.
    pub(crate) fn path(components: &[&str]) -> FilePath {
        FilePath::new(components.iter().map(|c| c.to_string()).collect()).unwrap()
    }

    // The three distinct example paths are valid, and every forbidden component form is refused (FS-03).
    #[test]
    fn components_follow_every_rule() {
        for ok in [
            vec!["photo.jpg"],
            vec!["images", "photo.jpg"],
            vec!["Images", "ünïcode"],
        ] {
            assert!(FilePath::new(ok.iter().map(|c| c.to_string()).collect()).is_ok());
        }
        assert!(component(&[b'a'; 255]).is_ok());
        for bad in [
            &b""[..],
            b".",
            b"..",
            b"a/b",
            b"a\\b",
            b"a\0",
            b"tab\t",
            b"\x1f",
            b"\x7f",
            &[b'a'; 256],
            // Invalid, overlong and surrogate encodings.
            &[0xff],
            &[0xc0, 0xaf],
            &[0xed, 0xa0, 0x80],
        ] {
            assert_eq!(component(bad), Err(Error::Invalid), "{bad:?}");
        }
        assert_eq!(FilePath::new(vec![]), Err(Error::Invalid));
        assert!(component(b"...").is_ok());
    }

    // Order compares components as unsigned bytes with the shorter matching path first; duplicates and file-prefix
    // conflicts are refused.
    #[test]
    fn canonical_order_is_by_component_bytes() {
        let ordered = [
            path(&["A"]),
            path(&["a", "z"]),
            path(&["a b"]),
            path(&["b"]),
            path(&["é"]),
        ];
        assert_eq!(check_order(&ordered), Ok(()));
        // The component boundary orders ["a","z"] before ["a b"] although "a " sorts before "a/" as one string.
        assert!(ordered[1] < ordered[2]);
        let reversed = [path(&["b"]), path(&["a"])];
        assert_eq!(check_order(&reversed), Err(Error::Invalid));
        assert_eq!(
            check_order(&[path(&["a"]), path(&["a"])]),
            Err(Error::Invalid)
        );
        assert_eq!(
            check_order(&[path(&["a"]), path(&["a", "b"])]),
            Err(Error::Invalid)
        );
        assert_eq!(check_order(&[path(&["a", "b"]), path(&["a", "c"])]), Ok(()));
    }
}
