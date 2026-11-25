//! Validation of a Public Feeds offering into immutable terms: one fixed positive read price and six message and response limits.
//!
//! Callers: the provider adapter, the requester client, local publication and the reader. A version 1 offering carries the `pricing` object
//! (`model` and `readPrice`), never the Board's fixed `price` and never a `checkPrice` because the check is local and included. It names the
//! `cr2se.identity` precondition and all six `info` limits. The credit issuer need not be the publisher. This profile also bounds the limits so
//! that one complete read result fits the Services value budget (see [`PROFILE_MAXIMUM_RESPONSE_BYTES`]); an offering above them is refused
//! before anything is spent, like any other value the node could not honor.
use super::error::Error;
use crate::modules::board::offering::{Direction, Offering, integer};
use serde_json::Value;

/// Service identifier of the standard offering.
pub const SERVICE: &str = "cr2se.open-social-messaging";
/// The only supported service version.
pub const VERSION: u32 = 1;
/// The only supported pricing model.
pub const PRICING_MODEL: &str = "cr2se.open-social-messaging.v1";
/// Largest `maximumResults` of this profile.
pub const PROFILE_MAXIMUM_RESULTS: u64 = 64;
/// Largest `maximumResponseBytes` of this profile: a complete read result must fit one Services value (65536 bytes), including field names and hashes.
pub const PROFILE_MAXIMUM_RESPONSE_BYTES: u64 = 32_768;
/// Largest `maximumMessageBytes` of this profile: a hosted feed post is one publication, whose content is at most 16384 bytes.
pub const PROFILE_MAXIMUM_MESSAGE_BYTES: u64 = 16_384;

/// The offering limits that bound every message and every result (specification section 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Largest permitted read `limit`.
    pub maximum_results: u32,
    /// Largest attachment count of one returned message; zero forbids attachments.
    pub maximum_attachments_per_message: u32,
    /// Largest UTF-8 body byte length.
    pub maximum_body_bytes: u64,
    /// Largest `dataSize` of one attachment.
    pub maximum_attachment_bytes: u64,
    /// Largest canonical message byte length.
    pub maximum_message_bytes: u64,
    /// Largest sum of canonical message byte lengths in one read result.
    pub maximum_response_bytes: u64,
}

impl Limits {
    /// The local safe limits for content whose offering is not known (a hosted post or an imported message): the profile's maxima.
    pub fn profile() -> Self {
        tracing::trace!("Reading the profile feed limits");
        Self {
            maximum_results: PROFILE_MAXIMUM_RESULTS as u32,
            maximum_attachments_per_message: 8,
            maximum_body_bytes: 65_536,
            maximum_attachment_bytes: PROFILE_MAXIMUM_MESSAGE_BYTES,
            maximum_message_bytes: PROFILE_MAXIMUM_MESSAGE_BYTES,
            maximum_response_bytes: PROFILE_MAXIMUM_RESPONSE_BYTES,
        }
    }
}

/// Validated Public Feeds version-one terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terms {
    /// The exact price of one successful `read`, in credits of the offering's issuer.
    pub read_price: u64,
    /// The message and result limits.
    pub limits: Limits,
}

impl Terms {
    /// Validate a provided offering.
    /// # Errors
    /// `Unsupported` for another service, version or pricing model; `Invalid` for a missing, zero (except the attachment count), fractional or out-of-range
    /// value, a fixed `price`, a `checkPrice`, a missing `cr2se.identity` precondition, a wanted offering or `maximumMessageBytes` above
    /// `maximumResponseBytes`; `Limit` for a value above this profile's bounds.
    pub fn parse(offering: &Offering) -> Result<Self, Error> {
        tracing::trace!("Validating a Public Feeds offering");
        let v = &offering.source;
        if offering.service != SERVICE
            || offering.version != VERSION
            || v["pricing"]["model"] != PRICING_MODEL
        {
            return Err(Error::Unsupported);
        }
        if offering.direction != Direction::Provided
            || v.get("price").is_some()
            || v.get("checkPrice").is_some()
            || !v["preconditions"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == "cr2se.identity"))
        {
            return Err(Error::Invalid);
        }
        let info = &v["info"];
        let limits = Limits {
            maximum_results: u32::try_from(number(info, "maximumResults", 1)?)
                .map_err(|_| Error::Invalid)?,
            maximum_attachments_per_message: u32::try_from(number(
                info,
                "maximumAttachmentsPerMessage",
                0,
            )?)
            .map_err(|_| Error::Invalid)?,
            maximum_body_bytes: number(info, "maximumBodyBytes", 1)?,
            maximum_attachment_bytes: number(info, "maximumAttachmentBytes", 1)?,
            maximum_message_bytes: number(info, "maximumMessageBytes", 1)?,
            maximum_response_bytes: number(info, "maximumResponseBytes", 1)?,
        };
        if limits.maximum_message_bytes > limits.maximum_response_bytes {
            return Err(Error::Invalid);
        }
        if u64::from(limits.maximum_results) > PROFILE_MAXIMUM_RESULTS
            || limits.maximum_message_bytes > PROFILE_MAXIMUM_MESSAGE_BYTES
            || limits.maximum_response_bytes > PROFILE_MAXIMUM_RESPONSE_BYTES
        {
            return Err(Error::Limit);
        }
        Ok(Self {
            read_price: number(&v["pricing"], "readPrice", 1)?,
            limits,
        })
    }
}

