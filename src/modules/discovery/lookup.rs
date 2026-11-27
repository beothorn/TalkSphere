//! Bounded iterative lookup: a requester-controlled sequence of separately paid Discovery queries that follows referrals
//! (CR2SE Discovery section 20).
//!
//! Callers: `node-ctl discovery-lookup` and node composition. The lookup starts from bootstrap indexers (configured contacts and
//! remembered indexers), always queries the closest unqueried candidate to the target's discovery key, verifies each answer
//! locally, keeps the verified matching records and adds the referred candidates. Every query is a separate paid invocation
//! performed by the injected [`Hop`] under its own spending bound; no provider ever spends on the requester's behalf. The
//! lookup stops when it has enough verified records, when no usable candidate remains, or when its query or credit budget is
//! spent. Identities are queried at most once, the frontier and the referrals taken from one source are capped, and a
//! referral is only a hint: the hop must authenticate the referred identity when it connects.
use super::{
    check,
    codec::{Record, RecordId, ShareId},
    currency::Window,
    error::Error,
    keys::{self, DiscoveryKey},
    request::{Lookup, Request},
    response::Response,
    terms::Terms,
};
use crate::modules::{identity::api::IdentityId, services::handler::Check};
use std::collections::{BTreeMap, BTreeSet};

/// What is looked up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Address records of an identity.
    Identity(IdentityId),
    /// Availability records of a share.
    Share(ShareId),
    /// Published trust records about a subject.
    Trust(IdentityId),
}

impl Target {
    /// The discovery key candidates are ranked against.
    pub fn key(self) -> DiscoveryKey {
        match self {
            Self::Identity(id) => keys::identity_key(id),
            Self::Share(share) => keys::share_key(share),
            Self::Trust(subject) => keys::trust_key(subject),
        }
    }

    // The exact lookup request with these limits.
    fn request(self, record_limit: u32, indexer_limit: u32) -> Request {
        match self {
            Self::Identity(target) => Request::ResolveIdentity(Lookup {
                target,
                record_limit,
                indexer_limit,
            }),
            Self::Share(target) => Request::LocateShare(Lookup {
                target,
                record_limit,
                indexer_limit,
            }),
            Self::Trust(target) => Request::FindTrust(Lookup {
                target,
                record_limit,
                indexer_limit,
            }),
        }
    }
}

/// The requester's limits for one lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most paid queries.
    pub queries: u32,
    /// Most credits spent in total, across all indexers and issuers.
    pub credits: u64,
    /// Most candidates kept in the frontier.
    pub frontier: usize,
    /// Most new candidates taken from one answer.
    pub per_source: usize,
    /// Stop once this many distinct verified records were found.
    pub enough: usize,
    /// Record limit of each query.
    pub record_limit: u32,
    /// Candidate limit of each query.
    pub indexer_limit: u32,
}

impl Default for Limits {
    /// Eight queries, 64 credits, a frontier of 32, eight referrals per source, stop at the first verified record, and
    /// 16 records and 16 candidates per query.
    fn default() -> Self {
        Self {
            queries: 8,
            credits: 64,
            frontier: 32,
            per_source: 8,
            enough: 1,
            record_limit: 16,
            indexer_limit: 16,
        }
    }
}

/// One candidate indexer: its identity and, when known, a current address record it signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The indexer identity.
    pub identity: IdentityId,
    /// A verified address record of that identity, used to reach it; `None` for a bootstrap contact reached otherwise.
    pub address: Option<Record>,
}

/// One paid query at one indexer, performed by composition.
pub trait Hop {
    /// Connect to and authenticate `candidate`, read its Board, and invoke `request` under its Discovery offering for at most
    /// `maximum` credits. Returns the result, the offering's terms and the credits actually charged.
    /// # Errors
    /// Any failure (unreachable, wrong identity, no compatible offering, price above `maximum`, refusal, unknown outcome);
    /// the lookup then continues with another candidate.
    fn query(
        &mut self,
        candidate: &Candidate,
        request: &Request,
        maximum: u64,
    ) -> Result<(Response, Terms, u64), Error>;
}

/// Why a lookup stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Enough verified records were found.
    Enough,
    /// No unqueried candidate remains.
    Exhausted,
    /// The query budget is spent.
    Queries,
    /// The credit budget is spent.
    Credits,
}

