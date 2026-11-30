//! The Computation requester contract, installed for both the requester and the provider role.
//!
//! Services validates quotes, inputs and results through it. The quote is the metered price of the offering at the
//! requested time limit, calculated by the requester itself; the provider states no factors. A completion record is
//! accepted only when its fields, billed time and exact price agree with the accepted terms and input. The check is the
//! requester's own local re-execution, run by `node-ctl compute-check`, so `verify` concludes nothing here.
use crate::modules::{
    board::{definition::Definition, offering::Offering},
    computation::{
        completion::Completion as Record, input::Input, standard::Catalogue, terms::Terms,
    },
    services::{
        Error,
        fields::Fields,
        handler::{Blob, Check, Invocation, Requester},
        pricing::Price,
        registry::Standards,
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
    /// Build the client for a definition the catalogue recognizes as the pinned Computation contract, under the value
    /// bounds Services applies.
    /// # Errors
    /// `Invalid` for unusable value bounds; `Unsupported` or `Invalid` when the catalogue does not recognize the definition.
    pub fn new(
        definition: Definition,
        catalogue: &Catalogue,
        values: Budget,
    ) -> Result<Self, Error> {
        tracing::trace!("Constructing the Computation requester client");
        if values.depth == 0 || values.depth > 31 || values.nodes == 0 || values.bytes == 0 {
            return Err(Error::Invalid);
        }
        catalogue.validate(&definition)?;
        Ok(Self { definition, values })
    }
}

// The terms of a provided offering, whose issuer is its publisher.
fn terms_of(offering: &Offering) -> Result<Terms, Error> {
    Terms::parse(offering, offering.issuer).map_err(Error::from)
}

// A record's shape alone: a known outcome, its billing fields and only the text field that outcome allows.
fn record_shape(value: &Value) -> Result<(), Error> {
    let f = Fields::new(value)?;
    f.u64("billedMilliseconds")?;
    f.u64("price")?;
    let allowed: &[&str] = match f.text("outcome")? {
        "result" => {
            f.text("result")?;
            &["result"]
        }
        "timeLimitReached" => &[],
        "executionError" => &["diagnostic"],
        _ => return Err(Error::Invalid),
    };
    f.only(&["result", "diagnostic"], allowed)
}

// The check input: the original input and outcome, with the original result only for a result.
fn check_input(value: &Value) -> Result<(), Error> {
    Input::parse(value).map_err(Error::from)?;
    let f = Fields::new(value)?;
    let allowed: &[&str] = match f.text("originalOutcome")? {
        "result" => {
            f.text("originalResult")?;
            &["originalResult"]
        }
        "timeLimitReached" | "executionError" => &[],
        _ => return Err(Error::Invalid),
    };
    f.only(&["originalResult"], allowed)
}

// The check output: a verdict and, optionally, the local outcome and result.
fn check_output(value: &Value) -> Result<(), Error> {
    let f = Fields::new(value)?;
    if !matches!(f.text("outcome")?, "pass" | "fail" | "inconclusive") {
        return Err(Error::Invalid);
    }
    if f.has("checkedOutcome")
        && !matches!(
            f.text("checkedOutcome")?,
            "result" | "timeLimitReached" | "executionError"
        )
    {
        return Err(Error::Invalid);
    }
    if f.has("checkedResult") {
        f.text("checkedResult")?;
    }
    Ok(())
}

impl Semantics for Client {
    // Apply the operation rules to this installed contract's own descriptors only.
    fn validate(&self, descriptor: &serde_json::Value, value: &Value) -> Result<(), Error> {
        tracing::trace!("Applying Computation contract semantics");
        let definition = self.definition.document.value();
        value.bounded(self.values)?;
        if descriptor == &definition["input"] {
            Input::parse(value).map(|_| ()).map_err(Error::from)
        } else if descriptor == &definition["output"] {
            record_shape(value)
        } else if descriptor == &definition["check"]["input"] {
            check_input(value)
        } else if descriptor == &definition["check"]["output"] {
            check_output(value)
        } else {
            Err(Error::Unsupported)
        }
    }

    // No Computation field is a floating-point value.
    fn nonfinite(&self) -> bool {
        false
    }
}

impl Requester for Client {
    // The exact definition installed with this code.
    fn definition(&self) -> &Definition {
        &self.definition
    }

    // Economic understanding: the exact metered model and its bounds.
    fn terms(&self, offering: &Offering) -> Result<(), Error> {
        tracing::trace!("Validating Computation offering economics");
        terms_of(offering).map(|_| ())
    }

    // The metered price at the requested limit, from the offering and the requester's own input; no factors exist.
    fn pricing_for(
        &self,
        offering: &Offering,
        metadata: &Value,
        factors: &Value,
    ) -> Result<Price, Error> {
        tracing::trace!("Pricing a Computation quote");
        if !matches!(factors, Value::Object(fields) if fields.is_empty()) {
            return Err(Error::Invalid);
        }
        let terms = terms_of(offering)?;
        let input = Input::parse(metadata).map_err(Error::from)?;
        input.fits(&terms).map_err(Error::from)?;
        Ok(Price::Computation {
            minimum: terms.minimum_price,
            numerator: terms.execution_time.numerator,
            denominator: terms.execution_time.denominator,
            milliseconds: input.limit_ms,
        })
    }

    // A record must agree with the accepted terms and input: outcome fields, billed time and the exact price.
    fn validate_result(
        &self,
        invocation: &Invocation,
        input: &Value,
        output: &Value,
    ) -> Result<(), Error> {
        tracing::trace!("Validating a Computation completion record");
        let terms = terms_of(&invocation.offering)?;
        let input = Input::parse(input).map_err(Error::from)?;
        Record::parse(output, &terms, &input)
            .map(|_| ())
            .map_err(Error::from)
    }

    // The check is a separate local re-execution; nothing can be concluded from the record alone.
    fn verify(&self, _: &Value, _: &Blob, _: &Value, _: Option<&Value>) -> Result<Check, Error> {
        Ok(Check::Inconclusive)
    }
}
