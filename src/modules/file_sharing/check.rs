//! The requester's local verification of manifest, download and catalog results (CR2SE Public File Sharing section 15).
//!
//! Callers: the requester client before it accepts a result, the downloader and `node-ctl`. No remote check exists and no
//! check price is charged. A complete result that breaks a property is `Fail`; a missing requirement such as an unusable
//! original request or an unavailable validated manifest is `Inconclusive`. A pass proves only that bytes match the share
//! identifier or manifest, never authorship, safety or continued availability, and a check changes no accounting or trust.
use super::{
    manifest::{Limits, Manifest},
    request::{Range, Request},
    response::Response,
    terms::Terms,
};
use crate::modules::{
    cryptography::primitives::hash,
    discovery::codec::{Body, Record, ShareId},
    identity::api::IdentityId,
    services::handler::Check,
};

/// Check a manifest result against the requested share: the price, the echoed ID, the length within the requester's bound and
/// the offering's, the SHA-256 and only then the canonical format.
pub fn manifest(request: &Request, response: &Response, terms: &Terms, files: u32) -> Check {
    tracing::trace!("Checking a returned manifest");
    let Request::Manifest {
        share_id,
        maximum_manifest_bytes,
    } = request
    else {
        return Check::Inconclusive;
    };
    if request.check_limits(terms).is_err() {
        return Check::Inconclusive;
    }
    let Response::Manifest {
        share_id: echoed,
        manifest,
        price,
    } = response
    else {
        return Check::Fail;
    };
    let length = manifest.len() as u64;
    let bounded = length >= 1
        && length <= (*maximum_manifest_bytes).min(terms.maximum_manifest_bytes)
        && echoed == share_id;
    if !bounded || terms.manifest_price(length) != Ok(*price) {
        return Check::Fail;
    }
    // The hash is compared before the nested records are parsed.
    if hash::sha256(manifest, manifest.len()).ok() != Some(share_id.0) {
        return Check::Fail;
    }
    let limits = Limits {
        bytes: *maximum_manifest_bytes,
        files: files.min(terms.maximum_files),
    };
    match Manifest::decode(manifest, limits) {
        Ok(_) => Check::Pass,
        // A valid share the local file limit cannot hold is unjudged rather than a provider failure.
        Err(super::Error::Limit) => Check::Inconclusive,
        Err(_) => Check::Fail,
    }
}

/// Check a download result against the verified manifest of the requested share: echoed range, price, exact length and every
/// piece hash.
pub fn download(
    request: &Request,
    response: &Response,
    manifest: &Manifest,
    terms: &Terms,
) -> Check {
    tracing::trace!("Checking returned pieces");
    let Request::Download { share_id, range } = request else {
        return Check::Inconclusive;
    };
    // Only the manifest of exactly this share can judge the bytes.
    if manifest.id() != *share_id {
        return Check::Inconclusive;
    }
    let Ok(expected) = range.bytes(manifest, terms) else {
        return Check::Inconclusive;
    };
    let Response::Download {
        share_id: echoed,
        range: returned,
        data,
        price,
    } = response
    else {
        return Check::Fail;
    };
    if echoed != share_id
        || returned != range
        || data.len() as u64 != expected
        || terms.download_price(expected) != Ok(*price)
        || !pieces_match(manifest, range, data)
    {
        return Check::Fail;
    }
    Check::Pass
}

/// Whether `data` is exactly the pieces of `range`, each matching its manifest hash.
pub fn pieces_match(manifest: &Manifest, range: &Range, data: &[u8]) -> bool {
    let Some(file) = manifest.files().get(range.file_index as usize) else {
        return false;
    };
    let chunks = data.chunks(manifest.piece_size().bytes() as usize);
    let expected = file
        .pieces
        .iter()
        .skip(range.first_piece as usize)
        .take(range.piece_count as usize);
    chunks.len() == range.piece_count as usize
        && chunks
            .zip(expected)
            .all(|(chunk, h)| hash::sha256(chunk, chunk.len()).ok() == Some(*h))
}

/// Check a catalog page from the authenticated `provider`: the price, every record a canonical positive share record signed by
/// the provider that was current and within the offering's lifetime and skew at `catalogAt`, strictly ascending share IDs
/// after the cursor, at most `limit` records and `more` only on a full page.
pub fn catalog(
    request: &Request,
    response: &Response,
    terms: &Terms,
    provider: IdentityId,
) -> Check {
    tracing::trace!("Checking a returned catalog page");
    let Request::Catalog { after, limit } = request else {
        return Check::Inconclusive;
    };
    if request.check_limits(terms).is_err() {
        return Check::Inconclusive;
    }
    let Response::Catalog {
        catalog_at,
        records,
        more,
        price,
    } = response
    else {
        return Check::Fail;
    };
    if *price != terms.catalog_price
        || records.len() > *limit as usize
        || (*more && records.len() != *limit as usize)
    {
        return Check::Fail;
    }
    let Some(latest_issue) = catalog_at.checked_add(terms.maximum_catalog_clock_skew_seconds)
    else {
        return Check::Fail;
    };
    let mut previous: Option<ShareId> = *after;
    for bytes in records {
        let Ok(record) = Record::decode(bytes, 1) else {
            return Check::Fail;
        };
        let claim = record.claim();
        let Body::Share {
            share_id,
            available: true,
        } = claim.body
        else {
            return Check::Fail;
        };
        let lifetime_fits = claim
            .expires_at
            .checked_sub(claim.issued_at)
            .is_some_and(|l| l <= terms.maximum_catalog_record_lifetime_seconds);
        if record.signer() != provider
            || claim.issued_at > latest_issue
            || claim.expires_at <= *catalog_at
            || !lifetime_fits
            || previous.is_some_and(|p| share_id <= p)
        {
            return Check::Fail;
        }
        previous = Some(share_id);
    }
    Check::Pass
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
