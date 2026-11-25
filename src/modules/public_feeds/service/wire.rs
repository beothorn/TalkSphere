//! Feed requester intents for the Peer Protocol endpoint.
//!
//! Callers: a reader's client side. [`Remote`] holds the selection of one publisher's feed offering and builds the endpoint plan for a `read` with an *exact* spending
//! bound: the offering's fixed read price, so a quote above it is refused before anything is reserved. Every further page needs its own plan and price; nothing a
//! message contains can authorize more spending, and a retry after an interruption is a new, separately authorized read.
//! Dependencies: the terms, the codec and the endpoint's public request contract.
use super::codec;
use crate::modules::{
    board::selection::Selection,
    peer_protocol::{
        engine::endpoint::{
            cache::PeerCache,
            requests::{Ceiling, Invocation, Plan},
        },
        requester::Spending,
    },
    public_feeds::{error::Error, selector::ReadRequest, terms::Terms},
};
use std::sync::Arc;

/// One publisher's feed offering, ready to turn a request into an endpoint plan.
pub struct Remote {
    terms: Terms,
    selection: Selection,
    cache: Arc<PeerCache>,
}

impl Remote {
    /// A remote for the publisher whose direct metadata produced `selection`, with the terms validated from its offering.
    pub fn new(terms: Terms, selection: Selection, cache: Arc<PeerCache>) -> Self {
        tracing::trace!("Creating a feed remote");
        Self {
            terms,
            selection,
            cache,
        }
    }

    /// The terms this remote prices from.
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// Read one page at the offering's fixed price.
    /// # Errors
    /// `Invalid` for a limit that is zero or above the offering's `maximumResults`.
    pub fn read(&self, request: &ReadRequest) -> Result<(Plan, u64), Error> {
        tracing::trace!("Planning a remote feed read");
        request.check_limit(self.terms.limits.maximum_results)?;
        let price = self.terms.read_price;
        Ok((
            Plan::Invoke(Box::new(Invocation {
                selection: self.selection.clone(),
                cache: self.cache.clone(),
                input: codec::request_value(request),
                spending: Spending {
                    maximum: price,
                    payment: Default::default(),
                },
                consent: Arc::new(Ceiling(price)),
            })),
            price,
        ))
    }
}
