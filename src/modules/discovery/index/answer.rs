//! Exact lookups and listings over the indexer's current knowledge (CR2SE Discovery sections 11 and 14 to 18).
//!
//! Callers: the indexer. Every answer works on the latest current records per supersession key, so superseded records never
//! appear and tied equivocations always appear together. Records, host groups, evaluator groups and candidate groups are
//! returned only whole: when the first group alone exceeds its limit the request is refused before acceptance with `Limit`
//! (the result-limit error) rather than concealing a conflict, and later groups that do not fit are omitted together with
//! every group after them.
use crate::modules::{
    discovery::{
        codec::{Body, Record, RecordKey, ShareId},
        error::Error,
        keys::{self, DiscoveryKey},
        request::{Lookup, TrustCursor},
        response::{Candidate, Found},
    },
    identity::api::IdentityId,
};
use std::collections::{BTreeMap, BTreeSet};

/// What an answer may draw on: the latest current records per key, the believed indexers and recent observations.
pub(crate) struct Knowledge<'a> {
    /// Latest current records of every key, ties in record-ID order.
    pub(crate) latest: BTreeMap<RecordKey, Vec<&'a Record>>,
    /// Identities believed to offer a compatible Discovery offering.
    pub(crate) indexers: &'a BTreeSet<IdentityId>,
    /// Identities observed on authenticated connections recently enough to count as known.
    pub(crate) observed: Vec<IdentityId>,
}

impl Knowledge<'_> {
    /// `resolveIdentity`: the identity's latest address records and candidate indexers near its key.
    pub(crate) fn resolve(&self, lookup: &Lookup<IdentityId>) -> Result<Found<IdentityId>, Error> {
        tracing::trace!("Answering an exact Discovery identity lookup");
        let group = self
            .latest
            .get(&RecordKey::Address(lookup.target))
            .cloned()
            .unwrap_or_default();
        Ok(Found {
            target: lookup.target,
            records: whole(vec![group], lookup.record_limit)?,
            indexers: self.candidates(keys::identity_key(lookup.target), lookup.indexer_limit)?,
        })
    }

    /// `locateShare`: complete host groups for the share, nearest hosts first, omitting unambiguous withdrawals.
    pub(crate) fn locate(&self, lookup: &Lookup<ShareId>) -> Result<Found<ShareId>, Error> {
        tracing::trace!("Answering an exact Discovery share lookup");
        let key = keys::share_key(lookup.target);
        let mut groups: Vec<(IdentityId, Vec<&Record>)> = self
            .latest
            .iter()
            .filter_map(|(k, group)| match k {
                RecordKey::Share(host, share) if *share == lookup.target => {
                    Some((*host, group.clone()))
                }
                _ => None,
            })
            // A host whose latest records are all withdrawals is not a candidate; one positive record keeps the group.
            .filter(|(_, group)| {
                group.iter().any(|r| {
                    matches!(
                        r.claim().body,
                        Body::Share {
                            available: true,
                            ..
                        }
                    )
                })
            })
            .collect();
        groups.sort_by_key(|(host, _)| (keys::distance(*host, key), *host));
        Ok(Found {
            target: lookup.target,
            records: whole(
                groups.into_iter().map(|(_, g)| g).collect(),
                lookup.record_limit,
            )?,
            indexers: self.candidates(key, lookup.indexer_limit)?,
        })
    }

    /// `findTrust`: complete evaluator groups about the subject, in evaluator order, never combined.
    pub(crate) fn find_trust(
        &self,
        lookup: &Lookup<IdentityId>,
    ) -> Result<Found<IdentityId>, Error> {
        tracing::trace!("Answering an exact Discovery trust lookup");
        let groups = self
            .latest
            .iter()
            .filter_map(|(k, group)| match k {
                RecordKey::Trust(_, subject) if *subject == lookup.target => Some(group.clone()),
                _ => None,
            })
            .collect();
        Ok(Found {
            target: lookup.target,
            records: whole(groups, lookup.record_limit)?,
            indexers: self.candidates(keys::trust_key(lookup.target), lookup.indexer_limit)?,
        })
    }

    /// `listIdentities`: known identity IDs strictly after `after`, and whether another one follows the page.
    pub(crate) fn list_identities(
        &self,
        after: Option<IdentityId>,
        limit: u32,
    ) -> (Vec<IdentityId>, bool) {
        tracing::trace!("Paging known Discovery identities");
        let mut known: BTreeSet<IdentityId> = self.observed.iter().copied().collect();
        for (key, group) in &self.latest {
            match key {
                RecordKey::Address(id) => {
                    known.insert(*id);
                }
                RecordKey::Share(host, _) => {
                    known.insert(*host);
                }
                RecordKey::Trust(evaluator, subject) => {
                    known.insert(*evaluator);
                    known.insert(*subject);
                }
            }
            debug_assert!(!group.is_empty());
        }
        page(
            known.into_iter().filter(|id| after.is_none_or(|a| *id > a)),
            limit,
        )
    }

    /// `listTrust`: current latest trust records strictly after the cursor in `(evaluator, subject, record ID)` order.
    pub(crate) fn list_trust(
        &self,
        after: Option<TrustCursor>,
        limit: u32,
    ) -> (Vec<Vec<u8>>, bool) {
        tracing::trace!("Paging current Discovery trust records");
        let mut records: Vec<(TrustCursor, &Record)> = Vec::new();
        for (key, group) in &self.latest {
            if let RecordKey::Trust(evaluator, subject) = key {
                for record in group {
                    let position = TrustCursor {
                        evaluator: *evaluator,
                        subject: *subject,
                        record: record.id(),
                    };
                    records.push((position, record));
                }
            }
        }
        records.sort_by_key(|(position, _)| *position);
        let (page, more) = page(
            records
                .into_iter()
                .filter(|(position, _)| after.is_none_or(|a| *position > a)),
            limit,
        );
        (
            page.into_iter().map(|(_, r)| r.bytes().to_vec()).collect(),
            more,
        )
    }

    /// Candidate indexer entries near `key`: every tied latest address record of each believed indexer, nearest first,
    /// returned as complete candidate groups within `limit` entries (CR2SE bugs/0014).
    pub(crate) fn candidates(
        &self,
        key: DiscoveryKey,
        limit: u32,
    ) -> Result<Vec<Candidate>, Error> {
        let mut groups: Vec<(IdentityId, Vec<Candidate>)> = self
            .indexers
            .iter()
            .filter_map(|id| {
                let group = self.latest.get(&RecordKey::Address(*id))?;
                let entries = group
                    .iter()
                    .map(|r| Candidate {
                        identity: *id,
                        address_record: r.bytes().to_vec(),
                    })
                    .collect();
                Some((*id, entries))
            })
            .collect();
        groups.sort_by_key(|(id, _)| keys::distance(*id, key));
        whole(groups.into_iter().map(|(_, g)| g).collect(), limit)
    }
}

