//! Typed Public File Sharing failures and their mapping to the common Services errors.
//!
//! Callers: every manifest, host, check and download operation. A failure before durable commitment is uncharged. Errors name
//! categories only: they never carry paths, content, identifiers or peer text.
use crate::modules::{messaging, services};

/// Why a Public File Sharing operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// A malformed field, path, manifest, record, range or cursor.
    Invalid,
    /// An unsupported service version or pricing model.
    Unsupported,
    /// The caller may not use the item; it says nothing about whether the share exists.
    NotAvailable,
    /// The provider does not host the complete share (`share_unavailable`), an uncharged pre-acceptance rejection.
    ShareUnavailable,
    /// A finite limit was reached.
    Limit,
    /// A conflicting replay identifier or state.
    Conflict,
    /// The authorized finite credits cannot cover the operation.
    Insufficient,
    /// A durable or filesystem read or write failed before commitment.
    Storage,
    /// The outcome may have been committed; recover through status, never retry blindly.
    Unknown,
    /// A required local dependency (clock, entropy, signer) is unavailable.
    Unavailable,
}

impl From<messaging::Error> for Error {
    // Messaging's categories have identical meanings, so the reused pricing and port helpers map one to one.
    fn from(error: messaging::Error) -> Self {
        tracing::trace!("Mapping a Messaging helper error to File Sharing");
        match error {
            messaging::Error::Invalid => Self::Invalid,
            messaging::Error::Unsupported => Self::Unsupported,
            messaging::Error::NotAvailable => Self::NotAvailable,
            messaging::Error::Limit => Self::Limit,
            messaging::Error::Conflict => Self::Conflict,
            messaging::Error::Insufficient => Self::Insufficient,
            messaging::Error::Storage => Self::Storage,
            messaging::Error::Unknown => Self::Unknown,
            messaging::Error::Unavailable => Self::Unavailable,
        }
    }
}

impl From<Error> for services::Error {
    // Services has no concealed-denial variant of its own: `Denied` travels as `not_available`.
    fn from(error: Error) -> Self {
        tracing::trace!("Mapping a File Sharing error to Services");
        match error {
            Error::Invalid => Self::Invalid,
            Error::Unsupported => Self::Unsupported,
            Error::NotAvailable | Error::ShareUnavailable => Self::Denied,
            Error::Limit => Self::Limit,
            Error::Conflict => Self::Conflict,
            Error::Insufficient => Self::Insufficient,
            Error::Storage => Self::Storage,
            Error::Unknown => Self::Unknown,
            Error::Unavailable => Self::Unavailable,
        }
    }
}

impl From<services::Error> for Error {
    // Map conservatively: anything that may have had an effect stays unknown, and a cancellation before effects is a refusal.
    fn from(error: services::Error) -> Self {
        tracing::trace!("Mapping a Services error to File Sharing");
        match error {
            services::Error::Invalid => Self::Invalid,
            services::Error::Unsupported => Self::Unsupported,
            services::Error::Denied => Self::NotAvailable,
            services::Error::Limit | services::Error::Cancelled => Self::Limit,
            services::Error::Conflict => Self::Conflict,
            services::Error::Insufficient => Self::Insufficient,
            services::Error::Storage | services::Error::EvidenceUnavailable => Self::Storage,
            services::Error::Unknown => Self::Unknown,
            services::Error::Unavailable => Self::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every category maps to Services and back, except the share rejection, which Services conceals until it has its own code.
    #[test]
    fn errors_round_trip_through_services() {
        for error in [
            Error::Invalid,
            Error::Unsupported,
            Error::NotAvailable,
            Error::Limit,
            Error::Conflict,
            Error::Insufficient,
            Error::Storage,
            Error::Unknown,
            Error::Unavailable,
        ] {
            assert_eq!(Error::from(services::Error::from(error)), error);
        }
        assert_eq!(
            services::Error::from(Error::ShareUnavailable),
            services::Error::Denied
        );
        assert_eq!(Error::from(messaging::Error::Storage), Error::Storage);
    }
}
