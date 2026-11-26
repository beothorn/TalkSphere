//! Validation of a Discovery offering into immutable exact prices and limits, and the exact prices they imply.
//!
//! Callers: provider registration, quoting, the requester client and local checks. Validation follows the common Board checks
//! and rejects every value the module could not honor before the offering is published or used. Every price is a whole number
//! of credits of at least one; the index price is `indexBasePrice + R × indexRecordPrice`, overflow-checked into uint64.
use super::error::Error;
use crate::modules::{
    board::offering::{Offering, integer},
    identity::api::IdentityId,
};
use serde_json::Value;

/// Service identifier of version one.
pub const SERVICE: &str = "cr2se.discovery";
/// The only supported service version.
pub const VERSION: u32 = 1;
/// The only supported pricing model.
pub const PRICING_MODEL: &str = "cr2se.discovery.v1";

/// One Discovery operation, which selects its exact price.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Operation {
    /// Paid retention of signed records.
    Index,
    /// Latest address records of one identity.
    ResolveIdentity,
    /// Current availability claims for one share.
    LocateShare,
    /// Published trust records about one subject.
    FindTrust,
    /// One page of known identity IDs.
    ListIdentities,
    /// One page of current trust records.
    ListTrust,
}

impl Operation {
    /// Every operation in specification order.
    pub const ALL: [Self; 6] = [
        Self::Index,
        Self::ResolveIdentity,
        Self::LocateShare,
        Self::FindTrust,
        Self::ListIdentities,
        Self::ListTrust,
    ];

    /// The wire spelling of the `operation` field.
    pub fn name(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::ResolveIdentity => "resolveIdentity",
            Self::LocateShare => "locateShare",
            Self::FindTrust => "findTrust",
            Self::ListIdentities => "listIdentities",
            Self::ListTrust => "listTrust",
        }
    }

    /// The operation with this exact wire spelling.
    /// # Errors
    /// `Invalid` for any other string, including a different case.
    pub fn parse(name: &str) -> Result<Self, Error> {
        tracing::trace!("Reading a Discovery operation name");
        Self::ALL
            .into_iter()
            .find(|operation| operation.name() == name)
            .ok_or(Error::Invalid)
    }
}

/// Validated Discovery version-one terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terms {
    /// Base price of one index invocation.
    pub index_base_price: u64,
    /// Additional price of every indexed record.
    pub index_record_price: u64,
    /// Exact price of `resolveIdentity`.
    pub resolve_identity_price: u64,
    /// Exact price of `locateShare`.
    pub locate_share_price: u64,
    /// Exact price of `findTrust`.
    pub find_trust_price: u64,
    /// Exact price of `listIdentities`.
    pub list_identities_price: u64,
    /// Exact price of `listTrust`.
    pub list_trust_price: u64,
    /// Most records in one index invocation (`1 ..= 2^32-1`).
    pub maximum_index_records: u32,
    /// Largest sum of encoded record lengths in one index invocation, in bytes.
    pub maximum_index_bytes: u64,
    /// Longest retention commitment of one placement, in seconds.
    pub maximum_index_retention_seconds: u64,
    /// Longest accepted `expiresAt - issuedAt`, in seconds.
    pub maximum_record_lifetime_seconds: u64,
    /// Greatest accepted lead of `issuedAt` over provider time, in seconds; zero allowed.
    pub maximum_clock_skew_seconds: u64,
    /// Most endpoints accepted or returned in one address record (`1 ..= 65535`).
    pub maximum_endpoints_per_record: u16,
    /// Largest record or candidate limit of one exact lookup.
    pub maximum_lookup_results: u32,
    /// Largest page of a list operation.
    pub maximum_list_results: u32,
    /// Longest requester-observed time for retention check evidence, in seconds.
    pub check_response_seconds: u64,
}

