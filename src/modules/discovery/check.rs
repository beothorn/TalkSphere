//! Requester-side Discovery checks: the local check of a lookup or listing, validation of an index result, and the outcome of
//! the included retention check (CR2SE Discovery section 23).
//!
//! Callers: the requester client after each paid call, the Services check rules and `node-ctl`. A local check returns `Pass`
//! only when every returned record decodes and verifies, has the requested kind and key, is current, belongs to a latest tie
//! (never a superseded record), appears in the required order inside complete groups and within the limits, and every
//! candidate entry is internally valid. `Fail` means the complete output contradicts one of those properties; `Inconclusive`
//! means the request itself cannot be judged. A pass never proves completeness, reachability, possession or honest scores,
//! and no check changes Ledger trust.
use super::{
    codec::{Body, Record, RecordId, RecordKey},
    currency::Window,
    keys::{self, DiscoveryKey},
    request::{Lookup, Request, TrustCursor},
    response::{Candidate, Found, Response},
    terms::Terms,
};
use crate::modules::services::handler::Check;

/// Locally check a lookup or listing `response` against its original `request`, the selected `terms` and the requester's
/// `window` at local time `now`.
pub fn verify(
    request: &Request,
    response: &Response,
    terms: &Terms,
    window: Window,
    now: u64,
) -> Check {
    tracing::trace!("Locally checking a Discovery lookup or listing result");
    let Ok(price) = request.price(terms) else {
        return Check::Inconclusive;
    };
    if response.price() != price {
        return Check::Fail;
    }
    let endpoints = terms.maximum_endpoints_per_record;
    let valid = match (request, response) {
        (Request::ResolveIdentity(l), Response::ResolveIdentity(f, _)) => exact(
            l,
            f,
            keys::identity_key(l.target),
            endpoints,
            window,
            now,
            |r| r.key() == RecordKey::Address(l.target),
        )
        .is_some_and(|groups| groups.len() <= 1),
        (Request::LocateShare(l), Response::LocateShare(f, _)) => {
            let key = keys::share_key(l.target);
            exact(
                l,
                f,
                key,
                endpoints,
                window,
                now,
                |r| matches!(r.claim().body, Body::Share { share_id, .. } if share_id == l.target),
            )
            .is_some_and(|groups| {
                let positive = groups.iter().all(|g| {
                    g.iter().any(|r| {
                        matches!(
                            r.claim().body,
                            Body::Share {
                                available: true,
                                ..
                            }
                        )
                    })
                });
                let order: Vec<_> = groups
                    .iter()
                    .map(|g| (keys::distance(g[0].signer(), key), g[0].signer()))
                    .collect();
                positive && order.windows(2).all(|p| p[0] < p[1])
            })
        }
        (Request::FindTrust(l), Response::FindTrust(f, _)) => exact(
            l,
            f,
            keys::trust_key(l.target),
            endpoints,
            window,
            now,
            |r| matches!(r.claim().body, Body::Trust { subject, .. } if subject == l.target),
        )
        .is_some_and(|groups| {
            let order: Vec<_> = groups.iter().map(|g| g[0].signer()).collect();
            order.windows(2).all(|p| p[0] < p[1])
        }),
        (
            Request::ListIdentities { after, limit },
            Response::ListIdentities {
                identities, more, ..
            },
        ) => {
            page_shape(identities.len(), *limit, *more)
                && identities.windows(2).all(|p| p[0] < p[1])
                && identities
                    .first()
                    .is_none_or(|first| after.is_none_or(|a| *first > a))
        }
        (Request::ListTrust { after, limit }, Response::ListTrust { records, more, .. }) => {
            trust_page(records, *after, endpoints, window, now)
                .is_some_and(|()| page_shape(records.len(), *limit, *more))
        }
        _ => false,
    };
    if valid { Check::Pass } else { Check::Fail }
}

/// Validate an index result against the exact records submitted and the selected terms: one placement per record in the same
/// order with that record's ID, distinct placement identifiers, the agreed price, and storage end times equal to
/// `min(expiresAt, acceptedAt + maximumIndexRetentionSeconds)`.
pub fn verify_index(records: &[Vec<u8>], response: &Response, terms: &Terms) -> Check {
    tracing::trace!("Checking a Discovery index result against the submitted records");
    let Ok(price) = Request::Index(records.to_vec()).price(terms) else {
        return Check::Inconclusive;
    };
    let Response::Index {
        accepted_at,
        placements,
        price: charged,
    } = response
    else {
        return Check::Fail;
    };
    let Some(horizon) = accepted_at.checked_add(terms.maximum_index_retention_seconds) else {
        return Check::Fail;
    };
    let decoded: Option<Vec<Record>> = records
        .iter()
        .map(|b| Record::decode(b, terms.maximum_endpoints_per_record).ok())
        .collect();
    let Some(decoded) = decoded else {
        return Check::Inconclusive;
    };
    let mut ids: Vec<_> = placements.iter().map(|p| p.index_id).collect();
    ids.sort();
    ids.dedup();
    let matches = placements.len() == decoded.len()
        && ids.len() == placements.len()
        && *charged == price
        && placements.iter().zip(&decoded).all(|(p, r)| {
            p.record_id == r.id() && p.stored_until == r.claim().expires_at.min(horizon)
        });
    if matches { Check::Pass } else { Check::Fail }
}

