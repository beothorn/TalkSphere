//! The Discovery indexer engine: atomic paid indexing, exact lookups, listings and retention-check evidence over one node's
//! durable placements and bounded cache (CR2SE Discovery sections 9 to 18 and 23).
//!
//! Callers: the Services provider adapter, which splits indexing into validation (`plan_index`), identifier choice and a
//! durable commit at the coordinator's decision time (`commit_index`), and node composition, which feeds the cache. Lookups and
//! listings read the latest current records of placements and cache together. Every answer describes this node's local
//! knowledge only, never the whole network. Dependencies: the codecs, the placement store, a clock and secure randomness.
pub mod cache;
pub mod store;

mod answer;

use self::{
    answer::Knowledge,
    cache::Cache,
    store::{Batch, Entry, IndexId, Store},
};
use super::{
    codec::{Record, RecordId},
    currency::{self, Window},
    error::Error,
    request::Request,
    response::{PlacementEntry, Response},
    terms::Terms,
};
use crate::modules::{
    identity::api::IdentityId,
    messaging::ports::{Clock, Entropy},
};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard},
};

/// How long an authenticated connection observation keeps an identity known, in seconds: one day.
pub const OBSERVATION_SECONDS: u64 = 86_400;

/// A validated index batch, ready to be given identifiers and committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The verified records, in submitted order.
    pub records: Vec<Record>,
    /// The exact price.
    pub price: u64,
}

/// The indexer engine of one provider identity and offering.
pub struct Indexer {
    local: IdentityId,
    offering: String,
    terms: Terms,
    store: Store,
    cache: Mutex<Cache>,
    clock: Arc<dyn Clock>,
    entropy: Arc<dyn Entropy>,
}

impl Indexer {
    /// An indexer for the provider `local` under its validated offering `offering` with `terms`.
    pub fn new(
        local: IdentityId,
        offering: String,
        terms: Terms,
        store: Store,
        cache: Cache,
        clock: Arc<dyn Clock>,
        entropy: Arc<dyn Entropy>,
    ) -> Self {
        tracing::trace!("Creating the Discovery indexer");
        Self {
            local,
            offering,
            terms,
            store,
            cache: Mutex::new(cache),
            clock,
            entropy,
        }
    }

    /// The provider identity.
    pub fn local(&self) -> IdentityId {
        self.local
    }

    /// The offering's terms.
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// The placement store.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The current provider time.
    /// # Errors
    /// `Unavailable` without a trustworthy clock.
    pub fn now(&self) -> Result<u64, Error> {
        self.clock.now().map_err(|_| Error::Unavailable)
    }

    /// Validate an index batch completely before any effect: limits, price, every record's encoding, signature and currency
    /// at `now`, unique record IDs and the store's bounds.
    /// # Errors
    /// `Invalid` for any invalid, non-current or duplicate record or limit; `Limit` when the batch does not fit.
    pub fn plan_index(
        &self,
        requester: IdentityId,
        records: &[Vec<u8>],
        now: u64,
    ) -> Result<Plan, Error> {
        tracing::trace!("Validating a Discovery index batch before acceptance");
        let price = Request::Index(records.to_vec()).price(&self.terms)?;
        let window = Window::from(&self.terms);
        let mut ids = BTreeSet::new();
        let mut verified = Vec::with_capacity(records.len());
        for bytes in records {
            let record = Record::decode(bytes, self.terms.maximum_endpoints_per_record)?;
            if !window.is_current(&record, now) || !ids.insert(record.id()) {
                return Err(Error::Invalid);
            }
            self.stored_until(&record, now)?;
            verified.push(record);
        }
        self.store
            .admit(requester, &verified.iter().collect::<Vec<_>>())?;
        Ok(Plan {
            records: verified,
            price,
        })
    }

    /// Fresh random placement identifiers for a batch of `count` records.
    /// # Errors
    /// `Unavailable` without secure randomness.
    pub fn new_index_ids(&self, count: usize) -> Result<Vec<IndexId>, Error> {
        tracing::trace!("Choosing random Discovery placement identifiers");
        (0..count)
            .map(|_| {
                let mut id = [0; 32];
                self.entropy.fill(&mut id).map_err(|_| Error::Unavailable)?;
                Ok(IndexId(id))
            })
            .collect()
    }

