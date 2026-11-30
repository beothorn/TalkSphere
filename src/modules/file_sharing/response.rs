//! File Sharing invocation results (CR2SE Public File Sharing sections 12 to 14).
//!
//! Callers: the host producing a result, the provider adapter and the requester client and checks. Every result names its
//! operation and exact price; the manifest and data bytes are decoded only structurally here and judged by the local checks.
use super::{error::Error, request::Range};
use crate::modules::{
    discovery::codec::ShareId,
    services::{
        fields::{Fields, Out},
        value::Value,
    },
};

/// One decoded File Sharing result. Every variant carries the exact price charged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    /// The canonical manifest.
    Manifest {
        /// The requested share.
        share_id: ShareId,
        /// The manifest bytes.
        manifest: Vec<u8>,
        /// Price.
        price: u64,
    },
    /// Pieces of one file.
    Download {
        /// The requested share.
        share_id: ShareId,
        /// The requested range.
        range: Range,
        /// The pieces concatenated in order.
        data: Vec<u8>,
        /// The range proof of a version 2 download (concatenated tree hashes); `None` in version 1.
        proof: Option<Vec<u8>>,
        /// Price.
        price: u64,
    },
    /// One catalog page.
    Catalog {
        /// Provider time when the page was built, Unix seconds.
        catalog_at: u64,
        /// Canonical Discovery share records, ordered by share ID.
        records: Vec<Vec<u8>>,
        /// Whether another record followed the last returned one.
        more: bool,
        /// Price.
        price: u64,
    },
}

impl Response {
    /// The exact price charged.
    pub fn price(&self) -> u64 {
        match self {
            Self::Manifest { price, .. }
            | Self::Download { price, .. }
            | Self::Catalog { price, .. } => *price,
        }
    }

    /// Encode as an invocation output value.
    pub fn value(&self) -> Value {
        let mut out = Out::new();
        match self {
            Self::Manifest {
                share_id, manifest, ..
            } => {
                out.text("operation", "manifest");
                out.bytes("shareId", &share_id.0);
                out.bytes("manifest", manifest);
            }
            Self::Download {
                share_id,
                range,
                data,
                proof,
                ..
            } => {
                out.text("operation", "download");
                out.bytes("shareId", &share_id.0);
                out.u32("fileIndex", range.file_index);
                out.u32("firstPiece", range.first_piece);
                out.u32("pieceCount", range.piece_count);
                out.bytes("data", data);
                if let Some(proof) = proof {
                    out.bytes("proof", proof);
                }
            }
            Self::Catalog {
                catalog_at,
                records,
                more,
                ..
            } => {
                out.text("operation", "catalog");
                out.u64("catalogAt", *catalog_at);
                out.byte_list("shareRecords", records.iter().map(Vec::as_slice));
                out.bool("more", *more);
            }
        }
        out.u64("price", self.price());
        out.finish()
    }

    /// Decode an invocation output value.
    /// # Errors
    /// `Invalid` for a non-object, duplicate names, an unknown operation or a missing, mistyped or wrongly sized field.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        tracing::trace!("Decoding a File Sharing invocation result");
        let f = Fields::new(value)?;
        let price = f.u64("price")?;
        Ok(match f.text("operation")? {
            "manifest" => Self::Manifest {
                share_id: ShareId(f.array("shareId")?),
                manifest: f.bytes("manifest")?.to_vec(),
                price,
            },
            "download" => Self::Download {
                share_id: ShareId(f.array("shareId")?),
                range: Range {
                    file_index: f.u32("fileIndex")?,
                    first_piece: f.u32("firstPiece")?,
                    piece_count: f.u32("pieceCount")?,
                },
                data: f.bytes("data")?.to_vec(),
                proof: f
                    .has("proof")
                    .then(|| f.bytes("proof").map(<[u8]>::to_vec))
                    .transpose()?,
                price,
            },
            "catalog" => Self::Catalog {
                catalog_at: f.u64("catalogAt")?,
                records: f
                    .byte_list("shareRecords")?
                    .into_iter()
                    .map(<[u8]>::to_vec)
                    .collect(),
                more: f.bool("more")?,
                price,
            },
            _ => return Err(Error::Invalid),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every result form round trips and malformed results are refused.
    #[test]
    fn responses_round_trip() {
        let id = ShareId([1; 32]);
        let all = [
            Response::Manifest {
                share_id: id,
                manifest: vec![1, 2],
                price: 1,
            },
            Response::Download {
                share_id: id,
                range: Range {
                    file_index: 0,
                    first_piece: 1,
                    piece_count: 1,
                },
                data: vec![9],
                proof: None,
                price: 1,
            },
            Response::Catalog {
                catalog_at: 5,
                records: vec![vec![7]],
                more: true,
                price: 3,
            },
        ];
        for response in &all {
            assert_eq!(Response::parse(&response.value()).as_ref(), Ok(response));
        }
        let Value::Object(fields) = all[0].value() else {
            unreachable!()
        };
        let without: Vec<_> = fields
            .iter()
            .filter(|(n, _)| n != "price")
            .cloned()
            .collect();
        assert_eq!(
            Response::parse(&Value::Object(without)),
            Err(Error::Invalid)
        );
        let mut unknown = fields.clone();
        unknown[0].1 = Value::String("probe".into());
        assert_eq!(
            Response::parse(&Value::Object(unknown)),
            Err(Error::Invalid)
        );
    }
}