/// The outcome of the included retention check of a placement whose original record bytes are `expected` and ID `record_id`.
///
/// `evidence` is the complete returned record, if any; `timely` says whether it, or the `unavailable` report, arrived on the
/// original stream within `checkResponseSeconds`. A timely `discovery_record_unavailable` report is a failure; every other
/// refusal, a missing, late or incomplete response is inconclusive.
pub fn retention(
    expected: &[u8],
    record_id: RecordId,
    evidence: Option<&[u8]>,
    unavailable: bool,
    timely: bool,
) -> Check {
    tracing::trace!("Computing a Discovery retention-check outcome");
    if !timely {
        return Check::Inconclusive;
    }
    if unavailable {
        return Check::Fail;
    }
    let Some(evidence) = evidence else {
        return Check::Inconclusive;
    };
    let id_matches = Record::decode(evidence, u16::MAX).is_ok_and(|r| r.id() == record_id);
    if evidence == expected && id_matches {
        Check::Pass
    } else {
        Check::Fail
    }
}

// Check an exact lookup's echoed selector, records and candidates, returning its record groups in order when valid. A group is
// a run of records with the same supersession key, all at one version, in strictly ascending record-ID order; a key may form
// only one group.
fn exact<T: PartialEq>(
    lookup: &Lookup<T>,
    found: &Found<T>,
    key: DiscoveryKey,
    endpoints: u16,
    window: Window,
    now: u64,
    selected: impl Fn(&Record) -> bool,
) -> Option<Vec<Vec<Record>>> {
    if found.target != lookup.target
        || found.records.len() > lookup.record_limit as usize
        || !candidates(
            &found.indexers,
            key,
            lookup.indexer_limit,
            endpoints,
            window,
            now,
        )
    {
        return None;
    }
    let mut groups: Vec<Vec<Record>> = Vec::new();
    for bytes in &found.records {
        let record = Record::decode(bytes, endpoints).ok()?;
        if !window.is_current(&record, now) || !selected(&record) {
            return None;
        }
        match groups.last_mut() {
            Some(group) if group[0].key() == record.key() => {
                let last = group.last()?;
                if last.version() != record.version() || last.id() >= record.id() {
                    return None;
                }
                group.push(record);
            }
            _ => {
                if groups.iter().any(|g| g[0].key() == record.key()) {
                    return None;
                }
                groups.push(vec![record]);
            }
        }
    }
    Some(groups)
}

// Every candidate entry is a current address record signed by its identity, entries are ordered by distance then record ID
// without duplicates, and one identity's entries are contiguous and tied.
fn candidates(
    entries: &[Candidate],
    key: DiscoveryKey,
    limit: u32,
    endpoints: u16,
    window: Window,
    now: u64,
) -> bool {
    if entries.len() > limit as usize {
        return false;
    }
    let mut previous: Option<([u8; 32], Record)> = None;
    for entry in entries {
        let Ok(record) = Record::decode(&entry.address_record, endpoints) else {
            return false;
        };
        if record.key() != RecordKey::Address(entry.identity) || !window.is_current(&record, now) {
            return false;
        }
        let distance = keys::distance(entry.identity, key);
        if let Some((d, last)) = &previous {
            let same = last.signer() == record.signer();
            let ordered = if same {
                last.version() == record.version() && last.id() < record.id()
            } else {
                *d < distance
            };
            if !ordered {
                return false;
            }
        }
        previous = Some((distance, record));
    }
    true
}

// A trust page: current trust records in strictly ascending (evaluator, subject, record ID) order after the cursor, with
// records of one evaluator and subject all at one version.
fn trust_page(
    records: &[Vec<u8>],
    after: Option<TrustCursor>,
    endpoints: u16,
    window: Window,
    now: u64,
) -> Option<()> {
    let mut previous: Option<(TrustCursor, (u64, u64))> = after.map(|a| (a, (0, 0)));
    let mut first = true;
    for bytes in records {
        let record = Record::decode(bytes, endpoints).ok()?;
        let Body::Trust { subject, .. } = record.claim().body else {
            return None;
        };
        if !window.is_current(&record, now) {
            return None;
        }
        let position = TrustCursor {
            evaluator: record.signer(),
            subject,
            record: record.id(),
        };
        if let Some((last, version)) = previous {
            let same_key = (last.evaluator, last.subject) == (position.evaluator, position.subject);
            // The cursor's version is unknown, so only records inside this page are compared for ties.
            if last >= position || (same_key && !first && version != record.version()) {
                return None;
            }
        }
        previous = Some((position, record.version()));
        first = false;
    }
    Some(())
}

// A page holds at most `limit` entries, and `more` can be true only for a full page.
fn page_shape(count: usize, limit: u32, more: bool) -> bool {
    count <= limit as usize && (!more || count == limit as usize)
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
