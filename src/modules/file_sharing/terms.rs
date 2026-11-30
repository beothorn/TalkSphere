//! Validation of a File Sharing offering into exact limits and fractional prices.
//!
//! Callers: provider registration, quoting, the requester client and local checks. A price is
//! `max(minimumPrice, ceil(bytes × numerator / denominator))`, computed exactly; catalogs have a fixed price. The maximal
//! prices an offering permits must fit uint64, or the offering is refused before it is published or used.
use super::error::Error;
use crate::modules::{
    board::offering::{Offering, integer},
    identity::api::IdentityId,
    messaging::pricing::{self, Rate},
};
use serde_json::Value;

/// Service identifier of version one.
pub const SERVICE: &str = "cr2se.public-file-sharing";
/// The service version that lists piece hashes in its manifests.
pub const VERSION: u32 = 1;
/// The service version whose manifests carry piece roots and whose downloads carry range proofs (CR2SE section 23).
pub const TREE_VERSION: u32 = 2;
/// The only supported pricing model.
pub const PRICING_MODEL: &str = "cr2se.public-file-sharing.v1";
/// The smallest possible version 1 manifest, in bytes.
pub const MINIMUM_MANIFEST_BYTES: u64 = 70;
/// The smallest possible version 2 manifest, in bytes.
pub const MINIMUM_TREE_MANIFEST_BYTES: u64 = 102;
/// The smallest download bound an offering may advertise, in bytes.
pub const MINIMUM_DOWNLOAD_BOUND: u64 = 16_384;

/// Validated File Sharing terms of version 1 or 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terms {
    /// Service version: [`VERSION`] or [`TREE_VERSION`]. Its manifests have the same format version.
    pub version: u32,
    /// Floor of every manifest and download price.
    pub minimum_price: u64,
    /// Rate per returned manifest byte.
    pub manifest_byte: Rate,
    /// Rate per returned file byte.
    pub download_byte: Rate,
    /// Exact price of one successful catalog.
    pub catalog_price: u64,
    /// Largest manifest returned.
    pub maximum_manifest_bytes: u64,
    /// Largest piece data of one download.
    pub maximum_download_bytes: u64,
    /// Most files of a hosted manifest.
    pub maximum_files: u32,
    /// Most records of one catalog page.
    pub maximum_catalog_results: u32,
    /// Longest `expiresAt - issuedAt` of a catalog record, in seconds.
    pub maximum_catalog_record_lifetime_seconds: u64,
    /// Greatest lead of a record's issue time over the page time, in seconds; zero allowed.
    pub maximum_catalog_clock_skew_seconds: u64,
}

impl Terms {
    /// Validate a provided offering published by `publisher`.
    /// # Errors
    /// `Unsupported` for another service, version or model; `Invalid` for a missing, mistyped or out-of-range field, a zero
    /// denominator, a fixed `price`, a missing `cr2se.identity` precondition or an issuer other than the publisher; `Limit`
    /// when a price at the advertised maxima exceeds uint64.
    pub fn parse(offering: &Offering, publisher: IdentityId) -> Result<Self, Error> {
        tracing::trace!("Validating a File Sharing offering and its maximum prices");
        let v = &offering.source;
        if offering.service != SERVICE
            || !matches!(offering.version, VERSION | TREE_VERSION)
            || v["pricing"]["model"] != PRICING_MODEL
        {
            return Err(Error::Unsupported);
        }
        if v.get("price").is_some()
            || offering.issuer != publisher
            || !v["preconditions"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == "cr2se.identity"))
        {
            return Err(Error::Invalid);
        }
        let (p, i) = (&v["pricing"], &v["info"]);
        let terms = Self {
            version: offering.version,
            minimum_price: positive(p, "minimumPrice")?,
            manifest_byte: rate(p, "manifestByteFactor")?,
            download_byte: rate(p, "downloadByteFactor")?,
            catalog_price: positive(p, "catalogPrice")?,
            maximum_manifest_bytes: positive(i, "maximumManifestBytes")?,
            maximum_download_bytes: positive(i, "maximumDownloadBytes")?,
            maximum_files: narrow(positive(i, "maximumFiles")?)?,
            maximum_catalog_results: narrow(positive(i, "maximumCatalogResults")?)?,
            maximum_catalog_record_lifetime_seconds: positive(
                i,
                "maximumCatalogRecordLifetimeSeconds",
            )?,
            maximum_catalog_clock_skew_seconds: i
                .get("maximumCatalogClockSkewSeconds")
                .and_then(integer)
                .ok_or(Error::Invalid)?,
        };
        if terms.maximum_manifest_bytes < terms.minimum_manifest_bytes()
            || terms.maximum_download_bytes < MINIMUM_DOWNLOAD_BOUND
        {
            return Err(Error::Invalid);
        }
        terms.manifest_price(terms.maximum_manifest_bytes)?;
        terms.download_price(terms.maximum_download_bytes)?;
        Ok(terms)
    }

    /// The smallest manifest of this version: 70 bytes in version 1, 102 in version 2.
    pub fn minimum_manifest_bytes(&self) -> u64 {
        if self.version == TREE_VERSION {
            MINIMUM_TREE_MANIFEST_BYTES
        } else {
            MINIMUM_MANIFEST_BYTES
        }
    }

    /// Price of returning a manifest of `bytes` bytes.
    /// # Errors
    /// `Invalid` for zero bytes; `Limit` when the price exceeds uint64.
    pub fn manifest_price(&self, bytes: u64) -> Result<u64, Error> {
        tracing::trace!("Calculating the exact manifest price");
        Ok(pricing::recover(
            bytes,
            self.manifest_byte,
            self.minimum_price,
        )?)
    }

    /// Price of returning `bytes` bytes of piece data.
    /// # Errors
    /// `Invalid` for zero bytes; `Limit` when the price exceeds uint64.
    pub fn download_price(&self, bytes: u64) -> Result<u64, Error> {
        tracing::trace!("Calculating the exact download price");
        Ok(pricing::recover(
            bytes,
            self.download_byte,
            self.minimum_price,
        )?)
    }
}

