//! Typed Computation failures and their mapping to the common Services errors.
//!
//! Callers: every Computation operation. A failure before acceptance or before a completion record is committed is
//! uncharged. Errors name categories only; they never carry source, result or diagnostic text.
use crate::modules::{messaging, services};

/// Why a Computation operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// A malformed field, identifier, record or price.
    Invalid,
    /// An unsupported service version, pricing model or runtime pair.
    Unsupported,
    /// The requester may not use this service here (policy or trust); it says nothing else.
    NotAvailable,
    /// A finite limit was reached: concurrency, size or capacity.
    Limit,
    /// A conflicting replay identifier or state.
    Conflict,
    /// The authorized finite credits cannot cover the maximum price.
    Insufficient,
    /// A durable read or write failed before commitment.
    Storage,
    /// The outcome may have been committed; recover through status, never retry blindly.
    Unknown,
    /// A required local dependency (runtime worker, clock) is unavailable.
    Unavailable,
}

impl From<messaging::Error> for Error {
    // Messaging's categories have identical meanings, so the reused pricing and file helpers map one to one.
    fn from(error: messaging::Error) -> Self {
        tracing::trace!("Mapping a Messaging helper error to Computation");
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
        tracing::trace!("Mapping a Computation error to Services");
        match error {
            Error::Invalid => Self::Invalid,
            Error::Unsupported => Self::Unsupported,
            Error::NotAvailable => Self::Denied,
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
        tracing::trace!("Mapping a Services error to Computation");
        match error {
            services::Error::Invalid => Self::Invalid,
            services::Error::Unsupported => Self::Unsupported,
            services::Error::Denied => Self::NotAvailable,
            services::Error::Limit | services::Error::Cancelled => Self::Limit,
            services::Error::Conflict => Self::Conflict,
            services::Error::Insufficient => Self::Insufficient,
            services::Error::Storage => Self::Storage,
            services::Error::Unavailable | services::Error::EvidenceUnavailable => {
                Self::Unavailable
            }
            _ => Self::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every category maps to the Services error with the same meaning, and back without inventing a success.
    #[test]
    fn categories_round_trip() {
        for e in [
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
            assert_eq!(Error::from(services::Error::from(e)), e);
        }
        assert_eq!(Error::from(services::Error::Cancelled), Error::Limit);
        assert_eq!(Error::from(messaging::Error::Storage), Error::Storage);
    }
}
