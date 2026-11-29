//! Discovery invocation inputs: decoding, encoding, validation against the selected offering and exact pricing
//! (CR2SE Discovery sections 12 to 18 and 24).
//!
//! Callers: the provider adapter before quoting, the requester client building an invocation, and local checks, which compare
//! a result with its original request. Each operation has exactly its own known fields; a known field of another operation is
//! rejected and unknown extension fields are ignored. A `listTrust` cursor is all three fields or none. Nothing here decodes
//! signed records: indexing validates them separately before any effect.
use super::{
    codec::{RecordId, ShareId},
    error::Error,
    terms::{Operation, Terms},
};
use crate::modules::{
    identity::api::IdentityId,
    services::{
        fields::{Fields, Out},
        value::Value,
    },
};

/// Every known input field of the shared schema.
const KNOWN: [&str; 12] = [
    "operation",
    "records",
    "identityId",
    "shareId",
    "subjectId",
    "recordLimit",
    "indexerLimit",
    "afterIdentityId",
    "afterEvaluatorId",
    "afterSubjectId",
    "afterRecordId",
    "limit",
];

/// The exclusive `(evaluatorId, subjectId, recordId)` cursor of `listTrust`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TrustCursor {
    /// Evaluator of the last returned record.
    pub evaluator: IdentityId,
    /// Subject of the last returned record.
    pub subject: IdentityId,
    /// Record ID of the last returned record.
    pub record: RecordId,
}

/// The selector and limits of an exact lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lookup<T> {
    /// The identity, share or subject looked up.
    pub target: T,
    /// Most signed records requested.
    pub record_limit: u32,
    /// Most candidate indexer entries requested.
    pub indexer_limit: u32,
}

/// One decoded Discovery invocation input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Retain these exact encoded records.
    Index(Vec<Vec<u8>>),
    /// Latest address records of an identity.
    ResolveIdentity(Lookup<IdentityId>),
    /// Current availability records of a share.
    LocateShare(Lookup<ShareId>),
    /// Published trust records about a subject.
    FindTrust(Lookup<IdentityId>),
    /// Known identity IDs strictly after the optional cursor.
    ListIdentities {
        /// Exclusive cursor.
        after: Option<IdentityId>,
        /// Page size.
        limit: u32,
    },
    /// Current trust records strictly after the optional cursor.
    ListTrust {
        /// Exclusive cursor.
        after: Option<TrustCursor>,
        /// Page size.
        limit: u32,
    },
}

impl Request {
    /// The operation of this request.
    pub fn operation(&self) -> Operation {
        match self {
            Self::Index(_) => Operation::Index,
            Self::ResolveIdentity(_) => Operation::ResolveIdentity,
            Self::LocateShare(_) => Operation::LocateShare,
            Self::FindTrust(_) => Operation::FindTrust,
            Self::ListIdentities { .. } => Operation::ListIdentities,
            Self::ListTrust { .. } => Operation::ListTrust,
        }
    }

