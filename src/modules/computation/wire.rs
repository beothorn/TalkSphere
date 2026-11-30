//! Computation requester intents for the Peer Protocol endpoint.
//!
//! Callers: `node-ctl compute`. The endpoint validates the quote, reserves the maximum and commits once; [`Remote`] adds the
//! typed intent. The spending bound is what the requester calculates itself: the offering's maximum price at the requested
//! time limit, never more than the caller's own bound. A lost reply is unknown and never retried, because running the
//! source again would be a second, separately priced computation.
use super::{error::Error, input::Input, terms::Terms};
use crate::modules::{
    board::selection::Selection,
    peer_protocol::{
        engine::endpoint::{
            cache::PeerCache,
            requests::{Ceiling, Invocation, Plan},
        },
        requester::Spending,
    },
};
use std::sync::Arc;

/// One provider's Computation offering, ready to turn an input into an endpoint plan.
pub struct Remote {
    terms: Terms,
    selection: Selection,
    cache: Arc<PeerCache>,
}

impl Remote {
    /// A remote for the provider whose direct metadata produced `selection`, with terms validated from its offering.
    pub fn new(terms: Terms, selection: Selection, cache: Arc<PeerCache>) -> Self {
        tracing::trace!("Creating a Computation remote");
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

    /// Plan one computation whose maximum price is at most `bound`, returning that maximum.
    /// # Errors
    /// `Unsupported` for a pair the offering does not advertise; `Invalid` for a limit outside its range; `Limit` for a
    /// source above its bound or an overflowing price; `Insufficient` when the maximum price exceeds `bound`.
    pub fn invoke(&self, input: &Input, bound: u64) -> Result<(Plan, u64), Error> {
        tracing::trace!("Planning a remote computation");
        let maximum = input.fits(&self.terms)?;
        if maximum > bound {
            return Err(Error::Insufficient);
        }
        Ok((
            Plan::Invoke(Box::new(Invocation {
                selection: self.selection.clone(),
                cache: self.cache.clone(),
                input: input.value(),
                spending: Spending {
                    maximum,
                    payment: Default::default(),
                },
                consent: Arc::new(Ceiling(maximum)),
            })),
            maximum,
        ))
    }
}
