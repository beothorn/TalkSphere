//! The feed requester contract and economic rules, installed for both the reader and the publisher role.
//!
//! Services validates quotes, inputs and results through one installed requester per contract. The price is the offering's fixed `readPrice`; a result must belong to
//! its request and pass the complete local check before it can authorize settlement, so a bad page is never paid for. The check is local and included: it sends nothing
//! to the publisher and costs nothing, and the reader supplies the publisher, the agreed price and the offering limits as the requester-owned expectations.
//! Dependencies: the terms, the codec, the local check and the Services contracts.
use super::{
    check::{self, Evidence, Outcome, Received},
    codec,
    standard::Catalogue,
};
use crate::modules::{
    board::{definition::Definition, offering::Offering},
    identity::api::IdentityId,
    public_feeds::{
        selector::ReadRequest,
        terms::{Limits, Terms},
    },
    services::{
        Error,
        handler::{Blob, Check, Invocation, Requester},
        pricing::Price,
        validation::Semantics,
        value::{Budget, Value},
    },
};

/// The requester implementation; construction registers nothing and publishes nothing.
pub struct Client {
    definition: Definition,
    values: Budget,
}

impl Client {
    /// Build the client for a definition the catalogue recognizes as the pinned feed contract.
    /// # Errors
    /// `Invalid` for unusable value bounds, `Unsupported` or `Invalid` when the catalogue does not recognize the definition.
    pub fn new(
        definition: Definition,
        catalogue: &Catalogue,
        values: Budget,
    ) -> Result<Self, Error> {
        tracing::trace!("Constructing the feed requester client");
        if values.depth == 0 || values.depth > 31 || values.nodes == 0 || values.bytes == 0 {
            return Err(Error::Invalid);
        }
        use crate::modules::services::registry::Standards;
        catalogue.validate(&definition)?;
        Ok(Self { definition, values })
    }
}

impl Semantics for Client {
    // Apply the pinned operation rules to this installed contract's own descriptors only.
    fn validate(&self, descriptor: &serde_json::Value, value: &Value) -> Result<(), Error> {
        tracing::trace!("Applying feed contract semantics");
        let definition = self.definition.document.value();
        value.bounded(self.values)?;
        if descriptor == &definition["input"] {
            codec::parse_request(value).map(|_| ()).map_err(Error::from)
        } else if descriptor == &definition["output"] {
            codec::parse_output(value).map(|_| ()).map_err(Error::from)
        } else if descriptor == &definition["check"]["input"] {
            check_input(value)
        } else if descriptor == &definition["check"]["output"] {
            check_output(value)
        } else {
            Err(Error::Unsupported)
        }
    }

    // No feed operation interprets exceptional floating-point values.
    fn nonfinite(&self) -> bool {
        tracing::trace!("Declaring finite feed value semantics");
        false
    }
}

// The check input carries the reader's evidence; only its top-level types are fixed here and the check judges the rest.
fn check_input(value: &Value) -> Result<(), Error> {
    let Value::Object(fields) = value else {
        return Err(Error::Invalid);
    };
    let get = |name: &str| fields.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    let ok = matches!(get("publisherId"), Some(Value::Bytes(_)))
        && matches!(get("expectedReadPrice"), Some(Value::Uint64(_)))
        && matches!(get("readInput"), Some(Value::Object(_)))
        && matches!(get("offeringLimits"), Some(Value::Object(_)))
        && matches!(get("readOutput"), Some(Value::Object(_)));
    if ok { Ok(()) } else { Err(Error::Invalid) }
}

// The reader-computed conclusion: exactly `pass`, `fail` or `inconclusive`.
fn check_output(value: &Value) -> Result<(), Error> {
    let Value::Object(fields) = value else {
        return Err(Error::Invalid);
    };
    match fields.as_slice() {
        [(name, Value::String(outcome))]
            if name == "outcome"
                && matches!(outcome.as_str(), "pass" | "fail" | "inconclusive") =>
        {
            Ok(())
        }
        _ => Err(Error::Invalid),
    }
}

impl Requester for Client {
    // The exact definition installed with this code.
    fn definition(&self) -> &Definition {
        tracing::trace!("Borrowing the installed feed definition");
        &self.definition
    }

    // Economic understanding is independent of any reservation: the fixed price and the limits must be valid.
    fn terms(&self, offering: &Offering) -> Result<(), Error> {
        tracing::trace!("Validating feed offering economics");
        Terms::parse(offering).map(|_| ()).map_err(Error::from)
    }

    // The price is the offering's fixed read price; it needs no provider factor.
    fn pricing(&self, offering: &Offering, factors: &Value) -> Result<Price, Error> {
        tracing::trace!("Calculating the fixed feed read price");
        if !matches!(factors, Value::Object(fields) if fields.is_empty()) {
            return Err(Error::Unsupported);
        }
        Ok(Price::Fixed(Terms::parse(offering)?.read_price))
    }

    // A result must belong to the request that was made and pass the complete local check at the accepted price, before it can authorize settlement.
    fn validate_result(
        &self,
        invocation: &Invocation,
        input: &Value,
        output: &Value,
    ) -> Result<(), Error> {
        tracing::trace!("Checking a feed result against its request");
        let terms = Terms::parse(&invocation.offering)?;
        let evidence = evidence_of(
            input,
            output,
            Some(invocation.provider),
            Some(terms.read_price),
            Some(terms.limits),
        );
        if check::evaluate(&evidence) == Outcome::Pass {
            Ok(())
        } else {
            Err(Error::Invalid)
        }
    }

