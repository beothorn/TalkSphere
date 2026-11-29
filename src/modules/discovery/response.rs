//! Discovery invocation results: decoding and encoding the six operation outputs (CR2SE Discovery sections 13 to 18 and 24).
//!
//! Callers: the indexer producing a result, the provider adapter staging it, and the requester client and local checks reading
//! it. Every result carries its operation and exact price; record arrays hold exact encoded record bytes, which are only
//! structurally decoded here; their signatures, currency and ordering are judged by the local check.
use super::{codec::RecordId, error::Error, index::store::IndexId, terms::Operation};
use crate::modules::{
    discovery::codec::ShareId,
    identity::api::IdentityId,
    services::{
        fields::{Fields, Out},
        value::Value,
    },
};

/// One placement entry of an index result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacementEntry {
    /// Provider-generated placement identifier.
    pub index_id: IndexId,
    /// The accepted record's ID.
    pub record_id: RecordId,
    /// End of the retention commitment.
    pub stored_until: u64,
}

/// One candidate indexer: an identity and one current address record it signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The candidate identity.
    pub identity: IdentityId,
    /// Exact encoded address record signed by `identity`.
    pub address_record: Vec<u8>,
}

/// The common part of an exact lookup result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found<T> {
    /// The selector echoed from the request.
    pub target: T,
    /// Exact encoded records.
    pub records: Vec<Vec<u8>>,
    /// Candidate indexers ordered by distance from the lookup key.
    pub indexers: Vec<Candidate>,
}

/// One decoded Discovery result. Every variant's price is the exact amount charged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    /// Placements in submitted-record order.
    Index {
        /// Durable acceptance time.
        accepted_at: u64,
        /// The placements.
        placements: Vec<PlacementEntry>,
        /// Price.
        price: u64,
    },
    /// `resolveIdentity`: address records.
    ResolveIdentity(Found<IdentityId>, u64),
    /// `locateShare`: share records.
    LocateShare(Found<ShareId>, u64),
    /// `findTrust`: trust records.
    FindTrust(Found<IdentityId>, u64),
    /// `listIdentities`.
    ListIdentities {
        /// Known identity IDs in unsigned byte order.
        identities: Vec<IdentityId>,
        /// Whether another ID existed after the last one.
        more: bool,
        /// Price.
        price: u64,
    },
    /// `listTrust`.
    ListTrust {
        /// Current trust records in `(evaluator, subject, record ID)` order.
        records: Vec<Vec<u8>>,
        /// Whether another record existed after the last one.
        more: bool,
        /// Price.
        price: u64,
    },
}

impl Response {
    /// The operation this result completes.
    pub fn operation(&self) -> Operation {
        match self {
            Self::Index { .. } => Operation::Index,
            Self::ResolveIdentity(..) => Operation::ResolveIdentity,
            Self::LocateShare(..) => Operation::LocateShare,
            Self::FindTrust(..) => Operation::FindTrust,
            Self::ListIdentities { .. } => Operation::ListIdentities,
            Self::ListTrust { .. } => Operation::ListTrust,
        }
    }

    /// The exact price charged.
    pub fn price(&self) -> u64 {
        match self {
            Self::Index { price, .. }
            | Self::ListIdentities { price, .. }
            | Self::ListTrust { price, .. }
            | Self::ResolveIdentity(_, price)
            | Self::LocateShare(_, price)
            | Self::FindTrust(_, price) => *price,
        }
    }

    /// Encode as an invocation output value.
    pub fn value(&self) -> Value {
        let mut out = Out::new();
        out.text("operation", self.operation().name());
        match self {
            Self::Index {
                accepted_at,
                placements,
                ..
            } => {
                out.u64("acceptedAt", *accepted_at);
                let entries = placements
                    .iter()
                    .map(|p| {
                        let mut e = Out::new();
                        e.bytes("indexId", &p.index_id.0);
                        e.bytes("recordId", &p.record_id.0);
                        e.u64("storedUntil", p.stored_until);
                        e.finish()
                    })
                    .collect();
                out.value("placements", Value::Array(entries));
            }
            Self::ResolveIdentity(f, _) => {
                found(&mut out, "identityId", &f.target.0, "addressRecords", f)
            }
            Self::LocateShare(f, _) => found(&mut out, "shareId", &f.target.0, "shareRecords", f),
            Self::FindTrust(f, _) => found(&mut out, "subjectId", &f.target.0, "trustRecords", f),
            Self::ListIdentities {
                identities, more, ..
            } => {
                out.byte_list("identities", identities.iter().map(|i| &i.0[..]));
                out.bool("more", *more);
            }
            Self::ListTrust { records, more, .. } => {
                out.byte_list("trustRecords", records.iter().map(Vec::as_slice));
                out.bool("more", *more);
            }
        }
        out.u64("price", self.price());
        out.finish()
    }

