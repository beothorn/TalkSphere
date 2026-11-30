//! Shared plumbing of the family commands: an authenticated session and metadata cache holding a family's validated
//! definition, the selection of that family's offering, and one paid exchange whose committed output is read back.
//!
//! Callers: the message, page and feed commands. Spending is bounded twice: the family's own `wire::Remote` computes the
//! exact price (or ceiling) of each plan from the provider's validated terms, and the command refuses the plan before any
//! reservation when that price exceeds the operator's `--max-spend`. A plan that was opened may have started remote work,
//! so a missing reply is `unknown_outcome`, never a failure, and it is never retried silently.
use super::{Handler, peer::parse_contact};
use crate::{
    composition::node::{
        control::protocol::{Code, ControlError, Request},
        families::config::Family,
    },
    modules::{
        board::selection::Selection,
        hosted_publications,
        identity::api::Contact,
        messaging,
        peer_protocol::engine::endpoint::{
            cache::PeerCache,
            requests::{Plan, Reply},
        },
        services::{contract::OperationKey, value::Value},
    },
};
use std::{sync::Arc, time::Instant};

/// Most contacts one command may name in `--via` or `--hosts`.
pub(super) const MAXIMUM_CONTACTS: usize = 8;

/// The pinned service name of a family.
fn service(family: Family) -> &'static str {
    match family {
        Family::Messaging => "cr2se.messaging",
        Family::Hosted => "cr2se.hosted-publication",
        Family::Pages => "cr2se.page",
        Family::Feeds => "cr2se.open-social-messaging",
        Family::Discovery => "cr2se.discovery",
        Family::Files => "cr2se.public-file-sharing",
        Family::Computation => "cr2se.computation",
    }
}

impl Handler {
    /// Parse a comma-separated contact list from request parameter `name`: at least one, at most [`MAXIMUM_CONTACTS`], no
    /// repeated identity.
    pub(super) fn contacts(
        &self,
        request: &Request,
        name: &str,
    ) -> Result<Vec<Contact>, ControlError> {
        tracing::trace!("Parsing a contact list");
        let list: Vec<Contact> = request
            .text(name)?
            .split(',')
            .map(parse_contact)
            .collect::<Result<_, _>>()?;
        let mut ids: Vec<[u8; 32]> = list.iter().map(|c| c.expected_id.0).collect();
        ids.sort_unstable();
        ids.dedup();
        if list.is_empty() || list.len() > MAXIMUM_CONTACTS || ids.len() != list.len() {
            return Err(ControlError::new(
                Code::Invalid,
                "give between one and eight distinct contacts separated by commas",
            ));
        }
        Ok(list)
    }

    /// Select a family's offering at a peer, reading its Board and definition on first use.
    /// # Errors
    /// The peer is unreachable, does not offer the family or its offering is not current.
    pub(super) fn family_selection(
        &self,
        contact: &Contact,
        family: Family,
        start: Instant,
    ) -> Result<(Selection, Arc<PeerCache>), ControlError> {
        self.offering_selection(contact, family, family.offering_id(), 1, false, start)
    }

    /// Select one offering of a family at a peer by its Board identifier and service version, such as File Sharing's
    /// version 2 offering beside version 1. `fresh` reads the peer's Board again instead of using the session's cache, whose
    /// entries expire after the Board cache lifetime (300 seconds).
    /// # Errors
    /// As [`Handler::family_selection`].
    pub(super) fn offering_selection(
        &self,
        contact: &Contact,
        family: Family,
        offering: &str,
        version: u32,
        fresh: bool,
        start: Instant,
    ) -> Result<(Selection, Arc<PeerCache>), ControlError> {
        tracing::trace!("Selecting a family offering at a peer");
        let peer = contact.expected_id;
        let session = self
            .link
            .connect(peer, contact.endpoint, self.remaining(start)?)
            .map_err(|m| ControlError::new(Code::Unavailable, m))?;
        if !fresh
            && let Some(cache) = session.cache.clone()
            && let Ok(selection) = cache.selection(peer, offering, service(family), version)
        {
            return Ok((selection, cache));
        }
        let cache = self.fresh_cache()?;
        self.exchange(contact, peer, Plan::Board(cache.clone()), start, false)?;
        let definition = Plan::Definition {
            cache: cache.clone(),
            offering: offering.into(),
        };
        self.exchange(contact, peer, definition, start, false)
            .map_err(|_| {
                ControlError::new(
                    Code::Refused,
                    format!("the peer does not offer {} ({offering})", family.section()),
                )
            })?;
        let selection = cache
            .selection(peer, offering, service(family), version)
            .map_err(|_| ControlError::new(Code::Refused, "the peer offering is not current"))?;
        self.link.retain_cache(peer, cache.clone());
        Ok((selection, cache))
    }