    // The local check: the reader computes pass, fail or inconclusive itself from its request and the requester-owned expectations
    // `{publisherId, expectedReadPrice, offeringLimits}` and the output it received. Nothing is sent to the publisher.
    fn verify(
        &self,
        input: &Value,
        _terms: &Blob,
        result: &Value,
        expectations: Option<&Value>,
    ) -> Result<Check, Error> {
        tracing::trace!("Running the local feed check");
        let (publisher, price, limits) =
            expectations.map_or((None, None, None), parse_expectations);
        Ok(
            match check::evaluate(&evidence_of(input, result, publisher, price, limits)) {
                Outcome::Pass => Check::Pass,
                Outcome::Fail => Check::Fail,
                Outcome::Inconclusive => Check::Inconclusive,
            },
        )
    }
}

/// The logical expectation value a reader supplies for the check: the publisher, the agreed read price and the offering limits.
pub fn expectations_value(publisher: IdentityId, price: u64, limits: &Limits) -> Value {
    tracing::trace!("Encoding feed check expectations");
    Value::Object(vec![
        ("publisherId".into(), Value::Bytes(publisher.0.to_vec())),
        ("expectedReadPrice".into(), Value::Uint64(price)),
        (
            "offeringLimits".into(),
            Value::Object(vec![
                (
                    "maximumResults".into(),
                    Value::Uint32(limits.maximum_results),
                ),
                (
                    "maximumAttachmentsPerMessage".into(),
                    Value::Uint32(limits.maximum_attachments_per_message),
                ),
                (
                    "maximumBodyBytes".into(),
                    Value::Uint64(limits.maximum_body_bytes),
                ),
                (
                    "maximumAttachmentBytes".into(),
                    Value::Uint64(limits.maximum_attachment_bytes),
                ),
                (
                    "maximumMessageBytes".into(),
                    Value::Uint64(limits.maximum_message_bytes),
                ),
                (
                    "maximumResponseBytes".into(),
                    Value::Uint64(limits.maximum_response_bytes),
                ),
            ]),
        ),
    ])
}

// The expectations a reader supplied, each `None` when absent or malformed (so the check is inconclusive rather than trusting a guess).
fn parse_expectations(value: &Value) -> (Option<IdentityId>, Option<u64>, Option<Limits>) {
    let Value::Object(fields) = value else {
        return (None, None, None);
    };
    let get = |name: &str| fields.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    let publisher = match get("publisherId") {
        Some(Value::Bytes(b)) => <[u8; 32]>::try_from(b.as_slice()).ok().map(IdentityId),
        _ => None,
    };
    let price = match get("expectedReadPrice") {
        Some(Value::Uint64(n)) => Some(*n),
        _ => None,
    };
    (
        publisher,
        price,
        get("offeringLimits").and_then(parse_limits),
    )
}

// The six limits of an `offeringLimits` object, all required.
fn parse_limits(value: &Value) -> Option<Limits> {
    let Value::Object(fields) = value else {
        return None;
    };
    let get = |name: &str| fields.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    let u64_of = |name: &str| match get(name) {
        Some(Value::Uint64(n)) => Some(*n),
        _ => None,
    };
    let u32_of = |name: &str| match get(name) {
        Some(Value::Uint32(n)) => Some(*n),
        _ => None,
    };
    Some(Limits {
        maximum_results: u32_of("maximumResults")?,
        maximum_attachments_per_message: u32_of("maximumAttachmentsPerMessage")?,
        maximum_body_bytes: u64_of("maximumBodyBytes")?,
        maximum_attachment_bytes: u64_of("maximumAttachmentBytes")?,
        maximum_message_bytes: u64_of("maximumMessageBytes")?,
        maximum_response_bytes: u64_of("maximumResponseBytes")?,
    })
}

/// Build the reader's evidence from raw values, so a malformed output is a failure and only a missing input is inconclusive.
pub fn evidence_of(
    input: &Value,
    output: &Value,
    publisher: Option<IdentityId>,
    agreed_price: Option<u64>,
    limits: Option<Limits>,
) -> Evidence {
    tracing::trace!("Building feed check evidence from raw values");
    let request: Option<ReadRequest> = codec::parse_request(input).ok();
    let received = match output {
        Value::Object(_) => received_of(output),
        _ => Received::Missing,
    };
    Evidence {
        publisher,
        agreed_price,
        request,
        limits,
        received,
    }
}

// An output object as the check sees it: a missing selector is kept as such so the check can fail it.
fn received_of(output: &Value) -> Received {
    let Value::Object(fields) = output else {
        return Received::Missing;
    };
    let selector = fields.iter().find_map(|(n, v)| match (n.as_str(), v) {
        ("selector", Value::String(s)) => Some(s.clone()),
        _ => None,
    });
    let mut patched = fields.clone();
    if selector.is_none() {
        patched.retain(|(n, _)| n != "selector");
        patched.push(("selector".into(), Value::String(String::new())));
    }
    match codec::parse_output(&Value::Object(patched)) {
        Ok(out) => Received::Complete {
            selector,
            messages: out.messages,
            more: out.more,
            price: out.price,
        },
        Err(_) => Received::Malformed,
    }
}