    /// Decode an invocation output value.
    /// # Errors
    /// `Invalid` for a non-object, duplicate names, an unknown operation, or a missing, mistyped or wrongly sized field.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        tracing::trace!("Decoding a Discovery invocation result");
        let f = Fields::new(value)?;
        let price = f.u64("price")?;
        Ok(match Operation::parse(f.text("operation")?)? {
            Operation::Index => Self::Index {
                accepted_at: f.u64("acceptedAt")?,
                placements: f
                    .list("placements")?
                    .iter()
                    .map(|item| {
                        let e = Fields::new(item)?;
                        Ok(PlacementEntry {
                            index_id: IndexId(e.array("indexId")?),
                            record_id: RecordId(e.array("recordId")?),
                            stored_until: e.u64("storedUntil")?,
                        })
                    })
                    .collect::<Result<_, Error>>()?,
                price,
            },
            Operation::ResolveIdentity => Self::ResolveIdentity(
                parse_found(&f, IdentityId(f.array("identityId")?), "addressRecords")?,
                price,
            ),
            Operation::LocateShare => Self::LocateShare(
                parse_found(&f, ShareId(f.array("shareId")?), "shareRecords")?,
                price,
            ),
            Operation::FindTrust => Self::FindTrust(
                parse_found(&f, IdentityId(f.array("subjectId")?), "trustRecords")?,
                price,
            ),
            Operation::ListIdentities => Self::ListIdentities {
                identities: f
                    .byte_list("identities")?
                    .into_iter()
                    .map(|b| b.try_into().map(IdentityId).map_err(|_| Error::Invalid))
                    .collect::<Result<_, Error>>()?,
                more: f.bool("more")?,
                price,
            },
            Operation::ListTrust => Self::ListTrust {
                records: owned(f.byte_list("trustRecords")?),
                more: f.bool("more")?,
                price,
            },
        })
    }
}

// Append an exact lookup's echoed selector, records and candidates.
fn found<T>(out: &mut Out, selector: &str, target: &[u8], records: &str, f: &Found<T>) {
    out.bytes(selector, target);
    out.byte_list(records, f.records.iter().map(Vec::as_slice));
    let indexers = f
        .indexers
        .iter()
        .map(|c| {
            let mut e = Out::new();
            e.bytes("identityId", &c.identity.0);
            e.bytes("addressRecord", &c.address_record);
            e.finish()
        })
        .collect();
    out.value("indexers", Value::Array(indexers));
}

// Read an exact lookup's records and candidates.
fn parse_found<T>(f: &Fields, target: T, records: &str) -> Result<Found<T>, Error> {
    Ok(Found {
        target,
        records: owned(f.byte_list(records)?),
        indexers: f
            .list("indexers")?
            .iter()
            .map(|item| {
                let e = Fields::new(item)?;
                Ok(Candidate {
                    identity: IdentityId(e.array("identityId")?),
                    address_record: e.bytes("addressRecord")?.to_vec(),
                })
            })
            .collect::<Result<_, Error>>()?,
    })
}

// Owned copies of borrowed byte strings.
fn owned(items: Vec<&[u8]>) -> Vec<Vec<u8>> {
    items.into_iter().map(<[u8]>::to_vec).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every result form round trips through its value encoding, and the price and operation are read back.
    #[test]
    fn responses_round_trip() {
        let found = |records: Vec<Vec<u8>>| Found {
            target: IdentityId([1; 32]),
            records,
            indexers: vec![Candidate {
                identity: IdentityId([2; 32]),
                address_record: vec![9, 9],
            }],
        };
        let all = vec![
            Response::Index {
                accepted_at: 1000,
                placements: vec![PlacementEntry {
                    index_id: IndexId([3; 32]),
                    record_id: RecordId([4; 32]),
                    stored_until: 1040,
                }],
                price: 8,
            },
            Response::ResolveIdentity(found(vec![vec![1]]), 1),
            Response::FindTrust(found(vec![]), 1),
            Response::LocateShare(
                Found {
                    target: ShareId([5; 32]),
                    records: vec![vec![7]],
                    indexers: vec![],
                },
                1,
            ),
            Response::ListIdentities {
                identities: vec![IdentityId([6; 32])],
                more: true,
                price: 2,
            },
            Response::ListTrust {
                records: vec![],
                more: false,
                price: 2,
            },
        ];
        for response in all {
            let parsed = Response::parse(&response.value()).unwrap();
            assert_eq!(parsed.price(), response.price());
            assert_eq!(parsed, response);
        }
    }

    // Results with a missing price, a short identifier or an unknown operation are rejected.
    #[test]
    fn malformed_responses_are_rejected() {
        let good = Response::ListIdentities {
            identities: vec![IdentityId([6; 32])],
            more: false,
            price: 2,
        }
        .value();
        let Value::Object(fields) = &good else {
            unreachable!()
        };
        let without_price: Vec<_> = fields
            .iter()
            .filter(|(n, _)| n != "price")
            .cloned()
            .collect();
        assert_eq!(
            Response::parse(&Value::Object(without_price)),
            Err(Error::Invalid)
        );
        let mut short = fields.clone();
        short[1].1 = Value::Array(vec![Value::Bytes(vec![1; 31])]);
        assert_eq!(Response::parse(&Value::Object(short)), Err(Error::Invalid));
        let mut unknown = fields.clone();
        unknown[0].1 = Value::String("crawl".into());
        assert_eq!(
            Response::parse(&Value::Object(unknown)),
            Err(Error::Invalid)
        );
    }
}
