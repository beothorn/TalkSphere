//! Typed Public Feeds failures and their mapping to the common Services errors.
//!
//! Callers: every feed operation. A failure before durable commitment is uncharged. Errors name categories only: they never carry message text,
//! identifiers, attachment bytes or peer text.
use crate::modules::{messaging, services};

/// Why a feed validation or operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// A malformed field, value, length, signature, selector or cursor.
    Invalid,
    /// An unsupported service version, pricing model or selector.
    Unsupported,
    /// The feed, message or request is unknown or not available: indistinguishable on purpose.
    NotAvailable,
    /// A configured finite limit was exceeded.
    Limit,
    /// A duplicate message ID with different bytes.
    Conflict,
    /// A durable write or read failed; nothing was exposed.
    Storage,
    /// A required local dependency (clock, entropy or signer) is unavailable.
    Unavailable,
}

impl From<messaging::Error> for Error {
    // Messaging's categories have identical meanings, so reused ports map one to one; effect-possible failures stay storage failures.
    fn from(error: messaging::Error) -> Self {
        tracing::trace!("Mapping a Messaging helper error to Public Feeds");
        match error {
            messaging::Error::Invalid => Self::Invalid,
            messaging::Error::Unsupported => Self::Unsupported,
            messaging::Error::NotAvailable => Self::NotAvailable,
            messaging::Error::Limit => Self::Limit,
            messaging::Error::Conflict => Self::Conflict,
            messaging::Error::Unavailable => Self::Unavailable,
            messaging::Error::Insufficient
            | messaging::Error::Storage
            | messaging::Error::Unknown => Self::Storage,
        }
    }
}

impl From<crate::modules::hosted_publications::Error> for Error {
    // Hosted publication failures keep their meaning.
    fn from(error: crate::modules::hosted_publications::Error) -> Self {
        tracing::trace!("Mapping a hosted publication error to Public Feeds");
        Self::from(messaging::Error::from(error))
    }
}

impl From<Error> for services::Error {
    // Services has no concealed-denial variant of its own: it is `Denied`, which Peer Protocol reports as not_available.
    fn from(error: Error) -> Self {
        tracing::trace!("Mapping a Public Feeds error to Services");
        match error {
            Error::Invalid => Self::Invalid,
            Error::Unsupported => Self::Unsupported,
            Error::NotAvailable => Self::Denied,
            Error::Limit => Self::Limit,
            Error::Conflict => Self::Conflict,
            Error::Storage => Self::Storage,
            Error::Unavailable => Self::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every category maps to the matching Services error and the concealed denial becomes `Denied`.
    #[test]
    fn errors_map_to_services() {
        assert_eq!(
            services::Error::from(Error::Invalid),
            services::Error::Invalid
        );
        assert_eq!(
            services::Error::from(Error::NotAvailable),
            services::Error::Denied
        );
        assert_eq!(
            services::Error::from(Error::Conflict),
            services::Error::Conflict
        );
        assert_eq!(
            services::Error::from(Error::Storage),
            services::Error::Storage
        );
        assert_eq!(Error::from(messaging::Error::Insufficient), Error::Storage);
        assert_eq!(Error::from(messaging::Error::Limit), Error::Limit);
    }
}