    /// Decode an invocation input value.
    /// # Errors
    /// `Invalid` for a non-object, duplicate names, an unknown operation, a missing, mistyped or wrongly sized field, a known
    /// field of another operation, or a partial `listTrust` cursor.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        tracing::trace!("Decoding a Discovery invocation input");
        let f = Fields::new(value)?;
        let operation = Operation::parse(f.text("operation")?)?;
        let lookup = ["operation", "recordLimit", "indexerLimit"];
        let request = match operation {
            Operation::Index => {
                f.only(&KNOWN, &["operation", "records"])?;
                Self::Index(
                    f.byte_list("records")?
                        .into_iter()
                        .map(<[u8]>::to_vec)
                        .collect(),
                )
            }
            Operation::ResolveIdentity => {
                f.only(&KNOWN, &[&lookup[..], &["identityId"]].concat())?;
                Self::ResolveIdentity(lookup_of(&f, IdentityId(f.array("identityId")?))?)
            }
            Operation::LocateShare => {
                f.only(&KNOWN, &[&lookup[..], &["shareId"]].concat())?;
                Self::LocateShare(lookup_of(&f, ShareId(f.array("shareId")?))?)
            }
            Operation::FindTrust => {
                f.only(&KNOWN, &[&lookup[..], &["subjectId"]].concat())?;
                Self::FindTrust(lookup_of(&f, IdentityId(f.array("subjectId")?))?)
            }
            Operation::ListIdentities => {
                f.only(&KNOWN, &["operation", "afterIdentityId", "limit"])?;
                Self::ListIdentities {
                    after: f.optional_array("afterIdentityId")?.map(IdentityId),
                    limit: f.u32("limit")?,
                }
            }
            Operation::ListTrust => {
                let cursor = ["afterEvaluatorId", "afterSubjectId", "afterRecordId"];
                f.only(&KNOWN, &[&cursor[..], &["operation", "limit"]].concat())?;
                let present = cursor.iter().filter(|name| f.has(name)).count();
                let after = match present {
                    0 => None,
                    3 => Some(TrustCursor {
                        evaluator: IdentityId(f.array(cursor[0])?),
                        subject: IdentityId(f.array(cursor[1])?),
                        record: RecordId(f.array(cursor[2])?),
                    }),
                    _ => return Err(Error::Invalid),
                };
                Self::ListTrust {
                    after,
                    limit: f.u32("limit")?,
                }
            }
        };
        Ok(request)
    }

    /// Encode as an invocation input value.
    pub fn value(&self) -> Value {
        let mut out = Out::new();
        out.text("operation", self.operation().name());
        match self {
            Self::Index(records) => out.byte_list("records", records.iter().map(Vec::as_slice)),
            Self::ResolveIdentity(l) => lookup_value(&mut out, "identityId", &l.target.0, l),
            Self::LocateShare(l) => lookup_value(&mut out, "shareId", &l.target.0, l),
            Self::FindTrust(l) => lookup_value(&mut out, "subjectId", &l.target.0, l),
            Self::ListIdentities { after, limit } => {
                if let Some(after) = after {
                    out.bytes("afterIdentityId", &after.0);
                }
                out.u32("limit", *limit);
            }
            Self::ListTrust { after, limit } => {
                if let Some(c) = after {
                    out.bytes("afterEvaluatorId", &c.evaluator.0);
                    out.bytes("afterSubjectId", &c.subject.0);
                    out.bytes("afterRecordId", &c.record.0);
                }
                out.u32("limit", *limit);
            }
        }
        out.finish()
    }

    /// Check the request's limits and batch size against the selected offering and return its exact price.
    /// # Errors
    /// `Invalid` for a lookup limit outside `1 ..= maximumLookupResults`, a page outside `1 ..= maximumListResults`, an index
    /// batch that is empty or larger than `maximumIndexRecords`, or more encoded bytes than `maximumIndexBytes`; `Limit` when
    /// the byte sum or price overflows.
    pub fn price(&self, terms: &Terms) -> Result<u64, Error> {
        tracing::trace!("Validating a Discovery request against its offering");
        let lookup_ok = |record: u32, indexer: u32| {
            let range = 1..=terms.maximum_lookup_results;
            range.contains(&record) && range.contains(&indexer)
        };
        let page_ok = |limit: &u32| (1..=terms.maximum_list_results).contains(limit);
        let valid = match self {
            Self::Index(records) => {
                let bytes = records.iter().try_fold(0u64, |sum, record| {
                    sum.checked_add(u64::try_from(record.len()).ok()?)
                });
                let bytes = bytes.ok_or(Error::Limit)?;
                return if bytes > terms.maximum_index_bytes {
                    Err(Error::Invalid)
                } else {
                    terms.index_price(records.len() as u64)
                };
            }
            Self::ResolveIdentity(l) => lookup_ok(l.record_limit, l.indexer_limit),
            Self::LocateShare(l) => lookup_ok(l.record_limit, l.indexer_limit),
            Self::FindTrust(l) => lookup_ok(l.record_limit, l.indexer_limit),
            Self::ListIdentities { limit, .. } | Self::ListTrust { limit, .. } => page_ok(limit),
        };
        if !valid {
            return Err(Error::Invalid);
        }
        terms.operation_price(self.operation())
    }
}

// The two limits of an exact lookup.
fn lookup_of<T>(f: &Fields, target: T) -> Result<Lookup<T>, Error> {
    Ok(Lookup {
        target,
        record_limit: f.u32("recordLimit")?,
        indexer_limit: f.u32("indexerLimit")?,
    })
}

