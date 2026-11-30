//! The pinned standard catalogues of every family a node may install, and a composite that recognizes all of them.
//!
//! Callers: owner opening (the Services registry validates every definition through [`Recognized`]) and offering preparation
//! (each configured family's definition comes from [`Catalogues::definition`]). Each family's catalogue refuses every other
//! family's definition, so at most one accepts any definition; the composite never widens what one family accepts.
use super::config::{Family, Section};
use crate::modules::{
    board::definition::Definition,
    computation, discovery, file_sharing, hosted_publications,
    identity::api::IdentityId,
    messaging, pages, public_feeds,
    services::{self, registry::Standards},
    storage,
};
use std::sync::Arc;

/// A catalogue recognizing a definition when any one of its member catalogues does.
pub struct Recognized(pub Vec<Arc<dyn Standards>>);

impl Standards for Recognized {
    /// Accept a definition the first member accepts.
    /// # Errors
    /// The last member's refusal when none accepts; `Unsupported` with no members.
    fn validate(&self, definition: &Definition) -> Result<(), services::Error> {
        tracing::trace!("Recognizing a definition against the installed catalogues");
        let mut last = services::Error::Unsupported;
        for catalogue in &self.0 {
            match catalogue.validate(definition) {
                Ok(()) => return Ok(()),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
}

/// Every pinned catalogue a node uses, loaded once at startup.
pub struct Catalogues {
    /// `cr2se.storage` version 1.
    pub storage: Arc<storage::standard::Catalogue>,
    /// `cr2se.messaging` version 1.
    pub messaging: Arc<messaging::standard::Catalogue>,
    /// `cr2se.hosted-publication` version 1.
    pub hosted: Arc<hosted_publications::standard::Catalogue>,
    /// `cr2se.page` version 1.
    pub pages: Arc<pages::service::standard::Catalogue>,
    /// `cr2se.open-social-messaging` version 1.
    pub feeds: Arc<public_feeds::service::standard::Catalogue>,
    /// `cr2se.discovery` version 1.
    pub discovery: Arc<discovery::standard::Catalogue>,
    /// `cr2se.public-file-sharing` version 1.
    pub files: Arc<file_sharing::standard::Catalogue>,
    /// `cr2se.computation` version 1.
    pub computation: Arc<computation::standard::Catalogue>,
}

impl Catalogues {
    /// Load every pinned catalogue with default document limits.
    /// # Errors
    /// A message naming the catalogue that failed to load (a build defect, never peer input).
    pub fn new() -> Result<Self, String> {
        tracing::trace!("Loading every pinned family catalogue");
        let failed = |name: &str| format!("the {name} catalogue failed to load");
        Ok(Self {
            storage: Arc::new(
                storage::standard::Catalogue::new(Default::default())
                    .map_err(|_| failed("Storage"))?,
            ),
            messaging: Arc::new(
                messaging::standard::Catalogue::new(Default::default())
                    .map_err(|_| failed("Messaging"))?,
            ),
            hosted: Arc::new(
                hosted_publications::standard::Catalogue::new(Default::default())
                    .map_err(|_| failed("Hosted Publications"))?,
            ),
            pages: Arc::new(
                pages::service::standard::Catalogue::new(Default::default())
                    .map_err(|_| failed("Page"))?,
            ),
            feeds: Arc::new(
                public_feeds::service::standard::Catalogue::new(Default::default())
                    .map_err(|_| failed("Public Feeds"))?,
            ),
            discovery: Arc::new(
                discovery::standard::Catalogue::new(Default::default())
                    .map_err(|_| failed("Discovery"))?,
            ),
            files: Arc::new(
                file_sharing::standard::Catalogue::new(Default::default())
                    .map_err(|_| failed("File Sharing"))?,
            ),
            computation: Arc::new(
                computation::standard::Catalogue::new(Default::default())
                    .map_err(|_| failed("Computation"))?,
            ),
        })
    }

    /// The composite the Services registry validates definitions with: Storage and every optional family.
    pub fn recognized(&self) -> Recognized {
        tracing::trace!("Combining every pinned family catalogue");
        Recognized(vec![
            self.storage.clone(),
            self.messaging.clone(),
            self.hosted.clone(),
            self.pages.clone(),
            self.feeds.clone(),
            self.discovery.clone(),
            self.files.clone(),
            self.computation.clone(),
        ])
    }

    /// The standard definitions of every offering of `section` published by `issuer`, in the order of
    /// `Section::offering_values`.
    /// # Errors
    /// As [`Catalogues::definition`].
    pub fn definitions(
        &self,
        section: &Section,
        issuer: IdentityId,
    ) -> Result<Vec<Definition>, String> {
        tracing::trace!("Building every standard definition of a configured family");
        let refused = || {
            format!(
                "the {} terms are not a valid standard definition",
                section.family.section()
            )
        };
        let offerings = section.offerings(issuer).map_err(|_| refused())?;
        offerings
            .iter()
            .map(|offering| match section.family {
                Family::Files => self.files.definition(offering).map_err(|_| refused()),
                _ => self.definition(section, issuer),
            })
            .collect()
    }

    /// The standard definition of `section`'s offering published by `issuer`.
    /// # Errors
    /// A message naming the family when the Board or the family's catalogue refuses the offering.
    pub fn definition(&self, section: &Section, issuer: IdentityId) -> Result<Definition, String> {
        tracing::trace!("Building a configured family's standard definition");
        let refused = || {
            format!(
                "the {} terms are not a valid standard definition",
                section.family.section()
            )
        };
        let offering = section.offering(issuer).map_err(|_| refused())?;
        match section.family {
            Family::Messaging => self.messaging.definition(&offering),
            Family::Hosted => self.hosted.definition(&offering),
            Family::Pages => self.pages.definition(&offering),
            Family::Feeds => self.feeds.definition(&offering),
            Family::Discovery => self.discovery.definition(&offering),
            Family::Files => self.files.definition(&offering),
            Family::Computation => self.computation.definition(&offering),
        }
        .map_err(|_| refused())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each configured family's definition is recognized by the composite, and only by its own member catalogue.
    #[test]
    fn every_family_definition_is_recognized_once() {
        let catalogues = Catalogues::new().unwrap();
        let recognized = catalogues.recognized();
        let members: Vec<Arc<dyn Standards>> = recognized.0.clone();
        for family in Family::ALL {
            let section = Section::defaults(family);
            let definition = catalogues
                .definition(&section, IdentityId([3; 32]))
                .unwrap();
            recognized.validate(&definition).unwrap();
            let accepting = members
                .iter()
                .filter(|c| c.validate(&definition).is_ok())
                .count();
            assert_eq!(accepting, 1, "{family:?}");
        }
    }

    // A composite with no members recognizes nothing.
    #[test]
    fn an_empty_composite_refuses() {
        let catalogues = Catalogues::new().unwrap();
        let definition = catalogues
            .definition(&Section::defaults(Family::Feeds), IdentityId([3; 32]))
            .unwrap();
        assert!(Recognized(Vec::new()).validate(&definition).is_err());
    }
}