    /// Durably commit a planned batch accepted at `accepted_at` and return its result. Committing the same batch again returns
    /// the same result without a second write.
    /// # Errors
    /// `Invalid` when the identifiers and records differ in number or a record is no longer current at `accepted_at`;
    /// `Conflict`, `Limit` or `Storage` from the store, in which case nothing was accepted.
    pub fn commit_index(
        &self,
        requester: IdentityId,
        ids: &[IndexId],
        plan: &Plan,
        accepted_at: u64,
    ) -> Result<Response, Error> {
        tracing::trace!("Committing an accepted Discovery index batch");
        if ids.len() != plan.records.len() {
            return Err(Error::Invalid);
        }
        let window = Window::from(&self.terms);
        let entries = ids
            .iter()
            .zip(&plan.records)
            .map(|(id, record)| {
                if !window.is_current(record, accepted_at) {
                    return Err(Error::Invalid);
                }
                Ok(Entry {
                    index_id: *id,
                    record: record.clone(),
                    stored_until: self.stored_until(record, accepted_at)?,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let batch = Batch {
            requester,
            accepted_at,
            offering: self.offering.clone(),
            issuer: self.local,
            price: plan.price,
            entries,
        };
        self.store.insert(&batch)?;
        tracing::debug!(
            records = batch.entries.len(),
            price = batch.price,
            "Accepted a Discovery index batch"
        );
        self.index_result(ids, plan, accepted_at)
    }

    /// The result an index batch accepted at `accepted_at` produces, computed without touching the store, so a committed
    /// batch's reply can be rebuilt after its placements were reclaimed.
    /// # Errors
    /// `Invalid` when the identifiers and records differ in number or a time overflows.
    pub fn index_result(
        &self,
        ids: &[IndexId],
        plan: &Plan,
        accepted_at: u64,
    ) -> Result<Response, Error> {
        if ids.len() != plan.records.len() {
            return Err(Error::Invalid);
        }
        let placements = ids
            .iter()
            .zip(&plan.records)
            .map(|(id, record)| {
                Ok(PlacementEntry {
                    index_id: *id,
                    record_id: record.id(),
                    stored_until: self.stored_until(record, accepted_at)?,
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Response::Index {
            accepted_at,
            placements,
            price: plan.price,
        })
    }

    /// Answer a lookup or listing at `now`, with its exact price.
    /// # Errors
    /// `Invalid` for an index request or limits outside the offering; `Limit` when the first tied group exceeds its limit.
    pub fn answer(&self, request: &Request, now: u64) -> Result<Response, Error> {
        tracing::trace!("Answering a Discovery lookup or listing");
        let price = request.price(&self.terms)?;
        let active = self.store.active(now);
        let cache = self.cache();
        let since = now.saturating_sub(OBSERVATION_SECONDS);
        let knowledge = Knowledge {
            latest: currency::latest(
                active.iter().map(|p| &p.record).chain(cache.records()),
                Window::from(&self.terms),
                now,
            ),
            indexers: cache.indexers(),
            observed: cache.observed_since(since).collect(),
        };
        Ok(match request {
            Request::Index(_) => return Err(Error::Invalid),
            Request::ResolveIdentity(l) => Response::ResolveIdentity(knowledge.resolve(l)?, price),
            Request::LocateShare(l) => Response::LocateShare(knowledge.locate(l)?, price),
            Request::FindTrust(l) => Response::FindTrust(knowledge.find_trust(l)?, price),
            Request::ListIdentities { after, limit } => {
                let (identities, more) = knowledge.list_identities(*after, *limit);
                Response::ListIdentities {
                    identities,
                    more,
                    price,
                }
            }
            Request::ListTrust { after, limit } => {
                let (records, more) = knowledge.list_trust(*after, *limit);
                Response::ListTrust {
                    records,
                    more,
                    price,
                }
            }
        })
    }

    /// Whether `requester` may use the included retention check of a placement at `now`: it owns the placement, the record ID
    /// matches and the commitment has not ended. Whether the one allowance is still unconsumed is tracked by Services.
    /// # Errors
    /// `NotAvailable` otherwise, the same for an unknown placement so existence is not revealed.
    pub fn entitlement(
        &self,
        requester: IdentityId,
        index_id: IndexId,
        record_id: RecordId,
        now: u64,
    ) -> Result<(), Error> {
        tracing::trace!("Checking a Discovery retention-check entitlement");
        match self.store.placement(index_id) {
            Some(p)
                if p.requester == requester && p.record_id == record_id && now < p.stored_until =>
            {
                Ok(())
            }
            _ => Err(Error::NotAvailable),
        }
    }

    /// The exact retained bytes of an entitled placement, re-read from storage.
    /// # Errors
    /// `NotAvailable` without entitlement; `RecordUnavailable` when the bytes cannot be read (`discovery_record_unavailable`).
    pub fn evidence(
        &self,
        requester: IdentityId,
        index_id: IndexId,
        record_id: RecordId,
        now: u64,
    ) -> Result<Vec<u8>, Error> {
        tracing::trace!("Reading Discovery retention-check evidence");
        self.entitlement(requester, index_id, record_id, now)?;
        let bytes = self.store.retained_bytes(index_id)?;
        if bytes.is_empty() {
            return Err(Error::RecordUnavailable);
        }
        Ok(bytes)
    }

    /// Cache a verified record learned outside an index placement, such as the node's own record or a verified answer.
    pub fn remember(&self, record: Record) {
        self.cache().remember(record);
    }

    /// Record an authenticated connection observation of `identity` at the current time.
    pub fn observe(&self, identity: IdentityId) {
        if let Ok(now) = self.now() {
            self.cache().observe(identity, now);
        }
    }

    /// Set whether `identity` is believed to offer a compatible Discovery offering.
    pub fn note_indexer(&self, identity: IdentityId, offers: bool) {
        self.cache().note_indexer(identity, offers);
    }

    // The storage end time of a record accepted at `accepted_at`.
    fn stored_until(&self, record: &Record, accepted_at: u64) -> Result<u64, Error> {
        let horizon = accepted_at
            .checked_add(self.terms.maximum_index_retention_seconds)
            .ok_or(Error::Invalid)?;
        Ok(record.claim().expires_at.min(horizon))
    }

    // The cache, even after a panic elsewhere: every cache change is complete before the lock is released.
    fn cache(&self) -> MutexGuard<'_, Cache> {
        self.cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
#[path = "tests.rs"]
pub(crate) mod tests;
