//! File Sharing requester intents for the Peer Protocol endpoint.
//!
//! Callers: `node-ctl` and the multi-host downloader. The endpoint validates quotes, reserves and commits once and accepts a
//! result only on the original stream; [`Remote`] adds the typed intent. Each plan's spending bound is what the requester
//! itself calculates: the exact download price from its own verified manifest, the catalog price, and for a manifest the price
//! of the longest manifest it accepts, since the exact length is known only from the quote. A lost reply is unknown and
//! never retried.
use super::{error::Error, manifest::Manifest, request::Request, terms::Terms};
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

/// One host's File Sharing offering, ready to turn requests into endpoint plans.
pub struct Remote {
    terms: Terms,
    selection: Selection,
    cache: Arc<PeerCache>,
}

impl Remote {
    /// A remote for the host whose direct metadata produced `selection`, with terms validated from its offering.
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

    /// The most this request can cost: a download needs the verified manifest of its share.
    /// # Errors
    /// `Invalid` for limits outside the offering, a download without its manifest or an invalid range; `Limit` when the price
    /// overflows.
    pub fn ceiling(&self, request: &Request, manifest: Option<&Manifest>) -> Result<u64, Error> {
        request.check_limits(&self.terms)?;
        match request {
            Request::Manifest {
                maximum_manifest_bytes,
                ..
            } => self.terms.manifest_price(*maximum_manifest_bytes),
            Request::Download { share_id, range } => {
                let manifest = manifest
                    .filter(|m| m.id() == *share_id)
                    .ok_or(Error::Invalid)?;
                let bytes = range.bytes(manifest, &self.terms)?;
                self.terms.download_price(bytes)
            }
            Request::Catalog { .. } => Ok(self.terms.catalog_price),
        }
    }

    /// Plan one invocation bounded by the smaller of [`Remote::ceiling`] and the caller's `bound`, returning that bound.
    /// # Errors
    /// As [`Remote::ceiling`].
    pub fn invoke(
        &self,
        request: &Request,
        manifest: Option<&Manifest>,
        bound: u64,
    ) -> Result<(Plan, u64), Error> {
        tracing::trace!("Planning a remote File Sharing invocation");
        let ceiling = self.ceiling(request, manifest)?.min(bound);
        Ok((
            Plan::Invoke(Box::new(Invocation {
                selection: self.selection.clone(),
                cache: self.cache.clone(),
                input: request.value(),
                spending: Spending {
                    maximum: ceiling,
                    payment: Default::default(),
                },
                consent: Arc::new(Ceiling(ceiling)),
            })),
            ceiling,
        ))
    }
}
