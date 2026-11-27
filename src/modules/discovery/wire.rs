//! Discovery requester intents for the Peer Protocol endpoint.
//!
//! Callers: a node's requester side (`node-ctl` and the iterative lookup). The endpoint validates quotes, reserves and
//! commits exactly once and receives results only on the original stream; [`Remote`] adds the typed intent. It holds one
//! indexer's Discovery selection and builds each endpoint plan with an exact spending bound: the price the requester itself
//! calculates from the offering, so a higher quote is refused before anything is reserved. The retention check is the
//! included check, bounded at zero credits. Nothing is ever retried: a lost reply is an unknown outcome.
use super::{
    codec::RecordId, error::Error, index::store::IndexId, request::Request,
    service::client::CheckInput, terms::Terms,
};
use crate::modules::{
    board::selection::Selection,
    peer_protocol::{
        engine::endpoint::{
            cache::PeerCache,
            requests::{Ceiling, Challenge, Invocation, Plan},
        },
        requester::Spending,
    },
};
use std::sync::Arc;

/// One indexer's Discovery offering, ready to turn requests into endpoint plans.
pub struct Remote {
    terms: Terms,
    selection: Selection,
    cache: Arc<PeerCache>,
}

impl Remote {
    /// A remote for the indexer whose direct metadata produced `selection`, with terms validated from its offering.
    pub fn new(terms: Terms, selection: Selection, cache: Arc<PeerCache>) -> Self {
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

    /// Plan one invocation at its exact price.
    /// # Errors
    /// `Invalid` for limits or a batch outside the offering; `Limit` when the price overflows.
    pub fn invoke(&self, request: &Request) -> Result<(Plan, u64), Error> {
        tracing::trace!("Planning a remote Discovery invocation");
        let price = request.price(&self.terms)?;
        Ok((
            Plan::Invoke(Box::new(Invocation {
                selection: self.selection.clone(),
                cache: self.cache.clone(),
                input: request.value(),
                spending: Spending {
                    maximum: price,
                    payment: Default::default(),
                },
                consent: Arc::new(Ceiling(price)),
            })),
            price,
        ))
    }

    /// Plan the included retention check of a placement; it costs nothing.
    pub fn check(&self, index_id: IndexId, record_id: RecordId) -> Plan {
        tracing::trace!("Planning a Discovery retention check");
        Plan::Check(Box::new(Challenge {
            selection: self.selection.clone(),
            cache: self.cache.clone(),
            challenge: CheckInput {
                index_id,
                record_id,
            }
            .value(),
            spending: Spending {
                maximum: 0,
                payment: Default::default(),
            },
            consent: Arc::new(Ceiling(0)),
        }))
    }
}
