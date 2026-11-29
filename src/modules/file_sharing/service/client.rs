//! The File Sharing requester contract, installed for both the requester and the provider role.
//!
//! Services validates quotes, inputs and results through it. The client prices from the offering and what it knows itself:
//! a manifest is priced from the provider's stated length, which can never exceed the bound the requester set and which the
//! result must then equal, and a download is priced from the range of the requester's own verified manifest, never from the
//! provider's word. Results are accepted only when the local check passes. The service has no remote check. Manifests come
//! through the [`Manifests`] port; a share ID is the hash of its manifest, so any verified copy of it is equivalent.
use crate::modules::{
    board::{definition::Definition, offering::Offering},
    discovery::codec::ShareId,
    file_sharing::{
        check,
        error::Error as FileError,
        manifest::Manifest,
        profile,
        request::Request,
        response::Response,
        standard::Catalogue,
        terms::{MINIMUM_MANIFEST_BYTES, Terms},
    },
    services::{
        Error,
        fields::Fields,
        handler::{Blob, Check, Invocation, Requester},
        pricing::Price,
        registry::Standards,
        validation::{self, Semantics},
        value::{Budget, Value},
    },
};
use std::sync::Arc;

/// The verified manifests this node holds, as host or downloader.
pub trait Manifests: Send + Sync {
    /// The verified manifest of `share`, if this node holds one.
    fn manifest(&self, share: ShareId) -> Option<Arc<Manifest>>;
}

/// The requester implementation; construction registers nothing and publishes nothing.
pub struct Client {
    definition: Definition,
    manifests: Arc<dyn Manifests>,
    values: Budget,
}

impl Client {
    /// Build the client for a definition the catalogue recognizes as the pinned File Sharing contract.
    /// # Errors
    /// `Invalid` for unusable value bounds; `Unsupported` or `Invalid` when the catalogue does not recognize the definition.
    pub fn new(
        definition: Definition,
        catalogue: &Catalogue,
        manifests: Arc<dyn Manifests>,
        values: Budget,
    ) -> Result<Self, Error> {
        tracing::trace!("Constructing the File Sharing requester client");
        if values.depth == 0 || values.depth > 31 || values.nodes == 0 || values.bytes == 0 {
            return Err(Error::Invalid);
        }
        catalogue.validate(&definition)?;
        Ok(Self {
            definition,
            manifests,
            values,
        })
    }

    // Both budgets apply; neither can enlarge the other.
    fn budget(&self, caller: Budget) -> Budget {
        Budget {
            depth: caller.depth.min(self.values.depth),
            nodes: caller.nodes.min(self.values.nodes),
            bytes: caller.bytes.min(self.values.bytes),
        }
    }

    // The exact terms of a provided offering, whose issuer is its publisher.
    fn parsed(&self, offering: &Offering) -> Result<Terms, Error> {
        Terms::parse(offering, offering.issuer).map_err(map)
    }

    // Price a request from its factors and this node's own knowledge.
    fn price(
        &self,
        offering: &Offering,
        metadata: &Value,
        factors: &Value,
    ) -> Result<Price, Error> {
        tracing::trace!("Pricing a File Sharing quote");
        let terms = self.parsed(offering)?;
        metadata.bounded(self.values)?;
        factors.bounded(self.values)?;
        let request = Request::parse(metadata).map_err(map)?;
        request.check_limits(&terms).map_err(map)?;
        // The single factor a provider states, which must be the only member.
        let one = |name: &str| -> Result<u64, Error> {
            match factors {
                Value::Object(fields) if fields.len() == 1 => Fields::new(factors)?.u64(name),
                _ => Err(Error::Invalid),
            }
        };
        let price = match &request {
            Request::Manifest {
                maximum_manifest_bytes,
                ..
            } => {
                let length = one("manifestBytes")?;
                if length < MINIMUM_MANIFEST_BYTES
                    || length > (*maximum_manifest_bytes).min(terms.maximum_manifest_bytes)
                {
                    return Err(Error::Invalid);
                }
                terms.manifest_price(length).map_err(map)?
            }
            Request::Download { share_id, range } => {
                let stated = one("downloadBytes")?;
                let manifest = self.manifests.manifest(*share_id).ok_or(Error::Denied)?;
                if range.bytes(&manifest, &terms).map_err(map)? != stated {
                    return Err(Error::Invalid);
                }
                terms.download_price(stated).map_err(map)?
            }
            Request::Catalog { .. } => {
                if !matches!(factors, Value::Object(fields) if fields.is_empty()) {
                    return Err(Error::Invalid);
                }
                terms.catalog_price
            }
        };
        Ok(Price::Fixed(price))
    }
}

