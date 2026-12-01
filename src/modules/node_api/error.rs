//! Node API failure codes and the error every operation returns.
//!
//! Callers: every operation and the session loop. The codes are the CR2SE peer failure codes plus the Node API's own
//! (CR2SE Node API "Cancellation, errors, and lifecycle"). Messages are fixed text chosen here: they never echo a token,
//! a client value, a peer's text or another session's data, and no client may base behavior on them.
use crate::modules::peer_protocol::failure::Code as Failure;

/// A Node API failure code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// A malformed field or value.
    InvalidRequest,
    /// No installed capability matches.
    Unsupported,
    /// The thing asked for is not available (concealed refusal).
    NotAvailable,
    /// The caller is not authorized.
    NotAuthorized,
    /// The peer's terms changed since selection.
    TermsChanged,
    /// The quote is above the caller's bound or from another issuer.
    PriceRejected,
    /// Not enough credits.
    InsufficientCredits,
    /// A bound or quota was reached.
    ResourceLimit,
    /// The request conflicts with current state, such as closing a pinned blob.
    Conflict,
    /// The node failed internally.
    InternalError,
    /// The operation is not part of version 1.
    UnknownOperation,
    /// The session asked for another API version.
    UnsupportedVersion,
    /// A blob or connection handle this session does not own.
    InvalidHandle,
    /// The request was cancelled before any accepted effect.
    Cancelled,
    /// The remote effect may have committed; nothing is retried.
    OutcomeUnknown,
}

impl Code {
    /// The wire spelling.
    pub fn wire(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::Unsupported => "unsupported",
            Self::NotAvailable => "not_available",
            Self::NotAuthorized => "not_authorized",
            Self::TermsChanged => "terms_changed",
            Self::PriceRejected => "price_rejected",
            Self::InsufficientCredits => "insufficient_credits",
            Self::ResourceLimit => "resource_limit",
            Self::Conflict => "conflict",
            Self::InternalError => "internal_error",
            Self::UnknownOperation => "unknown_operation",
            Self::UnsupportedVersion => "unsupported_version",
            Self::InvalidHandle => "invalid_handle",
            Self::Cancelled => "cancelled",
            Self::OutcomeUnknown => "outcome_unknown",
        }
    }
}

/// An operation failure: a code and a fixed diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiError {
    /// The machine code.
    pub code: Code,
    /// Fixed human text; never derived from peer or client input.
    pub message: &'static str,
}

impl ApiError {
    /// An error with `code` and `message`.
    pub const fn new(code: Code, message: &'static str) -> Self {
        Self { code, message }
    }

    /// A malformed or missing field.
    pub const fn invalid(message: &'static str) -> Self {
        Self::new(Code::InvalidRequest, message)
    }

    /// The error a peer failure stands for, with that failure's own fixed message.
    pub fn from_peer(failure: Failure) -> Self {
        let code = match failure {
            Failure::InvalidRequest => Code::InvalidRequest,
            Failure::Unsupported => Code::Unsupported,
            Failure::NotAvailable
            | Failure::StorageByteUnavailable
            | Failure::DiscoveryRecordUnavailable
            | Failure::ShareUnavailable => Code::NotAvailable,
            Failure::NotAuthorized => Code::NotAuthorized,
            Failure::TermsChanged => Code::TermsChanged,
            Failure::PriceRejected => Code::PriceRejected,
            Failure::InsufficientCredits => Code::InsufficientCredits,
            Failure::ResourceLimit => Code::ResourceLimit,
            Failure::Conflict => Code::Conflict,
            Failure::InternalError | Failure::Unknown => Code::InternalError,
        };
        Self::new(code, "the peer refused the request")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every code has its exact wire spelling, and peer failures map onto codes without echoing the peer.
    #[test]
    fn codes_have_their_wire_spellings() {
        let all = [
            (Code::InvalidRequest, "invalid_request"),
            (Code::Unsupported, "unsupported"),
            (Code::NotAvailable, "not_available"),
            (Code::NotAuthorized, "not_authorized"),
            (Code::TermsChanged, "terms_changed"),
            (Code::PriceRejected, "price_rejected"),
            (Code::InsufficientCredits, "insufficient_credits"),
            (Code::ResourceLimit, "resource_limit"),
            (Code::Conflict, "conflict"),
            (Code::InternalError, "internal_error"),
            (Code::UnknownOperation, "unknown_operation"),
            (Code::UnsupportedVersion, "unsupported_version"),
            (Code::InvalidHandle, "invalid_handle"),
            (Code::Cancelled, "cancelled"),
            (Code::OutcomeUnknown, "outcome_unknown"),
        ];
        for (code, wire) in all {
            assert_eq!(code.wire(), wire);
        }
        assert_eq!(
            ApiError::from_peer(Failure::ShareUnavailable).code,
            Code::NotAvailable
        );
        assert_eq!(
            ApiError::from_peer(Failure::Unknown).code,
            Code::InternalError
        );
        assert_eq!(
            ApiError::from_peer(Failure::PriceRejected).code,
            Code::PriceRejected
        );
    }
}
