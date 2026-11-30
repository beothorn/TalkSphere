//! Downloading one share from several hosts under per-host spending bounds (CR2SE sections 18 and 19).
//!
//! Callers: `node-ctl files-download` and composition, which performs each paid invocation through the injected [`Hosts`].
//! The manifest is obtained from the first host that returns a verified one. Missing pieces are then requested in
//! consecutive ranges, each host in turn under its own offering, price and bound, and every answer is checked before its
//! pieces are stored; matching pieces of a rejected answer are still kept. A host that refuses, answers wrongly or exhausts
//! its bound is not asked again. An ambiguous accepted invocation is never retried: its pieces are reported as uncertain and
//! left for a later, explicit run, while other ranges are still asked of that host until it has had three such outcomes.
use super::pieces::{Gap, Pieces};
use crate::modules::{
    discovery::codec::ShareId,
    file_sharing::{
        check,
        error::Error,
        manifest::Manifest,
        request::{Range, Request},
        response::Response,
        service::client::Manifests,
        terms::Terms,
    },
    identity::api::IdentityId,
    services::handler::Check,
};
use std::{
    collections::{BTreeSet, VecDeque},
    sync::Arc,
};

/// Paid access to the candidate hosts, performed by composition.
pub trait Hosts {
    /// The number of hosts.
    fn count(&self) -> usize;
    /// The identity of a host.
    fn id(&self, host: usize) -> IdentityId;
    /// The host's current offering terms.
    /// # Errors
    /// Any failure to reach it or to read a usable offering.
    fn terms(&mut self, host: usize) -> Result<Terms, Error>;
    /// Invoke `request` at the host, spending at most `bound` credits, and return the result with the credits charged.
    /// `manifest` is the verified manifest of a download.
    /// # Errors
    /// `Unknown` when the invocation may have been accepted but no complete reply arrived; any other error is a refusal that
    /// charged nothing.
    fn fetch(
        &mut self,
        host: usize,
        request: &Request,
        manifest: Option<&Manifest>,
        bound: u64,
    ) -> Result<(Response, u64), Error>;
}

/// The requester's bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// Most credits spent at one host.
    pub per_host: u64,
    /// Most credits spent in total.
    pub total: u64,
}

/// Why a host stopped being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dropped {
    /// Its offering could not be read.
    Unreachable,
    /// It does not have the share.
    Unavailable,
    /// It refused for another reason.
    Refused,
    /// Its answer failed the local check.
    Failed,
    /// An accepted invocation had no complete reply.
    Uncertain,
    /// Its spending bound cannot pay another request.
    Bound,
}

/// What a download did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Whether every file is complete and verified.
    pub complete: bool,
    /// Pieces stored by this run.
    pub stored: u32,
    /// How many pieces are still missing, including uncertain ones.
    pub missing: u64,
    /// Pieces whose request had an unknown outcome; not retried in this run.
    pub uncertain: Vec<(u32, u32)>,
    /// Credits spent per host, in host order.
    pub spent: Vec<u64>,
    /// Hosts dropped, with the reason.
    pub dropped: Vec<(usize, Dropped)>,
}

// The state of one run.
struct Run<'a> {
    hosts: &'a mut dyn Hosts,
    bounds: Bounds,
    spent: Vec<u64>,
    terms: Vec<Option<Terms>>,
    dropped: Vec<Option<Dropped>>,
    /// Requests per host whose outcome stayed unknown.
    unknown: Vec<u32>,
}

/// Unknown outcomes a host may have before it is no longer asked in this run. Each such range is never asked again
/// (it may have been charged), but one slow reply in a download of hours should not end it.
const UNKNOWN_PER_HOST: u32 = 3;

