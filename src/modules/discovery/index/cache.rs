//! The indexer's bounded uncommitted knowledge: cached verified records, authenticated connection observations and which
//! identities are believed to offer Discovery (CR2SE Discovery sections 11, 17 and 22).
//!
//! Callers: the indexer and node composition. Nothing here is a retention obligation: entries may be evicted at any time, oldest
//! first, and every bound is finite. An observation is local metadata that an identity authenticated a connection; it is
//! never exported as proof. The indexer hint is a belief, not signed evidence, and only selects which identities may be
//! returned as candidate indexers.
use crate::modules::{
    discovery::codec::{Record, RecordId},
    identity::api::IdentityId,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Bounds of the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most cached records.
    pub records: usize,
    /// Most cached records signed by one identity.
    pub per_signer: usize,
    /// Most remembered authenticated identities.
    pub observations: usize,
    /// Most identities believed to offer Discovery.
    pub indexers: usize,
}

impl Default for Limits {
    /// 4096 records (16 per signer), 4096 observations and 1024 indexer hints.
    fn default() -> Self {
        Self {
            records: 4096,
            per_signer: 16,
            observations: 4096,
            indexers: 1024,
        }
    }
}

/// The cache. It holds only verified records; currency is judged when it is read.
#[derive(Default)]
pub struct Cache {
    limits: Limits,
    records: BTreeMap<RecordId, Record>,
    order: VecDeque<RecordId>,
    observations: BTreeMap<IdentityId, u64>,
    indexers: BTreeSet<IdentityId>,
}

impl Cache {
    /// An empty cache with these bounds.
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    /// Remember a verified record, evicting the oldest records first: the signer's own oldest when it is at its bound,
    /// otherwise the oldest of all. A record already cached is not added again.
    pub fn remember(&mut self, record: Record) {
        tracing::trace!("Caching a verified Discovery record");
        if self.limits.records == 0
            || self.limits.per_signer == 0
            || self.records.contains_key(&record.id())
        {
            return;
        }
        let signer = record.signer();
        let own = self
            .order
            .iter()
            .filter(|id| self.records[id].signer() == signer)
            .count();
        if own >= self.limits.per_signer {
            if let Some(position) = self
                .order
                .iter()
                .position(|id| self.records[id].signer() == signer)
            {
                self.evict(position);
            }
        } else if self.records.len() >= self.limits.records {
            self.evict(0);
        }
        self.order.push_back(record.id());
        self.records.insert(record.id(), record);
    }

    /// Record that `identity` authenticated a connection at `now`; the oldest observation is dropped when full.
    pub fn observe(&mut self, identity: IdentityId, now: u64) {
        if self.limits.observations == 0 {
            return;
        }
        if !self.observations.contains_key(&identity)
            && self.observations.len() >= self.limits.observations
        {
            let oldest = self
                .observations
                .iter()
                .min_by_key(|(_, at)| **at)
                .map(|(id, _)| *id);
            if let Some(oldest) = oldest {
                self.observations.remove(&oldest);
            }
        }
        self.observations.insert(identity, now);
    }

    /// Set whether `identity` is believed to offer a compatible Discovery offering; beyond the bound new beliefs are ignored.
    pub fn note_indexer(&mut self, identity: IdentityId, offers: bool) {
        if !offers {
            self.indexers.remove(&identity);
        } else if self.indexers.len() < self.limits.indexers {
            self.indexers.insert(identity);
        }
    }

    /// The cached records.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.records.values()
    }

    /// Identities observed at or after `since`.
    pub fn observed_since(&self, since: u64) -> impl Iterator<Item = IdentityId> + '_ {
        self.observations
            .iter()
            .filter(move |(_, at)| **at >= since)
            .map(|(id, _)| *id)
    }

    /// Identities believed to offer Discovery.
    pub fn indexers(&self) -> &BTreeSet<IdentityId> {
        &self.indexers
    }

    // Drop the cached record at `position` of the insertion order.
    fn evict(&mut self, position: usize) {
        if let Some(id) = self.order.remove(position) {
            self.records.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::discovery::codec::record::tests::{address, signer};

    // The cache never exceeds its total or per-signer bound, evicting oldest first, and ignores a repeated record.
    #[test]
    fn records_are_bounded_oldest_first() {
        let mut cache = Cache::new(Limits {
            records: 3,
            per_signer: 2,
            ..Limits::default()
        });
        let (a, b, c) = (signer(1), signer(2), signer(3));
        let a1 = address(&a, 1, 990, 1100);
        let a2 = address(&a, 2, 990, 1100);
        let a3 = address(&a, 3, 990, 1100);
        cache.remember(a1.clone());
        cache.remember(a1.clone());
        cache.remember(a2.clone());
        cache.remember(a3.clone());
        let ids: Vec<_> = cache.records().map(Record::id).collect();
        assert_eq!(ids.len(), 2);
        assert!(!ids.contains(&a1.id()));
        cache.remember(address(&b, 1, 990, 1100));
        cache.remember(address(&c, 1, 990, 1100));
        assert_eq!(cache.records().count(), 3);
        assert!(!cache.records().any(|r| r.id() == a2.id()));
    }

    // Observations are bounded by dropping the oldest, and indexer hints by refusing new ones once full.
    #[test]
    fn observations_and_hints_are_bounded() {
        let mut cache = Cache::new(Limits {
            observations: 2,
            indexers: 1,
            ..Limits::default()
        });
        cache.observe(IdentityId([1; 32]), 10);
        cache.observe(IdentityId([2; 32]), 20);
        cache.observe(IdentityId([3; 32]), 30);
        let seen: Vec<_> = cache.observed_since(0).collect();
        assert_eq!(seen, vec![IdentityId([2; 32]), IdentityId([3; 32])]);
        assert_eq!(cache.observed_since(25).count(), 1);
        cache.note_indexer(IdentityId([1; 32]), true);
        cache.note_indexer(IdentityId([2; 32]), true);
        assert_eq!(cache.indexers().len(), 1);
        cache.note_indexer(IdentityId([1; 32]), false);
        assert!(cache.indexers().is_empty());
    }
}
