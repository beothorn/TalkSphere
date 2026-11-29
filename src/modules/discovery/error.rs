//! Typed Discovery failures and their mapping to the common Services errors.
//!
//! Callers: every Discovery operation, codec and check. A failure before durable commitment is uncharged. Errors name
//! categories only: they never carry identifiers, record bytes or peer text, and an unauthorized check is reported exactly like
//! an unknown placement so existence is not revealed.
use crate::modules::{messaging, services};

/// Why a Discovery operation, record validation or check failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// A malformed field, record, endpoint, cursor, signature or a field forbidden for the operation.
    Invalid,
    /// An unsupported service version, pricing model or record kind.
    Unsupported,
    /// The caller may not use the placement, or it is unknown: indistinguishable on purpose.
    NotAvailable,
    /// A configured finite limit was reached, including the result-limit rejection that protects tied records.
    Limit,
    /// A conflicting replay identifier or stale expectation.
    Conflict,
    /// The authorized finite credits cannot cover the operation.
    Insufficient,
    /// A durable write or read failed before commitment.
    Storage,
    /// An authorized retention check found the retained bytes unreadable (`discovery_record_unavailable`).
    RecordUnavailable,
    /// The outcome may have been committed; recover through status, never retry blindly.
    Unknown,
    /// A required local dependency (clock, entropy, signer) is unavailable.
    Unavailable,
}

impl From<messaging::Error> for Error {
    // Messaging's categories have identical meanings, so the reused port helpers map one to one.
    fn from(error: messaging::Error) -> Self {
        tracing::trace!("Mapping a Messaging helper error to Discovery");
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
    // Services reports a concealed denial as `Denied` (Peer Protocol `not_available`) and unreadable check evidence as
    // `EvidenceUnavailable`, which Peer Protocol encodes with the code of the checked family.
    fn from(error: Error) -> Self {
        tracing::trace!("Mapping a Discovery error to Services");
        match error {
            Error::Invalid => Self::Invalid,
            Error::Unsupported => Self::Unsupported,
            Error::NotAvailable => Self::Denied,
            Error::Limit => Self::Limit,
            Error::Conflict => Self::Conflict,
            Error::Insufficient => Self::Insufficient,
            Error::Storage => Self::Storage,
            Error::RecordUnavailable => Self::EvidenceUnavailable,
            Error::Unknown => Self::Unknown,
            Error::Unavailable => Self::Unavailable,
        }
    }
}

impl From<services::Error> for Error {
    // Map conservatively: anything that may have had an effect stays unknown, and a cancellation before effects is a refusal.
    fn from(error: services::Error) -> Self {
        tracing::trace!("Mapping a Services error to Discovery");
        match error {
            services::Error::Invalid => Self::Invalid,
            services::Error::Unsupported => Self::Unsupported,
            services::Error::Denied | services::Error::ShareUnavailable => Self::NotAvailable,
            services::Error::Limit | services::Error::Cancelled => Self::Limit,
            services::Error::Conflict => Self::Conflict,
            services::Error::Insufficient => Self::Insufficient,
            services::Error::Storage => Self::Storage,
            services::Error::EvidenceUnavailable => Self::RecordUnavailable,
            services::Error::Unknown => Self::Unknown,
            services::Error::Unavailable => Self::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every Discovery error maps to Services and back unchanged; the concealed denial travels as Services `Denied`.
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
            Error::RecordUnavailable,
            Error::Unknown,
            Error::Unavailable,
        ] {
            assert_eq!(Error::from(services::Error::from(error)), error);
        }
        assert_eq!(
            services::Error::from(Error::NotAvailable),
            services::Error::Denied
        );
        assert_eq!(
            services::Error::from(Error::RecordUnavailable),
            services::Error::EvidenceUnavailable
        );
        assert_eq!(Error::from(services::Error::Cancelled), Error::Limit);
    }

    // Messaging helper errors keep their category when reused ports report through Discovery.
    #[test]
    fn messaging_errors_keep_their_category() {
        assert_eq!(
            Error::from(messaging::Error::NotAvailable),
            Error::NotAvailable
        );
        assert_eq!(Error::from(messaging::Error::Unknown), Error::Unknown);
        assert_eq!(Error::from(messaging::Error::Storage), Error::Storage);
    }
}