// A module error as a Services error.
fn map(error: FileError) -> Error {
    Error::from(error)
}

impl Semantics for Client {
    // Apply the operation rules to this installed contract's own descriptors only.
    fn validate(&self, descriptor: &serde_json::Value, value: &Value) -> Result<(), Error> {
        let definition = self.definition.document.value();
        value.bounded(self.values)?;
        if descriptor == &definition["input"] {
            Request::parse(value).map(|_| ()).map_err(map)
        } else if descriptor == &definition["output"] {
            Response::parse(value).map(|_| ()).map_err(map)
        } else if descriptor == &definition["check"]["input"] {
            Fields::new(value)?.text("operation").map(|_| ())
        } else if descriptor == &definition["check"]["output"] {
            match Fields::new(value)?.text("outcome")? {
                "pass" | "fail" | "inconclusive" => Ok(()),
                _ => Err(Error::Invalid),
            }
        } else {
            Err(Error::Unsupported)
        }
    }

    // No File Sharing operation interprets floating-point values.
    fn nonfinite(&self) -> bool {
        false
    }
}

impl Requester for Client {
    // The exact definition installed with this code.
    fn definition(&self) -> &Definition {
        &self.definition
    }

    // Economic understanding is independent of any share.
    fn terms(&self, offering: &Offering) -> Result<(), Error> {
        self.parsed(offering).map(|_| ())
    }

    // Every price follows from the offering, the request and the stated or derived length.
    fn pricing_for(
        &self,
        offering: &Offering,
        metadata: &Value,
        factors: &Value,
    ) -> Result<Price, Error> {
        self.price(offering, metadata, factors)
    }

    // The complete request is its own bounded projection.
    fn assessment_metadata(&self, input: &Value, budget: Budget) -> Result<Value, Error> {
        input.bounded(self.budget(budget))?;
        Request::parse(input).map_err(map)?;
        Ok(input.clone())
    }

    // The provider's metadata must be exactly the request and its factors a single known length or none.
    fn validate_assessment(
        &self,
        input: &Value,
        metadata: &Value,
        factors: &Value,
        budget: Budget,
    ) -> Result<(), Error> {
        let budget = self.budget(budget);
        factors.bounded(budget)?;
        if self.assessment_metadata(input, budget)? != *metadata {
            return Err(Error::Invalid);
        }
        let expected = match Request::parse(input).map_err(map)? {
            Request::Manifest { .. } => Some("manifestBytes"),
            Request::Download { .. } => Some("downloadBytes"),
            Request::Catalog { .. } => None,
        };
        let Value::Object(fields) = factors else {
            return Err(Error::Invalid);
        };
        match (expected, fields.as_slice()) {
            (None, []) => Ok(()),
            (Some(name), [(n, Value::Uint64(_))]) if n == name => Ok(()),
            _ => Err(Error::Invalid),
        }
    }

    // The complete input must be the accepted projection.
    fn validate_input(&self, metadata: &Value, input: &Value, budget: Budget) -> Result<(), Error> {
        let budget = self.budget(budget);
        validation::complete(
            input,
            &self.definition.document.value()["input"],
            budget,
            self,
        )?;
        if input != metadata {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    // A result must pass its local check against the original request, and a manifest must have the quoted length.
    fn validate_result(
        &self,
        invocation: &Invocation,
        input: &Value,
        output: &Value,
    ) -> Result<(), Error> {
        tracing::trace!("Locally checking a File Sharing result before accepting it");
        let terms = self.parsed(&invocation.offering)?;
        let request = Request::parse(input).map_err(map)?;
        let response = Response::parse(output).map_err(map)?;
        let outcome = match &request {
            Request::Manifest { .. } => {
                if let Response::Manifest { manifest, .. } = &response
                    && Fields::new(&invocation.factors)?.u64("manifestBytes")?
                        != manifest.len() as u64
                {
                    return Err(Error::Invalid);
                }
                check::manifest(&request, &response, &terms, profile::MAXIMUM_FILES)
            }
            Request::Download { share_id, .. } => {
                let manifest = self.manifests.manifest(*share_id).ok_or(Error::Denied)?;
                check::download(&request, &response, &manifest, &terms)
            }
            Request::Catalog { .. } => {
                check::catalog(&request, &response, &terms, invocation.provider)
            }
        };
        if outcome == Check::Pass {
            Ok(())
        } else {
            Err(Error::Invalid)
        }
    }

    // Results are judged in `validate_result`; no further context-free conclusion exists.
    fn verify(&self, _: &Value, _: &Blob, _: &Value, _: Option<&Value>) -> Result<Check, Error> {
        Ok(Check::Inconclusive)
    }
}