/// Concatenate complete groups in order while they fit in `limit` items.
/// # Errors
/// `Limit` when the first nonempty group alone exceeds `limit`, which a caller must report before acceptance.
pub(crate) fn whole<T: Clone + Grouped>(
    groups: Vec<Vec<T>>,
    limit: u32,
) -> Result<Vec<T::Item>, Error> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut out = Vec::new();
    for (index, group) in groups.into_iter().filter(|g| !g.is_empty()).enumerate() {
        if out.len() + group.len() > limit {
            if index == 0 {
                return Err(Error::Limit);
            }
            break;
        }
        out.extend(group.into_iter().map(Grouped::item));
    }
    Ok(out)
}

/// How a grouped value becomes a returned item: records return their exact bytes, candidates themselves.
pub(crate) trait Grouped {
    /// The returned item.
    type Item;
    /// Convert into the returned item.
    fn item(self) -> Self::Item;
}

impl Grouped for &Record {
    type Item = Vec<u8>;
    fn item(self) -> Vec<u8> {
        self.bytes().to_vec()
    }
}

impl Grouped for Candidate {
    type Item = Candidate;
    fn item(self) -> Candidate {
        self
    }
}

// The first `limit` items and whether another item follows them.
fn page<T>(mut items: impl Iterator<Item = T>, limit: u32) -> (Vec<T>, bool) {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let page: Vec<T> = items.by_ref().take(limit).collect();
    (page, items.next().is_some())
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