// An exact positive uint64 member, rejecting decimals, negatives, strings and zero.
fn positive(value: &Value, name: &str) -> Result<u64, Error> {
    value
        .get(name)
        .and_then(integer)
        .filter(|n| *n > 0)
        .ok_or(Error::Invalid)
}

// A positive limit whose range ends at 2^32-1.
fn narrow(value: u64) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::Invalid)
}

// A required rational: any exact numerator including zero and a positive denominator.
fn rate(value: &Value, name: &str) -> Result<Rate, Error> {
    let r = value.get(name).ok_or(Error::Invalid)?;
    Ok(Rate {
        numerator: r.get("numerator").and_then(integer).ok_or(Error::Invalid)?,
        denominator: positive(r, "denominator")?,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::board::{config::Limits, offering::Board};

    pub(crate) const PROVIDER: IdentityId = IdentityId([2; 32]);

    // The FS acceptance terms: minimum 1, manifest 1/100, download 1/16384, catalog 3, limits that fit the fixtures.
    pub(crate) fn fixture_source() -> Value {
        let mut o: Value = serde_json::from_str(include_str!("fixtures/offering.json")).unwrap();
        o["creditIssuer"] = crate::modules::identity::text::format(PROVIDER).into();
        o["pricing"]["manifestByteFactor"] =
            serde_json::json!({"numerator": 1, "denominator": 100});
        o["pricing"]["downloadByteFactor"] =
            serde_json::json!({"numerator": 1, "denominator": 16384});
        o["pricing"]["catalogPrice"] = 3.into();
        o["info"]["maximumManifestBytes"] = 32_768.into();
        o["info"]["maximumDownloadBytes"] = 32_768.into();
        o["info"]["maximumFiles"] = 16.into();
        o["info"]["maximumCatalogResults"] = 10.into();
        o["info"]["maximumCatalogRecordLifetimeSeconds"] = 200.into();
        o["info"]["maximumCatalogClockSkewSeconds"] = 5.into();
        o
    }

    // Parse an offering source on a one-offering Board, or nothing when the Board refuses it.
    pub(crate) fn try_offering(source: Value) -> Option<Offering> {
        let board =
            serde_json::json!({"version":1,"providedServices":[source],"wantedServices":[]});
        Board::parse(&serde_json::to_vec(&board).unwrap(), Limits::default())
            .ok()?
            .offerings
            .into_values()
            .next()
    }

    /// The FS acceptance offering issued by the provider test identity.
    pub(crate) fn offering() -> Offering {
        try_offering(fixture_source()).unwrap()
    }

    /// The FS acceptance terms.
    pub(crate) fn terms() -> Terms {
        Terms::parse(&offering(), PROVIDER).unwrap()
    }

    // The pinned example offering and the FS fixture parse, with the illustrated million-byte rates kept exact.
    #[test]
    fn the_pinned_and_fixture_offerings_parse() {
        let mut pinned: Value =
            serde_json::from_str(include_str!("fixtures/offering.json")).unwrap();
        pinned["creditIssuer"] = crate::modules::identity::text::format(PROVIDER).into();
        let t = Terms::parse(&try_offering(pinned).unwrap(), PROVIDER).unwrap();
        assert_eq!(
            (t.manifest_byte.denominator, t.catalog_price),
            (1_000_000, 1)
        );
        assert_eq!(
            (t.maximum_download_bytes, t.maximum_files),
            (16_777_216, 100_000)
        );
        assert_eq!(terms().catalog_price, 3);
    }

    // FS-05 and FS-06: 70 bytes cost 1, 101 bytes cost 2, and 16385 data bytes cost 2 while one byte costs 1.
    #[test]
    fn prices_are_exact_ceilings() {
        let t = terms();
        assert_eq!(t.manifest_price(70), Ok(1));
        assert_eq!(t.manifest_price(100), Ok(1));
        assert_eq!(t.manifest_price(101), Ok(2));
        assert_eq!(t.download_price(16_385), Ok(2));
        assert_eq!(t.download_price(16_384), Ok(1));
        assert_eq!(t.download_price(1), Ok(1));
        assert_eq!(t.download_price(0), Err(Error::Invalid));
        // Section 17's example: 23616 bytes at 1/10000 cost 3.
        let example = Terms {
            download_byte: Rate {
                numerator: 1,
                denominator: 10_000,
            },
            ..t
        };
        assert_eq!(example.download_price(23_616), Ok(3));
        // A zero numerator still charges the minimum.
        let free = Terms {
            download_byte: Rate {
                numerator: 0,
                denominator: 1,
            },
            ..t
        };
        assert_eq!(free.download_price(16_384), Ok(1));
    }

    // FS-12: zero denominators or minimums, ranges, a fixed price, a missing precondition and a foreign issuer are refused.
    #[test]
    fn invalid_offerings_are_refused() {
        type Change = fn(&mut Value);
        let invalid: [Change; 14] = [
            |o| o["pricing"]["minimumPrice"] = 0.into(),
            |o| o["pricing"]["catalogPrice"] = 0.into(),
            |o| o["pricing"]["manifestByteFactor"]["denominator"] = 0.into(),
            |o| o["pricing"]["downloadByteFactor"]["denominator"] = 0.into(),
            |o| {
                o["pricing"]
                    .as_object_mut()
                    .unwrap()
                    .remove("downloadByteFactor");
            },
            |o| o["info"]["maximumManifestBytes"] = 69.into(),
            |o| o["info"]["maximumDownloadBytes"] = 16_383.into(),
            |o| o["info"]["maximumFiles"] = 0.into(),
            |o| o["info"]["maximumFiles"] = (1u64 << 32).into(),
            |o| o["info"]["maximumCatalogResults"] = 0.into(),
            |o| {
                o["info"]
                    .as_object_mut()
                    .unwrap()
                    .remove("maximumCatalogClockSkewSeconds");
            },
            |o| o["price"] = 1.into(),
            |o| o["preconditions"] = serde_json::json!([]),
            |o| {
                o["creditIssuer"] =
                    crate::modules::identity::text::format(IdentityId([9; 32])).into()
            },
        ];
        for change in invalid {
            let mut source = fixture_source();
            change(&mut source);
            if let Some(offering) = try_offering(source) {
                assert_eq!(Terms::parse(&offering, PROVIDER), Err(Error::Invalid));
            }
        }
        let mut zero_skew = fixture_source();
        zero_skew["info"]["maximumCatalogClockSkewSeconds"] = 0.into();
        assert!(Terms::parse(&try_offering(zero_skew).unwrap(), PROVIDER).is_ok());
    }

    // Prices that cannot be represented at the advertised maxima, and other contracts, are refused.
    #[test]
    fn overflow_and_other_contracts_are_refused() {
        let mut huge = fixture_source();
        huge["pricing"]["downloadByteFactor"] =
            serde_json::json!({"numerator": u64::MAX, "denominator": 1});
        assert_eq!(
            Terms::parse(&try_offering(huge).unwrap(), PROVIDER),
            Err(Error::Limit)
        );
        let mut model = fixture_source();
        model["pricing"]["model"] = "cr2se.public-file-sharing.v2".into();
        assert_eq!(
            Terms::parse(&try_offering(model).unwrap(), PROVIDER),
            Err(Error::Unsupported)
        );
    }
}