impl Terms {
    /// Validate a provided offering published by `publisher`.
    /// # Errors
    /// `Unsupported` for another service, version or pricing model; `Invalid` for a missing, zero or out-of-range field, a
    /// fixed Board `price`, a missing `cr2se.identity` precondition, or an issuer other than the publisher; `Limit` when the
    /// price of a maximal index batch exceeds uint64.
    pub fn parse(offering: &Offering, publisher: IdentityId) -> Result<Self, Error> {
        tracing::trace!("Validating a Discovery offering and its maximum index price");
        let v = &offering.source;
        if offering.service != SERVICE
            || offering.version != VERSION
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
            index_base_price: positive(p, "indexBasePrice")?,
            index_record_price: positive(p, "indexRecordPrice")?,
            resolve_identity_price: positive(p, "resolveIdentityPrice")?,
            locate_share_price: positive(p, "locateSharePrice")?,
            find_trust_price: positive(p, "findTrustPrice")?,
            list_identities_price: positive(p, "listIdentitiesPrice")?,
            list_trust_price: positive(p, "listTrustPrice")?,
            maximum_index_records: narrow(positive(i, "maximumIndexRecords")?)?,
            maximum_index_bytes: positive(i, "maximumIndexBytes")?,
            maximum_index_retention_seconds: positive(i, "maximumIndexRetentionSeconds")?,
            maximum_record_lifetime_seconds: positive(i, "maximumRecordLifetimeSeconds")?,
            maximum_clock_skew_seconds: i
                .get("maximumClockSkewSeconds")
                .and_then(integer)
                .ok_or(Error::Invalid)?,
            maximum_endpoints_per_record: u16::try_from(positive(i, "maximumEndpointsPerRecord")?)
                .map_err(|_| Error::Invalid)?,
            maximum_lookup_results: narrow(positive(i, "maximumLookupResults")?)?,
            maximum_list_results: narrow(positive(i, "maximumListResults")?)?,
            check_response_seconds: positive(i, "checkResponseSeconds")?,
        };
        terms.index_price(u64::from(terms.maximum_index_records))?;
        Ok(terms)
    }

    /// Price of indexing `records` records: `indexBasePrice + records × indexRecordPrice`.
    /// # Errors
    /// `Invalid` for zero records or more than the offering accepts; `Limit` when the exact result exceeds uint64.
    pub fn index_price(&self, records: u64) -> Result<u64, Error> {
        tracing::trace!("Calculating the exact Discovery index price");
        if records == 0 || records > u64::from(self.maximum_index_records) {
            return Err(Error::Invalid);
        }
        records
            .checked_mul(self.index_record_price)
            .and_then(|variable| variable.checked_add(self.index_base_price))
            .ok_or(Error::Limit)
    }

    /// The exact fixed price of a lookup or list operation, independent of how many results exist.
    /// # Errors
    /// `Invalid` for `Index`, whose price depends on the batch (see [`Terms::index_price`]).
    pub fn operation_price(&self, operation: Operation) -> Result<u64, Error> {
        tracing::trace!("Reading the exact Discovery operation price");
        match operation {
            Operation::Index => Err(Error::Invalid),
            Operation::ResolveIdentity => Ok(self.resolve_identity_price),
            Operation::LocateShare => Ok(self.locate_share_price),
            Operation::FindTrust => Ok(self.find_trust_price),
            Operation::ListIdentities => Ok(self.list_identities_price),
            Operation::ListTrust => Ok(self.list_trust_price),
        }
    }
}

// An exact positive uint64 member, rejecting decimals, negatives, strings and zero.
fn positive(value: &Value, name: &str) -> Result<u64, Error> {
    tracing::trace!("Reading a positive Discovery term");
    value
        .get(name)
        .and_then(integer)
        .filter(|n| *n > 0)
        .ok_or(Error::Invalid)
}

