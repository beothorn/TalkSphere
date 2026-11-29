//! Peer Control wire exchange ownership over authenticated Transport and public module contracts.
//! Composition supplies local authority; codecs and handler contracts are available.
//! Complete production handler wiring and node exercises remain in progress.
pub mod authority;
pub mod contract;

/// Typed boundary failures; uncertainty never establishes rollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Malformed value or binding.
    Invalid,
    /// Unsupported local/wire capability.
    Unsupported,
    /// Foreign, expired or revoked authority.
    Denied,
    /// Exhausted finite capacity.
    Limit,
    /// Caller cancellation or elapsed deadline.
    Cancelled,
    /// Conflicting operation binding.
    Conflict,
    /// Insufficient finite economic capacity.
    Insufficient,
    /// Known precommit storage refusal.
    Storage,
    /// An authorized active Storage check cannot read the original byte.
    EvidenceUnavailable,
    /// The provider does not host the requested public share (`share_unavailable`).
    ShareUnavailable,
    /// Effects may have committed; consult owner status.
    Unknown,
    /// Required dependency unavailable.
    Unavailable,
}

#[cfg(test)]
mod test_support;

pub mod record;
#[cfg(test)]
#[path = "tests/record.rs"]
mod record_tests;

pub mod outbound;
#[cfg(test)]
#[path = "tests/outbound.rs"]
mod outbound_tests;

pub mod control;
#[cfg(test)]
#[path = "tests/control.rs"]
mod control_tests;

pub mod base64;
pub mod message;
#[cfg(test)]
#[path = "tests/message.rs"]
mod message_tests;
pub mod scalar;

#[cfg(test)]
#[path = "tests/scalar.rs"]
mod scalar_tests;

pub mod inline;
#[cfg(test)]
#[path = "tests/inline.rs"]
mod inline_tests;

pub mod value;

#[cfg(test)]
#[path = "tests/value.rs"]
mod value_tests;

impl From<crate::modules::services::Error> for Error {
    // Preserve dependency failures exactly; Unknown must never become an explicit uncharged refusal.
    fn from(error: crate::modules::services::Error) -> Self {
        tracing::trace!("Mapping Services failure at the Peer Protocol boundary");
        use crate::modules::services::Error as Source;
        match error {
            Source::Invalid => Self::Invalid,
            Source::Unsupported => Self::Unsupported,
            Source::Denied => Self::Denied,
            Source::Limit => Self::Limit,
            Source::Cancelled => Self::Cancelled,
            Source::Conflict => Self::Conflict,
            Source::Insufficient => Self::Insufficient,
            Source::Storage => Self::Storage,
            Source::EvidenceUnavailable => Self::EvidenceUnavailable,
            Source::ShareUnavailable => Self::ShareUnavailable,
            Source::Unknown => Self::Unknown,
            Source::Unavailable => Self::Unavailable,
        }
    }
}

pub mod receiver;
#[cfg(test)]
#[path = "tests/receiver.rs"]
mod receiver_tests;

pub mod sender;
#[cfg(test)]
#[path = "tests/sender.rs"]
mod sender_tests;

pub mod exchange;
#[cfg(test)]
#[path = "tests/exchange.rs"]
mod exchange_tests;

pub mod metadata;
#[cfg(test)]
#[path = "tests/metadata.rs"]
mod metadata_tests;

pub mod metadata_client;
impl From<crate::modules::board::Error> for Error {
    // Preserve uncertainty and distinguish stale selections from unavailable metadata at the local boundary.
    fn from(error: crate::modules::board::Error) -> Self {
        tracing::trace!("Mapping Board failure at the Peer Protocol boundary");
        use crate::modules::board::Error as Source;
        match error {
            Source::Invalid => Self::Invalid,
            Source::Unsupported => Self::Unsupported,
            Source::Denied => Self::Denied,
            Source::Limit => Self::Limit,
            Source::Missing => Self::Unavailable,
            Source::Stale => Self::Conflict,
            Source::Cancelled => Self::Cancelled,
            Source::Storage => Self::Storage,
            Source::Unknown => Self::Unknown,
        }
    }
}

#[cfg(test)]
#[path = "tests/metadata_client.rs"]
mod metadata_client_tests;

pub mod acceptance;
pub mod admission;
pub mod checks;
pub mod failure;
pub mod input_transfer;
pub mod proposal;
pub mod result_receiver;
pub mod result_sender;
mod sequence;
pub mod wanted;
impl From<crate::modules::ledger::Error> for Error {
    // Preserve financial refusal versus uncertainty without reading Ledger-owned state.
    fn from(error: crate::modules::ledger::Error) -> Self {
        tracing::trace!("Mapping Ledger failure at the Peer Protocol boundary");
        use crate::modules::ledger::Error as Source;
        match error {
            Source::Invalid => Self::Invalid,
            Source::Unsupported => Self::Unsupported,
            Source::Denied => Self::Denied,
            Source::Limit => Self::Limit,
            Source::Cancelled => Self::Cancelled,
            Source::Conflict => Self::Conflict,
            Source::Insufficient => Self::Insufficient,
            Source::Storage => Self::Storage,
            Source::Unknown => Self::Unknown,
            Source::Unavailable => Self::Unavailable,
        }
    }
}

#[cfg(test)]
#[path = "tests/proposal.rs"]
mod proposal_tests;

pub mod quote;
pub mod requester;

#[cfg(test)]
#[path = "tests/quote.rs"]
mod quote_tests;

#[cfg(test)]
#[path = "tests/requester.rs"]
mod requester_tests;

#[cfg(test)]
#[path = "tests/acceptance.rs"]
mod acceptance_tests;

#[cfg(test)]
#[path = "tests/input_transfer.rs"]
mod input_transfer_tests;

#[cfg(test)]
#[path = "tests/result_sender.rs"]
mod result_sender_tests;

#[cfg(test)]
#[path = "tests/result_receiver.rs"]
mod result_receiver_tests;

#[cfg(test)]
#[path = "tests/failure.rs"]
mod failure_tests;

#[cfg(test)]
#[path = "tests/wanted.rs"]
mod wanted_tests;

#[cfg(test)]
#[path = "tests/checks.rs"]
mod check_tests;

/// Explicit family-authorized cached response binding.
pub mod replay;

#[cfg(test)]
#[path = "tests/replay.rs"]
mod replay_tests;

/// Independent authenticated Ledger control exchanges.
pub mod ledger_control;

#[cfg(test)]
#[path = "tests/ledger_read.rs"]
mod ledger_read_tests;

#[cfg(test)]
#[path = "tests/transfer.rs"]
mod transfer_tests;

#[cfg(test)]
#[path = "tests/claim.rs"]
mod claim_tests;

#[cfg(test)]
#[path = "tests/settlement.rs"]
mod settlement_tests;

pub mod engine;