// An exact uint64 member at least `minimum`, rejecting decimals, negatives, strings and a missing value.
fn number(value: &Value, name: &str, minimum: u64) -> Result<u64, Error> {
    tracing::trace!("Reading a Public Feeds term");
    value
        .get(name)
        .and_then(integer)
        .filter(|n| *n >= minimum)
        .ok_or(Error::Invalid)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::{
        board::{config::Limits as BoardLimits, offering::Board},
        identity::api::IdentityId,
    };

    /// The acceptance offering issued by identity `[2; 32]`: read price 3, up to 10 results, four attachments, 1024-byte bodies, 4096-byte attachments,
    /// 8192-byte messages and 16384-byte responses.
    pub(crate) fn offering() -> Offering {
        offering_with(|_| ())
    }

    /// The acceptance offering after `edit` changed its JSON source.
    pub(crate) fn offering_with(edit: impl FnOnce(&mut Value)) -> Offering {
        let mut o: Value = serde_json::from_str(include_str!("fixtures/offering.json")).unwrap();
        o["creditIssuer"] = crate::modules::identity::text::format(IdentityId([2; 32])).into();
        edit(&mut o);
        let board = serde_json::json!({"version":1,"providedServices":[o],"wantedServices":[]});
        Board::parse(&serde_json::to_vec(&board).unwrap(), BoardLimits::default())
            .unwrap()
            .offerings
            .remove("open-social-feed")
            .unwrap()
    }

    // The acceptance offering's price and limits are read exactly and unknown compatible members are inert.
    #[test]
    fn the_acceptance_offering_parses() {
        let t = Terms::parse(&offering()).unwrap();
        assert_eq!(t.read_price, 3);
        assert_eq!(
            t.limits,
            Limits {
                maximum_results: 10,
                maximum_attachments_per_message: 4,
                maximum_body_bytes: 1024,
                maximum_attachment_bytes: 4096,
                maximum_message_bytes: 8192,
                maximum_response_bytes: 16384,
            }
        );
        let mut o = offering();
        o.source["info"]["future"] = true.into();
        assert_eq!(Terms::parse(&o), Ok(t));
    }

    // PF-08: a message limit above the response limit is an invalid offering; equal limits are valid.
    #[test]
    fn message_limit_above_the_response_limit_is_invalid() {
        let mut o = offering();
        o.source["info"]["maximumMessageBytes"] = 16_385.into();
        assert_eq!(Terms::parse(&o), Err(Error::Invalid));
        let mut o = offering();
        o.source["info"]["maximumMessageBytes"] = 16_384.into();
        assert!(Terms::parse(&o).is_ok());
        o.source["info"]["maximumResponseBytes"] = 16_383.into();
        assert_eq!(Terms::parse(&o), Err(Error::Invalid));
    }

    // Every required member rejects a missing value, a negative, a fraction and a string; zero is refused except for the attachment count.
    #[test]
    fn every_member_is_checked() {
        let members = [
            ("pricing", "readPrice", 1),
            ("info", "maximumResults", 1),
            ("info", "maximumAttachmentsPerMessage", 0),
            ("info", "maximumBodyBytes", 1),
            ("info", "maximumAttachmentBytes", 1),
            ("info", "maximumMessageBytes", 1),
            ("info", "maximumResponseBytes", 1),
        ];
        for (parent, name, minimum) in members {
            let mut bad = vec![
                serde_json::json!(-1),
                serde_json::json!(1.5),
                serde_json::json!("1"),
                Value::Null,
            ];
            if minimum > 0 {
                bad.push(serde_json::json!(0));
            }
            for value in bad {
                let o = offering_with(|o| o[parent][name] = value.clone());
                assert_eq!(Terms::parse(&o), Err(Error::Invalid), "{name} = {value}");
            }
            let o = offering_with(|o| {
                o[parent].as_object_mut().unwrap().remove(name);
            });
            assert_eq!(Terms::parse(&o), Err(Error::Invalid), "{name} missing");
        }
        let zero = offering_with(|o| o["info"]["maximumAttachmentsPerMessage"] = 0.into());
        assert_eq!(
            Terms::parse(&zero)
                .unwrap()
                .limits
                .maximum_attachments_per_message,
            0
        );
    }

    // The exact uint32 range of the two counts and the profile bounds on results and bytes are enforced.
    #[test]
    fn counts_and_profile_bounds_are_enforced() {
        let o = offering_with(|o| o["info"]["maximumResults"] = 4_294_967_296u64.into());
        assert_eq!(Terms::parse(&o), Err(Error::Invalid));
        let o =
            offering_with(|o| o["info"]["maximumAttachmentsPerMessage"] = 4_294_967_296u64.into());
        assert_eq!(Terms::parse(&o), Err(Error::Invalid));
        let o = offering_with(|o| o["info"]["maximumResults"] = 65.into());
        assert_eq!(Terms::parse(&o), Err(Error::Limit));
        let o = offering_with(|o| {
            o["info"]["maximumMessageBytes"] = 16_385.into();
            o["info"]["maximumResponseBytes"] = 16_385.into();
        });
        assert_eq!(Terms::parse(&o), Err(Error::Limit));
        let o = offering_with(|o| o["info"]["maximumResponseBytes"] = 32_769.into());
        assert_eq!(Terms::parse(&o), Err(Error::Limit));
        let o = offering_with(|o| o["info"]["maximumResponseBytes"] = 32_768.into());
        assert!(Terms::parse(&o).is_ok());
    }

    // A fixed price, a check price, a missing identity precondition, a wanted offering, another model, service or version are refused.
    #[test]
    fn forbidden_shapes_are_refused() {
        let cases: [fn(&mut Offering); 5] = [
            |o| o.source["price"] = 1.into(),
            |o| o.source["checkPrice"] = 1.into(),
            |o| o.source["preconditions"] = serde_json::json!([]),
            |o| o.direction = Direction::Wanted,
            |o| o.source["preconditions"] = serde_json::json!(["other"]),
        ];
        for edit in cases {
            let mut o = offering();
            edit(&mut o);
            assert_eq!(Terms::parse(&o), Err(Error::Invalid));
        }
        let mut o = offering();
        o.source["pricing"]["model"] = "other".into();
        assert_eq!(Terms::parse(&o), Err(Error::Unsupported));
        let mut o = offering();
        o.source.as_object_mut().unwrap().remove("pricing");
        assert_eq!(Terms::parse(&o), Err(Error::Unsupported));
        let mut o = offering();
        o.service = "cr2se.storage".into();
        assert_eq!(Terms::parse(&o), Err(Error::Unsupported));
        let mut o = offering();
        o.version = 2;
        assert_eq!(Terms::parse(&o), Err(Error::Unsupported));
    }

    // An invalid credit issuer never reaches the terms: the Board refuses the offering before anything could be spent.
    #[test]
    fn an_invalid_issuer_is_refused_before_terms() {
        let mut o: Value = serde_json::from_str(include_str!("fixtures/offering.json")).unwrap();
        o["creditIssuer"] = "not-an-identity".into();
        let board = serde_json::json!({"version":1,"providedServices":[o],"wantedServices":[]});
        assert!(
            Board::parse(&serde_json::to_vec(&board).unwrap(), BoardLimits::default()).is_err()
        );
    }

    // The profile limits are exactly the documented maxima.
    #[test]
    fn profile_limits_match_the_documented_maxima() {
        let l = Limits::profile();
        assert_eq!(
            (
                l.maximum_results,
                l.maximum_message_bytes,
                l.maximum_response_bytes
            ),
            (64, 16_384, 32_768)
        );
    }
}
