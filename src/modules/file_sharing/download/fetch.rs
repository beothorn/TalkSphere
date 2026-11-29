//! Downloading one share from several hosts under per-host spending bounds (CR2SE sections 18 and 19).
//!
//! Callers: `node-ctl files-download` and composition, which performs each paid invocation through the injected [`Hosts`].
//! The manifest is obtained from the first host that returns a verified one. Missing pieces are then requested in
//! consecutive ranges, each host in turn under its own offering, price and bound, and every answer is checked before its
//! pieces are stored; matching pieces of a rejected answer are still kept. A host that refuses, answers wrongly or exhausts
//! its bound is not asked again. An ambiguous accepted invocation is never retried: its pieces are reported as uncertain and
//! left for a later, explicit run.
use super::pieces::Pieces;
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
use std::{collections::BTreeSet, sync::Arc};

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
    /// `(file index, piece index)` still missing, including uncertain ones.
    pub missing: Vec<(u32, u32)>,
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
}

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
    };
    let mut stored = 0;
    let mut uncertain = BTreeSet::new();
    let manifest = match store.manifest(share) {
        Some(manifest) => Some(manifest),
        None => fetch_manifest(share, store, &mut run)?,
    };
    if let Some(manifest) = &manifest {
        let mut next_host = 0;
        loop {
            let wanted: Vec<(u32, u32)> = store
                .missing(share)?
                .into_iter()
                .filter(|p| !uncertain.contains(p))
                .collect();
            let Some(&(file, first)) = wanted.first() else {
                break;
            };
            // The hosts are asked in turn; one that cannot take this range is skipped for it.
            let candidates: Vec<usize> =
                (0..count).map(|i| (next_host + i) % count.max(1)).collect();
            let mut progressed = false;
            for host in candidates {
                let Some(terms) = run.terms(host) else {
                    continue;
                };
                let Some(range) = largest_range(manifest, &terms, &wanted, file, first) else {
                    continue;
                };
                let request = Request::Download {
                    share_id: share,
                    range,
                };
                let Ok(bytes) = range.bytes(manifest, &terms) else {
                    continue;
                };
                let Ok(price) = terms.download_price(bytes) else {
                    continue;
                };
                if price > run.remaining(host) {
                    run.dropped[host] = Some(Dropped::Bound);
                    continue;
                }
                progressed = true;
                next_host = (host + 1) % count.max(1);
                match run.hosts.fetch(host, &request, Some(manifest), price) {
                    Ok((response, charged)) => {
                        run.spent[host] = run.spent[host].saturating_add(charged.min(price));
                        let passed =
                            check::download(&request, &response, manifest, &terms) == Check::Pass;
                        // Pieces that match their hashes are kept even from an answer that fails as a whole.
                        if let Response::Download { data, .. } = &response {
                            let before = store.missing(share)?.len();
                            let _ = store.record(share, &range, data);
                            stored += (before - store.missing(share)?.len()) as u32;
                        }
                        if !passed {
                            run.dropped[host] = Some(Dropped::Failed);
                        }
                    }
                    Err(error) => {
                        if error == Error::Unknown {
                            for piece in range.first_piece..range.first_piece + range.piece_count {
                                uncertain.insert((range.file_index, piece));
                            }
                        }
                        run.refuse(host, error);
                    }
                }
                break;
            }
            if !progressed {
                break;
            }
        }
    }
    let missing = match &manifest {
        Some(_) => store.missing(share)?,
        None => Vec::new(),
    };
    let complete = match &manifest {
        Some(m) => {
            missing.is_empty()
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
        if bound < terms.manifest_price(super::super::terms::MINIMUM_MANIFEST_BYTES)? {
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

// The longest run of consecutive wanted pieces from `first` that the offering's download bound allows.
fn largest_range(
    manifest: &Manifest,
    terms: &Terms,
    wanted: &[(u32, u32)],
    file: u32,
    first: u32,
) -> Option<Range> {
    let consecutive = wanted
        .iter()
        .enumerate()
        .take_while(|(i, (f, p))| *f == file && *p == first + *i as u32)
        .count() as u32;
    let piece = u64::from(manifest.piece_size().bytes());
    let allowed = u32::try_from(terms.maximum_download_bytes / piece).unwrap_or(u32::MAX);
    let mut count = consecutive.min(allowed.max(1));
    while count > 0 {
        let range = Range {
            file_index: file,
            first_piece: first,
            piece_count: count,
        };
        if range.bytes(manifest, terms).is_ok() {
            return Some(range);
        }
        count -= 1;
    }
    None
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