// A positive term whose range ends at 2^32-1.
fn narrow(value: u64) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::Invalid)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::board::{
        config::Limits,
        offering::{Board, Direction},
    };

    pub(crate) const PROVIDER: IdentityId = IdentityId([2; 32]);

    // The DI fixture terms: skew 5, lifetime 200, retention 40, prices 2/3/1/1/1/2/2, limits large enough for valid cases.
    pub(crate) fn fixture_source() -> Value {
        let mut o: Value = serde_json::from_str(include_str!("fixtures/offering.json")).unwrap();
        o["creditIssuer"] = crate::modules::identity::text::format(PROVIDER).into();
        o["pricing"]["indexBasePrice"] = 2.into();
        o["pricing"]["indexRecordPrice"] = 3.into();
        o["info"]["maximumClockSkewSeconds"] = 5.into();
        o["info"]["maximumRecordLifetimeSeconds"] = 200.into();
        o["info"]["maximumIndexRetentionSeconds"] = 40.into();
        o
    }

    // Parse an offering source as a provided offering on a one-offering Board, or `None` when the Board rules reject it.
    pub(crate) fn try_offering(source: Value) -> Option<Offering> {
        let board =
            serde_json::json!({"version":1,"providedServices":[source],"wantedServices":[]});
        Board::parse(&serde_json::to_vec(&board).unwrap(), Limits::default())
            .ok()?
            .offerings
            .into_values()
            .next()
    }

    // Parse an offering source that the Board rules accept.
    pub(crate) fn offering_from(source: Value) -> Offering {
        try_offering(source).unwrap()
    }

    /// The DI acceptance-harness offering issued by the provider test identity.
    pub(crate) fn offering() -> Offering {
        offering_from(fixture_source())
    }

    /// The DI acceptance-harness terms.
    pub(crate) fn terms() -> Terms {
        Terms::parse(&offering(), PROVIDER).unwrap()
    }

    // The pinned example offering parses with its illustrative values, and the DI fixture applies its stated overrides.
    #[test]
    fn the_pinned_and_fixture_offerings_parse() {
        let offering = offering();
        assert_eq!(offering.direction, Direction::Provided);
        let t = terms();
        assert_eq!(
            (
                t.index_base_price,
                t.index_record_price,
                t.resolve_identity_price
            ),
            (2, 3, 1)
        );
        assert_eq!((t.list_identities_price, t.list_trust_price), (2, 2));
        assert_eq!(
            (
                t.maximum_clock_skew_seconds,
                t.maximum_record_lifetime_seconds,
                t.maximum_index_retention_seconds
            ),
            (5, 200, 40)
        );
        assert_eq!(t.maximum_endpoints_per_record, 16);
        assert_eq!(t.check_response_seconds, 30);
    }

    // DI-05's charge: two records cost 2 + 2 × 3 = 8; lookups and lists have fixed prices and index has none.
    #[test]
    fn prices_are_exact() {
        let t = terms();
        assert_eq!(t.index_price(2), Ok(8));
        assert_eq!(t.index_price(0), Err(Error::Invalid));
        assert_eq!(t.index_price(101), Err(Error::Invalid));
        assert_eq!(t.operation_price(Operation::FindTrust), Ok(1));
        assert_eq!(t.operation_price(Operation::ListTrust), Ok(2));
        assert_eq!(t.operation_price(Operation::Index), Err(Error::Invalid));
    }

    // A caller with a maximal batch could not be quoted when the price overflows uint64, so the offering is refused.
    #[test]
    fn overflowing_maximum_price_is_refused() {
        let mut source = fixture_source();
        source["pricing"]["indexRecordPrice"] = u64::MAX.into();
        assert_eq!(
            Terms::parse(&offering_from(source), PROVIDER),
            Err(Error::Limit)
        );
    }

    // Each required member, range and economic rule is enforced before an offering is used.
    #[test]
    fn invalid_offerings_are_refused() {
        type Change = fn(&mut Value);
        let invalid: [Change; 12] = [
            |o| o["pricing"]["resolveIdentityPrice"] = 0.into(),
            |o| {
                o["pricing"]
                    .as_object_mut()
                    .unwrap()
                    .remove("listTrustPrice");
            },
            |o| o["info"]["maximumIndexRecords"] = 0.into(),
            |o| o["info"]["maximumIndexRecords"] = (1u64 << 32).into(),
            |o| o["info"]["maximumEndpointsPerRecord"] = 65_536.into(),
            |o| o["info"]["maximumLookupResults"] = (1u64 << 32).into(),
            |o| {
                o["info"]
                    .as_object_mut()
                    .unwrap()
                    .remove("maximumClockSkewSeconds");
            },
            |o| o["info"]["checkResponseSeconds"] = 1.5.into(),
            |o| o["info"]["maximumIndexBytes"] = "10".into(),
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
            // Some changes are already refused by the common Board rules; the rest must be refused here.
            if let Some(offering) = try_offering(source) {
                assert_eq!(Terms::parse(&offering, PROVIDER), Err(Error::Invalid));
            }
        }
        let mut zero_skew = fixture_source();
        zero_skew["info"]["maximumClockSkewSeconds"] = 0.into();
        assert_eq!(
            Terms::parse(&offering_from(zero_skew), PROVIDER).map(|t| t.maximum_clock_skew_seconds),
            Ok(0)
        );
    }

    // Another service, version or pricing model is unsupported rather than invalid.
    #[test]
    fn other_contracts_are_unsupported() {
        let mut model = fixture_source();
        model["pricing"]["model"] = "cr2se.discovery.v2".into();
        assert_eq!(
            Terms::parse(&offering_from(model), PROVIDER),
            Err(Error::Unsupported)
        );
        let mut version = fixture_source();
        version["serviceVersion"] = 2.into();
        assert_eq!(
            Terms::parse(&offering_from(version), PROVIDER),
            Err(Error::Unsupported)
        );
    }

    // Operation names round trip exactly and nothing else is accepted.
    #[test]
    fn operation_names_are_exact() {
        for operation in Operation::ALL {
            assert_eq!(Operation::parse(operation.name()), Ok(operation));
        }
        assert_eq!(Operation::parse("Index"), Err(Error::Invalid));
        assert_eq!(Operation::parse("check"), Err(Error::Invalid));
    }
}
