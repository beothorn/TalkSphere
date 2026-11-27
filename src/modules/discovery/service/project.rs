//! Value projections shared by the provider adapter and the requester client.
//!
//! An index request carries record bytes, which quotes and assessments must not copy, so both sides derive the same
//! byte-free projection from it: `{operation: "index", recordCount, recordBytes}`. Every other operation is small and
//! projects to its complete request value. The price of every operation follows from its projection alone.
use crate::modules::{
    discovery::{error::Error, request::Request, terms::Terms},
    services::{
        self,
        value::{Budget, Value},
    },
};

/// The assessment projection of a complete request.
/// # Errors
/// `Invalid` or `Limit` for a malformed or oversized request.
pub(crate) fn metadata(input: &Value, budget: Budget) -> Result<Value, services::Error> {
    input.bounded(budget)?;
    Ok(match Request::parse(input).map_err(map)? {
        Request::Index(records) => index_metadata(
            records.len() as u64,
            records.iter().map(|r| r.len() as u64).sum(),
        ),
        _ => input.clone(),
    })
}

/// The byte-free index projection.
pub(crate) fn index_metadata(count: u64, bytes: u64) -> Value {
    Value::Object(vec![
        ("operation".into(), Value::String("index".into())),
        ("recordCount".into(), Value::Uint64(count)),
        ("recordBytes".into(), Value::Uint64(bytes)),
    ])
}

/// The exact price of a projection under the offering.
/// # Errors
/// `Invalid` for a malformed projection or limits outside the offering; `Limit` for overflow.
pub(crate) fn price(metadata: &Value, terms: &Terms) -> Result<u64, services::Error> {
    let Value::Object(fields) = metadata else {
        return Err(services::Error::Invalid);
    };
    let get = |name: &str| fields.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    if matches!(get("operation"), Some(Value::String(op)) if op == "index") {
        let (Some(Value::Uint64(count)), Some(Value::Uint64(bytes)), 3) =
            (get("recordCount"), get("recordBytes"), fields.len())
        else {
            return Err(services::Error::Invalid);
        };
        if *bytes > terms.maximum_index_bytes {
            return Err(services::Error::Invalid);
        }
        return terms.index_price(*count).map_err(map);
    }
    Request::parse(metadata)
        .and_then(|r| r.price(terms))
        .map_err(map)
}

/// Map a module error to Services.
pub(crate) fn map(error: Error) -> services::Error {
    services::Error::from(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::discovery::{request::Lookup, terms::tests::terms};
    use crate::modules::identity::api::IdentityId;

    // An index request projects to its count and bytes and is priced from them; other requests project to themselves.
    #[test]
    fn projections_price_exactly() {
        let budget = Budget {
            depth: 8,
            nodes: 1024,
            bytes: 1 << 20,
        };
        let index = Request::Index(vec![vec![1; 10], vec![2; 5]]).value();
        let projected = metadata(&index, budget).unwrap();
        assert_eq!(projected, index_metadata(2, 15));
        assert_eq!(price(&projected, &terms()), Ok(8));
        let lookup = Request::FindTrust(Lookup {
            target: IdentityId([1; 32]),
            record_limit: 1,
            indexer_limit: 1,
        })
        .value();
        assert_eq!(metadata(&lookup, budget).unwrap(), lookup);
        assert_eq!(price(&lookup, &terms()), Ok(1));
        assert_eq!(
            price(&index_metadata(0, 0), &terms()),
            Err(services::Error::Invalid)
        );
        assert_eq!(
            price(&index_metadata(1, 1 << 30), &terms()),
            Err(services::Error::Invalid)
        );
        assert_eq!(
            price(&Value::Uint32(1), &terms()),
            Err(services::Error::Invalid)
        );
    }
}
