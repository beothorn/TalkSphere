// Computation terms tests (CO-02): the pinned offering, the price vectors, and every refused offering.
use super::*;
use crate::modules::board::{config::Limits, offering::Board};

/// The provider test identity.
pub(crate) const PROVIDER: IdentityId = IdentityId([2; 32]);

/// The pinned example offering issued by the provider test identity.
pub(crate) fn source() -> Value {
    let mut o: Value = serde_json::from_str(include_str!("fixtures/offering.json")).unwrap();
    o["creditIssuer"] = crate::modules::identity::text::format(PROVIDER).into();
    o
}

/// An offering source on a one-offering Board, or nothing when the Board refuses it.
pub(crate) fn try_offering(source: Value) -> Option<Offering> {
    let board = serde_json::json!({"version":1,"providedServices":[source],"wantedServices":[]});
    Board::parse(&serde_json::to_vec(&board).unwrap(), Limits::default())
        .ok()?
        .offerings
        .into_values()
        .next()
}

/// The pinned offering.
pub(crate) fn offering() -> Offering {
    try_offering(source()).unwrap()
}

/// The pinned terms: minimum price 1, one credit per 1000 ms, 1 ms to 60 s.
pub(crate) fn terms() -> Terms {
    Terms::parse(&offering(), PROVIDER).unwrap()
}

// CO-02: 60000 ms costs at most 60, 1201 billed ms cost 2 and 1 ms costs 1; rate 0 with minimum 3 costs 3 either way.
#[test]
fn price_vectors() {
    let t = terms();
    assert_eq!(t.maximum_price(60_000), Ok(60));
    assert_eq!(t.price_for(1201), Ok(2));
    assert_eq!(t.price_for(1), Ok(1));
    assert_eq!(t.price_for(0), Err(Error::Invalid));
    assert_eq!(t.maximum_price(60_001), Err(Error::Invalid));
    assert_eq!(t.maximum_price(0), Err(Error::Invalid));
    assert_eq!(t.maximum_result_bytes, 1_000_000);
    assert!(t.offers(&RuntimePair::new("javascript", "ECMAScript 2024").unwrap()));
    assert!(!t.offers(&RuntimePair::new("javascript", "ECMAScript 2023").unwrap()));
    let mut free = source();
    free["pricing"]["minimumPrice"] = 3.into();
    free["pricing"]["executionTimeFactor"]["numerator"] = 0.into();
    let free = Terms::parse(&try_offering(free).unwrap(), PROVIDER).unwrap();
    assert_eq!(
        (free.maximum_price(60_000), free.price_for(1201)),
        (Ok(3), Ok(3))
    );
}

// Refused offerings: another service, version or model, a fixed price or check price, a missing precondition or field,
// zero values, an inverted time range, empty, malformed or duplicate runtimes, a foreign issuer and overflow.
#[test]
fn invalid_offerings_are_refused() {
    let refused = |change: &dyn Fn(&mut Value)| {
        let mut o = source();
        change(&mut o);
        try_offering(o).map(|offering| Terms::parse(&offering, PROVIDER))
    };
    let invalid = |change: &dyn Fn(&mut Value)| {
        let outcome = refused(change);
        assert!(!matches!(outcome, Some(Ok(_))), "accepted");
    };
    invalid(&|o| o["pricing"]["model"] = "cr2se.other".into());
    invalid(&|o| o["serviceVersion"] = 2.into());
    invalid(&|o| o["checkPrice"] = 1.into());
    invalid(&|o| o["preconditions"] = serde_json::json!([]));
    invalid(&|o| o["pricing"]["minimumPrice"] = 0.into());
    invalid(&|o| o["pricing"]["executionTimeFactor"]["denominator"] = 0.into());
    invalid(&|o| {
        o["info"]
            .as_object_mut()
            .unwrap()
            .remove("maximumResultBytes");
    });
    invalid(&|o| o["info"]["maximumResultBytes"] = 0.into());
    invalid(&|o| o["info"]["minimumExecutionMilliseconds"] = 60_001.into());
    invalid(&|o| o["info"]["runtimes"] = serde_json::json!([]));
    invalid(&|o| {
        o["info"]["runtimes"] = serde_json::json!([{"language": "JS", "languageVersion": "1"}])
    });
    invalid(&|o| {
        o["info"]["runtimes"] = serde_json::json!([{"language": "js", "languageVersion": ""}])
    });
    invalid(&|o| {
        o["info"]["runtimes"] = serde_json::json!([
            {"language": "js", "languageVersion": "1"},
            {"language": "js", "languageVersion": "1"}
        ])
    });
    invalid(&|o| {
        o["pricing"]["executionTimeFactor"]["numerator"] = u64::MAX.into();
        o["info"]["maximumExecutionMilliseconds"] = u64::MAX.into();
    });
    assert_eq!(
        Terms::parse(&offering(), IdentityId([9; 32])),
        Err(Error::Invalid)
    );
}