impl Run<'_> {
    // The credits still spendable at a host.
    fn remaining(&self, host: usize) -> u64 {
        let total: u64 = self.spent.iter().sum();
        self.bounds
            .per_host
            .saturating_sub(self.spent[host])
            .min(self.bounds.total.saturating_sub(total))
    }

    // The offering terms of a usable host, dropping it when they cannot be read.
    fn terms(&mut self, host: usize) -> Option<Terms> {
        if self.dropped[host].is_some() {
            return None;
        }
        if self.terms[host].is_none() {
            match self.hosts.terms(host) {
                Ok(terms) => self.terms[host] = Some(terms),
                Err(_) => self.dropped[host] = Some(Dropped::Unreachable),
            }
        }
        self.terms[host]
    }

    // Drop a host after a failed invocation.
    fn refuse(&mut self, host: usize, error: Error) {
        if error == Error::Unknown {
            self.unknown[host] += 1;
            if self.unknown[host] < UNKNOWN_PER_HOST {
                return;
            }
        }
        self.dropped[host] = Some(match error {
            Error::ShareUnavailable => Dropped::Unavailable,
            Error::Unknown => Dropped::Uncertain,
            _ => Dropped::Refused,
        });
    }
}

/// Download `share` into `store` from the hosts, asking only for pieces not already verified.
/// # Errors
/// `Storage` or `Limit` when the local store cannot hold the share; host failures are reported, never returned.
pub fn download(
    share: ShareId,
    store: &Pieces,
    hosts: &mut dyn Hosts,
    bounds: Bounds,
) -> Result<Report, Error> {
    tracing::trace!("Downloading a share from several hosts");
    let count = hosts.count();
    let mut run = Run {
        hosts,
        bounds,
        spent: vec![0; count],
        terms: vec![None; count],
        dropped: vec![None; count],
        unknown: vec![0; count],
    };
    let mut stored = 0;
    let mut uncertain = BTreeSet::new();
    let manifest = match store.manifest(share) {
        Some(manifest) => Some(manifest),
        None => fetch_manifest(share, store, &mut run)?,
    };
    if let Some(manifest) = &manifest {
        // The missing runs are listed once; each request takes the front of the first run, so a large share costs one scan
        // rather than one per request.
        let mut gaps: VecDeque<Gap> = store.gaps(share, usize::MAX)?.into();
        let mut next_host = 0;
        while let Some(&gap) = gaps.front() {
            // The hosts are asked in turn; one that cannot take this range is skipped for it.
            let candidates: Vec<usize> =
                (0..count).map(|i| (next_host + i) % count.max(1)).collect();
            let mut progressed = false;
            for host in candidates {
                let Some(terms) = run.terms(host) else {
                    continue;
                };
                // The longest range the offering allows and the host's remaining bound can pay for.
                let Some((range, price)) =
                    largest_range(manifest, &terms, gap, run.remaining(host))
                else {
                    if largest_range(manifest, &terms, gap, u64::MAX).is_some() {
                        run.dropped[host] = Some(Dropped::Bound);
                    }
                    continue;
                };
                let request = Request::Download {
                    share_id: share,
                    range,
                };
                progressed = true;
                next_host = (host + 1) % count.max(1);
                let mut settled = true;
                match run.hosts.fetch(host, &request, Some(manifest), price) {
                    Ok((response, charged)) => {
                        run.spent[host] = run.spent[host].saturating_add(charged.min(price));
                        // The requester contract already checked this answer before accepting it; storing verifies every
                        // piece again, so one pass over the data decides both. Matching pieces of a failed answer are kept.
                        let passed = match &response {
                            Response::Download { data, proof, .. } => {
                                match store.record(share, &range, data, proof.as_deref()) {
                                    Ok(count) => {
                                        stored += count;
                                        true
                                    }
                                    Err(_) => {
                                        stored += (range.first_piece
                                            ..range.first_piece + range.piece_count)
                                            .filter(|p| store.has(share, range.file_index, *p))
                                            .count()
                                            as u32;
                                        false
                                    }
                                }
                            }
                            _ => false,
                        };
                        if !passed {
                            run.dropped[host] = Some(Dropped::Failed);
                        }
                        // Pieces still missing after a failed answer are asked of the next host.
                        settled = (range.first_piece..range.first_piece + range.piece_count)
                            .all(|p| store.has(share, range.file_index, p));
                    }
                    Err(error) => {
                        if error == Error::Unknown {
                            for piece in range.first_piece..range.first_piece + range.piece_count {
                                uncertain.insert((range.file_index, piece));
                            }
                        } else {
                            settled = false;
                        }
                        run.refuse(host, error);
                    }
                }
                if settled {
                    advance(&mut gaps, range.piece_count);
                }
                break;
            }
            if !progressed {
                break;
            }
        }
    }
    let missing = match &manifest {
        Some(_) => store.missing_count(share)?,
        None => 0,
    };
    let complete = match &manifest {
        Some(m) => {
            missing == 0
                && (0..m.files().len())
                    .all(|file| store.assemble(share, file as u32, |_| Ok(())).is_ok())
        }
        None => false,
    };
    Ok(Report {
        complete,
        stored,
        missing,
        uncertain: uncertain.into_iter().collect(),
        spent: run.spent,
        dropped: run
            .dropped
            .iter()
            .enumerate()
            .filter_map(|(i, d)| d.map(|d| (i, d)))
            .collect(),
    })
}

