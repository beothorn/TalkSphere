//! File Sharing invocation inputs: decoding, encoding, validation against the offering, download ranges and exact prices
//! (CR2SE Public File Sharing sections 11 to 14 and 16).
//!
//! Callers: the provider before quoting, the requester client building and checking invocations, and the downloader choosing
//! ranges. Each operation has exactly its own known fields; a known field of another operation is rejected and unknown fields
//! are ignored. A download range is judged against a validated manifest with subtraction-safe arithmetic, and `D`, the exact
//! number of file bytes returned, decides its price.
use super::{error::Error, manifest::Manifest, terms::Terms};
use crate::modules::{
    discovery::codec::ShareId,
    services::{
        fields::{Fields, Out},
        value::Value,
    },
};

/// Every known input field of the shared schema.
const KNOWN: [&str; 8] = [
    "operation",
    "shareId",
    "maximumManifestBytes",
    "fileIndex",
    "firstPiece",
    "pieceCount",
    "afterShareId",
    "limit",
];

/// A consecutive range of pieces of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// The file's position in the manifest.
    pub file_index: u32,
    /// First returned piece.
    pub first_piece: u32,
    /// Number of consecutive pieces, at least one.
    pub piece_count: u32,
}

/// One decoded File Sharing invocation input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The canonical manifest of a share, if no longer than the requester's bound.
    Manifest {
        /// The share.
        share_id: ShareId,
        /// Longest manifest the requester accepts, in bytes.
        maximum_manifest_bytes: u64,
    },
    /// Consecutive pieces of one file.
    Download {
        /// The share.
        share_id: ShareId,
        /// The pieces.
        range: Range,
    },
    /// One page of the host's current share records.
    Catalog {
        /// Exclusive share-ID cursor.
        after: Option<ShareId>,
        /// Page size.
        limit: u32,
    },
}

impl Request {
    /// The wire operation name.
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Manifest { .. } => "manifest",
            Self::Download { .. } => "download",
            Self::Catalog { .. } => "catalog",
        }
    }

    /// Decode an invocation input value.
    /// # Errors
    /// `Invalid` for a non-object, duplicate names, an unknown operation, a missing, mistyped or wrongly sized field, or a
    /// known field of another operation.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        tracing::trace!("Decoding a File Sharing invocation input");
        let f = Fields::new(value)?;
        let share = |name: &str| f.array(name).map(ShareId);
        Ok(match f.text("operation")? {
            "manifest" => {
                f.only(&KNOWN, &["operation", "shareId", "maximumManifestBytes"])?;
                Self::Manifest {
                    share_id: share("shareId")?,
                    maximum_manifest_bytes: f.u64("maximumManifestBytes")?,
                }
            }
            "download" => {
                f.only(
                    &KNOWN,
                    &[
                        "operation",
                        "shareId",
                        "fileIndex",
                        "firstPiece",
                        "pieceCount",
                    ],
                )?;
                Self::Download {
                    share_id: share("shareId")?,
                    range: Range {
                        file_index: f.u32("fileIndex")?,
                        first_piece: f.u32("firstPiece")?,
                        piece_count: f.u32("pieceCount")?,
                    },
                }
            }
            "catalog" => {
                f.only(&KNOWN, &["operation", "afterShareId", "limit"])?;
                Self::Catalog {
                    after: f.optional_array("afterShareId")?.map(ShareId),
                    limit: f.u32("limit")?,
                }
            }
            _ => return Err(Error::Invalid),
        })
    }

    /// Encode as an invocation input value.
    pub fn value(&self) -> Value {
        let mut out = Out::new();
        out.text("operation", self.operation());
        match self {
            Self::Manifest {
                share_id,
                maximum_manifest_bytes,
            } => {
                out.bytes("shareId", &share_id.0);
                out.u64("maximumManifestBytes", *maximum_manifest_bytes);
            }
            Self::Download { share_id, range } => {
                out.bytes("shareId", &share_id.0);
                out.u32("fileIndex", range.file_index);
                out.u32("firstPiece", range.first_piece);
                out.u32("pieceCount", range.piece_count);
            }
            Self::Catalog { after, limit } => {
                if let Some(after) = after {
                    out.bytes("afterShareId", &after.0);
                }
                out.u32("limit", *limit);
            }
        }
        out.finish()
    }

    /// Check the limits that need no manifest: the manifest bound and the catalog page size.
    /// # Errors
    /// `Invalid` for a manifest bound below 70 or above the offering's, or a page outside `1 ..= maximumCatalogResults`.
    pub fn check_limits(&self, terms: &Terms) -> Result<(), Error> {
        tracing::trace!("Checking File Sharing request limits");
        let ok = match self {
            Self::Manifest {
                maximum_manifest_bytes,
                ..
            } => (super::terms::MINIMUM_MANIFEST_BYTES..=terms.maximum_manifest_bytes)
                .contains(maximum_manifest_bytes),
            Self::Download { range, .. } => range.piece_count > 0,
            Self::Catalog { limit, .. } => (1..=terms.maximum_catalog_results).contains(limit),
        };
        if ok { Ok(()) } else { Err(Error::Invalid) }
    }
}

impl Range {
    /// The exact number of file bytes of this range in `manifest`, within the offering's download bound.
    ///
    /// The range is valid only when the file exists, the first piece exists and
    /// `pieceCount <= filePieceCount - firstPiece`.
    /// # Errors
    /// `Invalid` for a file or piece outside the manifest (including any range of an empty file), a zero count or more
    /// bytes than `maximumDownloadBytes`.
    pub fn bytes(&self, manifest: &Manifest, terms: &Terms) -> Result<u64, Error> {
        tracing::trace!("Computing the exact bytes of a download range");
        let file = usize::try_from(self.file_index)
            .ok()
            .and_then(|i| manifest.files().get(i))
            .ok_or(Error::Invalid)?;
        let count = u32::try_from(file.pieces.len()).map_err(|_| Error::Invalid)?;
        let remaining = count.checked_sub(self.first_piece).ok_or(Error::Invalid)?;
        if self.piece_count == 0 || remaining == 0 || self.piece_count > remaining {
            return Err(Error::Invalid);
        }
        let piece = manifest.piece_size();
        let (offset, _) = piece.bounds(file.size, self.first_piece)?;
        let last = self.first_piece + (self.piece_count - 1);
        let (last_offset, last_length) = piece.bounds(file.size, last)?;
        let bytes = last_offset
            .checked_add(last_length)
            .and_then(|end| end.checked_sub(offset))
            .ok_or(Error::Invalid)?;
        if bytes == 0 || bytes > terms.maximum_download_bytes {
            return Err(Error::Invalid);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