/// What happened at one queried candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Visit {
    /// The answer passed its local check; it contributed these new records and referrals.
    Answered {
        /// Credits charged.
        price: u64,
        /// Newly verified record IDs.
        records: usize,
        /// Newly added candidates.
        referrals: usize,
    },
    /// The answer did not pass its local check; nothing from it was used.
    Rejected {
        /// Credits charged.
        price: u64,
    },
    /// The query failed before a usable answer.
    Failed(Error),
}

/// The result of a lookup: locally verified evidence only, never a claim of global absence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Distinct verified matching records, ordered by record ID.
    pub records: Vec<Record>,
    /// Each queried candidate and what happened there, in query order.
    pub visits: Vec<(IdentityId, Visit)>,
    /// Credits spent in total.
    pub spent: u64,
    /// Why the lookup stopped.
    pub stop: Stop,
}

/// Run a bounded iterative lookup for `target` from `bootstrap`, at local time `now` and under the requester's `window`.
pub fn run(
    target: Target,
    bootstrap: Vec<Candidate>,
    limits: Limits,
    window: Window,
    now: u64,
    hop: &mut dyn Hop,
) -> Outcome {
    tracing::trace!("Running a bounded iterative Discovery lookup");
    let key = target.key();
    let mut frontier: BTreeMap<[u8; 32], Candidate> = BTreeMap::new();
    let mut seen: BTreeSet<IdentityId> = BTreeSet::new();
    for candidate in bootstrap {
        if seen.insert(candidate.identity) && frontier.len() < limits.frontier {
            frontier.insert(keys::distance(candidate.identity, key), candidate);
        }
    }
    let mut records: BTreeMap<RecordId, Record> = BTreeMap::new();
    let mut visits = Vec::new();
    let mut spent = 0u64;
    let request = target.request(limits.record_limit, limits.indexer_limit);
    let stop = loop {
        if records.len() >= limits.enough {
            break Stop::Enough;
        }
        if visits.len() >= limits.queries as usize {
            break Stop::Queries;
        }
        let remaining = limits.credits.saturating_sub(spent);
        if remaining == 0 {
            break Stop::Credits;
        }
        let Some((_, candidate)) = frontier.pop_first() else {
            break Stop::Exhausted;
        };
        let (response, terms, price) = match hop.query(&candidate, &request, remaining) {
            Ok(answer) => answer,
            Err(error) => {
                visits.push((candidate.identity, Visit::Failed(error)));
                continue;
            }
        };
        // A hop that reports more than the bound it was given is not believed beyond the bound.
        spent = spent.saturating_add(price.min(remaining));
        if check::verify(&request, &response, &terms, window, now) != Check::Pass {
            visits.push((candidate.identity, Visit::Rejected { price }));
            continue;
        }
        let Some((found_records, found_indexers)) = found(&response) else {
            visits.push((candidate.identity, Visit::Rejected { price }));
            continue;
        };
        let before = records.len();
        for bytes in found_records {
            if let Ok(record) = Record::decode(bytes, u16::MAX) {
                records.entry(record.id()).or_insert(record);
            }
        }
        let mut referrals = 0;
        for entry in found_indexers {
            if referrals >= limits.per_source
                || frontier.len() >= limits.frontier
                || seen.contains(&entry.identity)
            {
                continue;
            }
            let Ok(address) = Record::decode(&entry.address_record, u16::MAX) else {
                continue;
            };
            seen.insert(entry.identity);
            frontier.insert(
                keys::distance(entry.identity, key),
                Candidate {
                    identity: entry.identity,
                    address: Some(address),
                },
            );
            referrals += 1;
        }
        visits.push((
            candidate.identity,
            Visit::Answered {
                price,
                records: records.len() - before,
                referrals,
            },
        ));
    };
    tracing::debug!(
        queries = visits.len(),
        spent,
        records = records.len(),
        ?stop,
        "Discovery lookup finished"
    );
    Outcome {
        records: records.into_values().collect(),
        visits,
        spent,
        stop,
    }
}

// The records and candidates of an exact lookup answer.
fn found(response: &Response) -> Option<(&[Vec<u8>], &[super::response::Candidate])> {
    match response {
        Response::ResolveIdentity(f, _) | Response::FindTrust(f, _) => {
            Some((&f.records, &f.indexers))
        }
        Response::LocateShare(f, _) => Some((&f.records, &f.indexers)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "lookup_tests.rs"]
mod tests;