// The manifest from the first host that returns a verified one, kept in the store.
fn fetch_manifest(
    share: ShareId,
    store: &Pieces,
    run: &mut Run,
) -> Result<Option<Arc<Manifest>>, Error> {
    for host in 0..run.spent.len() {
        let Some(terms) = run.terms(host) else {
            continue;
        };
        let limits = store.manifest_limits();
        let longest = limits.bytes.min(terms.maximum_manifest_bytes);
        let request = Request::Manifest {
            share_id: share,
            maximum_manifest_bytes: longest,
        };
        let Ok(ceiling) = terms.manifest_price(longest) else {
            continue;
        };
        // The exact price is known only from the quote, so the bound is the price of the longest manifest accepted.
        let bound = ceiling.min(run.remaining(host));
        if bound < terms.manifest_price(terms.minimum_manifest_bytes())? {
            run.dropped[host] = Some(Dropped::Bound);
            continue;
        }
        match run.hosts.fetch(host, &request, None, bound) {
            Ok((response, charged)) => {
                run.spent[host] = run.spent[host].saturating_add(charged.min(bound));
                let verified =
                    check::manifest(&request, &response, &terms, limits.files) == Check::Pass;
                if let (true, Response::Manifest { manifest, .. }) = (verified, &response) {
                    let manifest = Manifest::decode(manifest, limits)?;
                    return store.begin(&manifest).map(Some);
                }
                run.dropped[host] = Some(Dropped::Failed);
            }
            Err(error) => run.refuse(host, error),
        }
    }
    Ok(None)
}

// Drop `taken` pieces from the front of the first missing run, and the run itself once it is used up.
fn advance(gaps: &mut VecDeque<Gap>, taken: u32) {
    let Some(front) = gaps.front_mut() else {
        return;
    };
    if taken >= front.count {
        gaps.pop_front();
    } else {
        front.first += taken;
        front.count -= taken;
    }
}

// The longest range from the start of `gap` that the offering's download bound allows and `budget` credits pay for, with
// its exact price.
fn largest_range(
    manifest: &Manifest,
    terms: &Terms,
    gap: Gap,
    budget: u64,
) -> Option<(Range, u64)> {
    let piece = u64::from(manifest.piece_size().bytes());
    let allowed = u32::try_from(terms.maximum_download_bytes / piece).unwrap_or(u32::MAX);
    let mut count = gap.count.min(allowed.max(1));
    while count > 0 {
        let range = Range {
            file_index: gap.file,
            first_piece: gap.first,
            piece_count: count,
        };
        if let Some(price) = range
            .bytes(manifest, terms)
            .ok()
            .and_then(|bytes| terms.download_price(bytes).ok())
            .filter(|price| *price <= budget)
        {
            return Some((range, price));
        }
        count -= 1;
    }
    None
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