// Append an exact lookup's selector and limits.
fn lookup_value<T>(out: &mut Out, name: &str, target: &[u8], lookup: &Lookup<T>) {
    out.bytes(name, target);
    out.u32("recordLimit", lookup.record_limit);
    out.u32("indexerLimit", lookup.indexer_limit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::discovery::terms::tests::terms;

    // One example of every operation, including both cursor forms.
    fn examples() -> Vec<Request> {
        let lookup = |target| Lookup {
            target,
            record_limit: 3,
            indexer_limit: 4,
        };
        vec![
            Request::Index(vec![vec![1, 2], vec![3]]),
            Request::ResolveIdentity(lookup(IdentityId([1; 32]))),
            Request::LocateShare(Lookup {
                target: ShareId([2; 32]),
                record_limit: 1,
                indexer_limit: 1,
            }),
            Request::FindTrust(lookup(IdentityId([3; 32]))),
            Request::ListIdentities {
                after: None,
                limit: 2,
            },
            Request::ListIdentities {
                after: Some(IdentityId([4; 32])),
                limit: 2,
            },
            Request::ListTrust {
                after: None,
                limit: 1,
            },
            Request::ListTrust {
                after: Some(TrustCursor {
                    evaluator: IdentityId([5; 32]),
                    subject: IdentityId([6; 32]),
                    record: RecordId([7; 32]),
                }),
                limit: 1,
            },
        ]
    }

    // Every operation round trips through its value form unchanged.
    #[test]
    fn requests_round_trip() {
        for request in examples() {
            assert_eq!(Request::parse(&request.value()), Ok(request));
        }
    }

    // A known field of another operation, a partial trust cursor, a wrong length or type, an unknown operation and duplicate
    // names are rejected; an unknown extension field is ignored.
    #[test]
    fn malformed_requests_are_rejected() {
        let with = |request: &Request, name: &str, value: Value| {
            let Value::Object(mut fields) = request.value() else {
                unreachable!()
            };
            fields.retain(|(n, _)| n != name);
            fields.push((name.into(), value));
            Request::parse(&Value::Object(fields))
        };
        let all = examples();
        let resolve = &all[1];
        assert_eq!(
            with(resolve, "limit", Value::Uint32(1)),
            Err(Error::Invalid)
        );
        assert_eq!(
            with(resolve, "records", Value::Array(vec![])),
            Err(Error::Invalid)
        );
        assert_eq!(
            with(resolve, "identityId", Value::Bytes(vec![1; 31])),
            Err(Error::Invalid)
        );
        assert_eq!(
            with(resolve, "recordLimit", Value::Uint64(1)),
            Err(Error::Invalid)
        );
        assert_eq!(
            with(resolve, "operation", Value::String("lookup".into())),
            Err(Error::Invalid)
        );
        assert!(with(resolve, "x-extension", Value::Bool(true)).is_ok());
        let trust_page = &all[6];
        for partial in [
            vec!["afterEvaluatorId"],
            vec!["afterEvaluatorId", "afterSubjectId"],
            vec!["afterRecordId"],
        ] {
            let Value::Object(mut fields) = trust_page.value() else {
                unreachable!()
            };
            for name in partial {
                fields.push((name.into(), Value::Bytes(vec![0; 32])));
            }
            assert_eq!(Request::parse(&Value::Object(fields)), Err(Error::Invalid));
        }
        assert_eq!(
            with(&all[0], "records", Value::Array(vec![Value::Uint32(1)])),
            Err(Error::Invalid)
        );
        let Value::Object(mut fields) = all[4].value() else {
            unreachable!()
        };
        fields.push(("limit".into(), Value::Uint32(2)));
        assert_eq!(Request::parse(&Value::Object(fields)), Err(Error::Invalid));
        assert_eq!(Request::parse(&Value::Uint32(0)), Err(Error::Invalid));
    }

    // Prices are exact and limits come from the offering: lookups 1..=100, pages 1..=1000, batches of 1..=100 records within
    // 1048576 bytes; DI-05's two-record batch costs 8 and DI-11's page costs 2.
    #[test]
    fn prices_and_limits_follow_the_offering() {
        let t = terms();
        let all = examples();
        assert_eq!(all[0].price(&t), Ok(8));
        assert_eq!(all[1].price(&t), Ok(1));
        assert_eq!(all[4].price(&t), Ok(2));
        assert_eq!(all[7].price(&t), Ok(2));
        let lookup = |record_limit, indexer_limit| {
            Request::FindTrust(Lookup {
                target: IdentityId([0; 32]),
                record_limit,
                indexer_limit,
            })
            .price(&t)
        };
        assert_eq!(lookup(0, 1), Err(Error::Invalid));
        assert_eq!(lookup(1, 101), Err(Error::Invalid));
        assert_eq!(lookup(100, 100), Ok(1));
        for limit in [0, 1001] {
            assert_eq!(
                Request::ListTrust { after: None, limit }.price(&t),
                Err(Error::Invalid)
            );
        }
        assert_eq!(Request::Index(vec![]).price(&t), Err(Error::Invalid));
        assert_eq!(
            Request::Index(vec![vec![0]; 101]).price(&t),
            Err(Error::Invalid)
        );
        assert_eq!(
            Request::Index(vec![vec![0; 1_048_577]]).price(&t),
            Err(Error::Invalid)
        );
        assert_eq!(Request::Index(vec![vec![0; 1_048_576]]).price(&t), Ok(5));
    }
}