    /// The Messaging remote of one provider.
    pub(super) fn messaging_remote(
        &self,
        contact: &Contact,
        start: Instant,
    ) -> Result<messaging::wire::Remote, ControlError> {
        tracing::trace!("Preparing a Messaging remote");
        let (selection, cache) = self.family_selection(contact, Family::Messaging, start)?;
        let terms = messaging::terms::Terms::parse(selection.offering(), contact.expected_id)
            .map_err(|_| {
                ControlError::new(Code::Refused, "the peer's Messaging terms are not usable")
            })?;
        Ok(messaging::wire::Remote::new(terms, selection, cache))
    }

    /// The Hosted Publications remote of one host.
    pub(super) fn hosted_remote(
        &self,
        contact: &Contact,
        start: Instant,
    ) -> Result<hosted_publications::wire::Remote, ControlError> {
        tracing::trace!("Preparing a Hosted Publications remote");
        let (selection, cache) = self.family_selection(contact, Family::Hosted, start)?;
        let terms =
            hosted_publications::terms::Terms::parse(selection.offering(), contact.expected_id)
                .map_err(|_| ControlError::new(Code::Refused, "the host's terms are not usable"))?;
        Ok(hosted_publications::wire::Remote::new(
            terms, selection, cache,
        ))
    }

    /// The direct feed remote of one publisher that serves its own feed.
    pub(super) fn feed_remote(
        &self,
        contact: &Contact,
        start: Instant,
    ) -> Result<crate::modules::public_feeds::service::wire::Remote, ControlError> {
        tracing::trace!("Preparing a direct feed remote");
        let (selection, cache) = self.family_selection(contact, Family::Feeds, start)?;
        let terms = crate::modules::public_feeds::terms::Terms::parse(selection.offering())
            .map_err(|_| {
                ControlError::new(Code::Refused, "the publisher's feed terms are not usable")
            })?;
        Ok(crate::modules::public_feeds::service::wire::Remote::new(
            terms, selection, cache,
        ))
    }

    /// The reply entry of one server or host that failed inside a multi-target command. An unknown outcome is also journaled on
    /// its own, so `outcomes --unknown` shows it although the command as a whole succeeded; it is never retried.
    pub(super) fn target_failure(
        &self,
        request: &Request,
        role: &str,
        target: &Contact,
        error: ControlError,
    ) -> serde_json::Value {
        tracing::trace!("Reporting one failed target of a command");
        if error.code == Code::UnknownOutcome {
            self.note(request, None, &Err(error.clone()));
        }
        serde_json::json!({
            role: crate::modules::identity::text::format(target.expected_id),
            "error": error.code.name(),
            "message": error.message,
        })
    }

    /// Run one paid plan whose exact price (or ceiling) is `price`, refusing it before anything is reserved when it exceeds
    /// `limit`, and return the committed output with the price actually charged and the operation key.
    /// # Errors
    /// `Insufficient` above the bound; `unknown_outcome` when an opened plan got no reply; the peer's refusal otherwise.
    pub(super) fn paid(
        &self,
        contact: &Contact,
        plan: Plan,
        price: u64,
        limit: u64,
        start: Instant,
    ) -> Result<(Value, u64, OperationKey), ControlError> {
        tracing::trace!("Running one paid family operation");
        if price > limit {
            return Err(ControlError::new(
                Code::Insufficient,
                "the quoted price exceeds the spending bound",
            ));
        }
        let key = match self.exchange(contact, contact.expected_id, plan, start, true)? {
            Reply::Work(key) => key,
            _ => {
                return Err(ControlError::new(
                    Code::Refused,
                    "the peer returned no work result",
                ));
            }
        };
        let (_, completion) = self.completed(key, start)?;
        Ok((completion.output, completion.price, key))
    }
}

/// A Messaging failure as a control error that names no value.
pub(super) fn messaging_error(error: messaging::error::Error) -> ControlError {
    tracing::trace!("Mapping a Messaging failure");
    match error {
        messaging::error::Error::Limit => {
            ControlError::new(Code::Limit, "the message exceeds a bound")
        }
        messaging::error::Error::Invalid => {
            ControlError::new(Code::Invalid, "the message or reply is not valid")
        }
        _ => ControlError::new(Code::Refused, "the Messaging operation was refused"),
    }
}

/// A Hosted Publications failure as a control error that names no value.
pub(super) fn hosted_error(error: hosted_publications::error::Error) -> ControlError {
    tracing::trace!("Mapping a hosted publication failure");
    match error {
        hosted_publications::error::Error::Limit => {
            ControlError::new(Code::Limit, "the publication exceeds a bound")
        }
        hosted_publications::error::Error::Invalid => {
            ControlError::new(Code::Invalid, "the publication or reply is not valid")
        }
        _ => ControlError::new(Code::Refused, "the hosted operation was refused"),
    }
}
