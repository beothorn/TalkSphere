//! The host's retrieval operations: pre-acceptance assessment with exact quotes, and results from verified bytes
//! (CR2SE Public File Sharing sections 8 and 11 to 14).
//!
//! Callers: the Services provider adapter. Assessment locates the share before anything is accepted (`share_unavailable`
//! otherwise), states the exact manifest or data length the price follows, and refuses an over-limit request. Answers read
//! verified bytes; a catalog page lists the current positive signed record of every hosted share after the cursor, and `more`
//! tells whether another share followed the last returned one. Dependencies: the store, the catalog, the identity signer and a
//! clock.
use super::{catalog::Catalog, store::Store};
use crate::modules::{
    discovery::codec::ShareId,
    file_sharing::{error::Error, request::Request, response::Response, terms::Terms},
    identity::api::IdentityId,
    messaging::ports::{Clock, Signer},
};
use std::sync::Arc;

/// What a provider states before acceptance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    /// The exact pricing factor and its value, for manifest (`manifestBytes`) and download (`downloadBytes`).
    pub factor: Option<(&'static str, u64)>,
    /// The exact price.
    pub price: u64,
}

/// The retrieval engine of one host.
pub struct Engine {
    terms: Terms,
    store: Store,
    catalog: Catalog,
    signer: Arc<dyn Signer>,
    clock: Arc<dyn Clock>,
}

impl Engine {
    /// An engine for the host that signs with `signer` under its validated `terms`.
    pub fn new(
        terms: Terms,
        store: Store,
        catalog: Catalog,
        signer: Arc<dyn Signer>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        tracing::trace!("Creating the File Sharing host engine");
        Self {
            terms,
            store,
            catalog,
            signer,
            clock,
        }
    }

    /// The host identity.
    pub fn local(&self) -> IdentityId {
        self.signer.identity()
    }

    /// The offering terms.
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// The share store.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Judge a request completely before acceptance.
    /// # Errors
    /// `Invalid` for limits or a range outside the offering or manifest; `ShareUnavailable` for a share not hosted; `Limit`
    /// when the manifest is longer than the requester's or the offering's bound.
    pub fn quote(&self, request: &Request) -> Result<Quote, Error> {
        tracing::trace!("Quoting a File Sharing request before acceptance");
        request.check_limits(&self.terms)?;
        match request {
            Request::Manifest {
                share_id,
                maximum_manifest_bytes,
            } => {
                let length = self.manifest_length(*share_id)?;
                if length > *maximum_manifest_bytes || length > self.terms.maximum_manifest_bytes {
                    return Err(Error::Limit);
                }
                Ok(Quote {
                    factor: Some(("manifestBytes", length)),
                    price: self.terms.manifest_price(length)?,
                })
            }
            Request::Download { share_id, range } => {
                let manifest = self
                    .store
                    .manifest(*share_id)
                    .ok_or(Error::ShareUnavailable)?;
                let bytes = range.bytes(&manifest, &self.terms)?;
                Ok(Quote {
                    factor: Some(("downloadBytes", bytes)),
                    price: self.terms.download_price(bytes)?,
                })
            }
            Request::Catalog { .. } => Ok(Quote {
                factor: None,
                price: self.terms.catalog_price,
            }),
        }
    }

    /// Produce the complete result of a request at the current time.
    /// # Errors
    /// As [`Engine::quote`]; `Storage` for damaged or unreadable bytes; `Unavailable` without a clock or signer.
    pub fn answer(&self, request: &Request) -> Result<Response, Error> {
        tracing::trace!("Answering a File Sharing request");
        let quote = self.quote(request)?;
        let price = quote.price;
        Ok(match request {
            Request::Manifest { share_id, .. } => {
                let manifest = self
                    .store
                    .manifest(*share_id)
                    .ok_or(Error::ShareUnavailable)?;
                Response::Manifest {
                    share_id: *share_id,
                    manifest: manifest.bytes().to_vec(),
                    price,
                }
            }
            Request::Download { share_id, range } => {
                let length = quote.factor.map(|(_, n)| n).ok_or(Error::Invalid)?;
                Response::Download {
                    share_id: *share_id,
                    range: *range,
                    data: self.store.read(*share_id, range, length)?,
                    price,
                }
            }
            Request::Catalog { after, limit } => self.catalog_page(*after, *limit, price)?,
        })
    }

    // One page of current positive records strictly after the cursor.
    fn catalog_page(
        &self,
        after: Option<ShareId>,
        limit: u32,
        price: u64,
    ) -> Result<Response, Error> {
        let now = self.clock.now().map_err(|_| Error::Unavailable)?;
        let mut following = self
            .store
            .shares()
            .into_iter()
            .filter(|id| after.is_none_or(|a| *id > a));
        let mut records = Vec::new();
        for share in following.by_ref().take(limit as usize) {
            records.push(
                self.catalog
                    .current(self.signer.as_ref(), share, now)?
                    .bytes()
                    .to_vec(),
            );
        }
        Ok(Response::Catalog {
            catalog_at: now,
            records,
            more: following.next().is_some(),
            price,
        })
    }

    /// Stop hosting a share and return the newer negative record to publish, if the host had claimed it.
    /// # Errors
    /// `Storage` or `Unavailable` when the share or record cannot be changed.
    pub fn withdraw(&self, share: ShareId) -> Result<(bool, Option<Vec<u8>>), Error> {
        tracing::trace!("Withdrawing a share from the host");
        let removed = self.store.withdraw(share)?;
        let now = self.clock.now().map_err(|_| Error::Unavailable)?;
        let negative = self.catalog.withdraw(self.signer.as_ref(), share, now)?;
        Ok((removed, negative.map(|r| r.bytes().to_vec())))
    }

    /// The current positive record of a hosted share, for publication to indexers.
    /// # Errors
    /// `ShareUnavailable` for a share not hosted; `Storage` or `Unavailable` when it cannot be signed.
    pub fn record(&self, share: ShareId) -> Result<Vec<u8>, Error> {
        if self.store.manifest(share).is_none() {
            return Err(Error::ShareUnavailable);
        }
        let now = self.clock.now().map_err(|_| Error::Unavailable)?;
        Ok(self
            .catalog
            .current(self.signer.as_ref(), share, now)?
            .bytes()
            .to_vec())
    }

    // The length of a hosted share's manifest.
    fn manifest_length(&self, share: ShareId) -> Result<u64, Error> {
        self.store
            .manifest(share)
            .map(|m| m.bytes().len() as u64)
            .ok_or(Error::ShareUnavailable)
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
pub(crate) mod tests;
