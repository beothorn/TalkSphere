//! Effect-free configuration of the optional service families a node provides: Messaging, Hosted Publications, direct pages,
//! direct feeds, Discovery, Public File Sharing and Computation.
//!
//! Callers: [`NodeConfig`](super::super::config::NodeConfig) parsing, `node-show` and family composition. Each `node.json` section
//! names one family; an absent or `null` section installs no provider, so older node roots keep their behavior. A present
//! section may be empty (`{}`): every term it omits takes the pinned fixture value widened to the node's finite profile. The
//! terms are validated by the Board parser and by the family's own term parser against a placeholder issuer before anything
//! is opened, so a node never publishes an offering its provider would refuse. Dependencies: Board offering parsing and the
//! family term parsers; no filesystem or network effect.
use crate::modules::{
    board::offering::{Board, Offering},
    computation, discovery, file_sharing, hosted_publications,
    identity::api::IdentityId,
    messaging, pages, public_feeds,
};
use serde_json::{Map, Value, json};

/// Largest message payload, hosted content or page resource the finite profile carries, in bytes; the same bound as one
/// Storage object so a hosted item fits the profile's value budget.
pub const PROFILE_MAXIMUM_CONTENT_BYTES: u64 = 16384;
/// Longest retention any family may offer for one placement, in seconds (one day).
const DEFAULT_RETENTION_SECONDS: u64 = 86_400;
/// Longest total retention any family may offer for one placement, in seconds (one week).
const DEFAULT_TOTAL_RETENTION_SECONDS: u64 = 604_800;
/// Largest sum of record bytes one Discovery index invocation may carry in the finite profile, so the batch fits the
/// profile's 65536-byte value budget with its other fields.
pub const PROFILE_MAXIMUM_INDEX_BYTES: u64 = 32_768;
/// The Board offering identifier of File Sharing version 2, published beside `public-files` (version 1).
pub const FILES_TREE_OFFERING_ID: &str = "public-files-v2";
/// Largest source or result text a Computation provider may advertise, in bytes, so one invocation fits the Computation
/// value budget with its other fields.
pub const PROFILE_MAXIMUM_COMPUTATION_TEXT_BYTES: u64 = 65_536;
/// Longest time limit a Computation provider may advertise, in milliseconds (one minute).
pub const PROFILE_MAXIMUM_EXECUTION_MS: u64 = 60_000;

/// One optional family a node may provide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Family {
    /// `cr2se.messaging` version 1.
    Messaging,
    /// `cr2se.hosted-publication` version 1.
    Hosted,
    /// The publisher-served `cr2se.page` version 1.
    Pages,
    /// The publisher-served `cr2se.open-social-messaging` version 1.
    Feeds,
    /// `cr2se.discovery` version 1.
    Discovery,
    /// `cr2se.public-file-sharing` version 1.
    Files,
    /// `cr2se.computation` version 1.
    Computation,
}

impl Family {
    /// Every family in a fixed order, the order sections are serialized and offerings published.
    pub const ALL: [Family; 7] = [
        Self::Messaging,
        Self::Hosted,
        Self::Pages,
        Self::Feeds,
        Self::Discovery,
        Self::Files,
        Self::Computation,
    ];

    /// The `node.json` member naming this family's section.
    pub fn section(self) -> &'static str {
        tracing::trace!("Naming a family section");
        match self {
            Self::Messaging => "messaging",
            Self::Hosted => "hostedPublications",
            Self::Pages => "pages",
            Self::Feeds => "feeds",
            Self::Discovery => "discovery",
            Self::Files => "files",
            Self::Computation => "computation",
        }
    }

    /// The Board offering identifier of the family's version 2 offering, for families that have one.
    pub fn tree_offering_id(self) -> Option<&'static str> {
        (self == Self::Files).then_some(FILES_TREE_OFFERING_ID)
    }

    /// The Board offering identifier this node publishes for the family.
    pub fn offering_id(self) -> &'static str {
        tracing::trace!("Naming a family offering");
        match self {
            Self::Messaging => "messaging-standard",
            Self::Hosted => "hosted-publication-standard",
            Self::Pages => "page",
            Self::Feeds => "open-social-feed",
            Self::Discovery => "discovery-standard",
            Self::Files => "public-files",
            Self::Computation => "computation-standard",
        }
    }

    // The term members an operator may set: the offering fields beside `info`, then the section's capacity members.
    fn members(self) -> (&'static [&'static str], &'static [&'static str]) {
        tracing::trace!("Listing a family's configurable members");
        match self {
            Self::Messaging => (
                &["pricing", "checkPrice", "info"],
                &["placements", "payloadBytes", "perSender", "perRecipient"],
            ),
            Self::Hosted => (
                &["pricing", "checkPrice", "info"],
                &["placements", "contentBytes", "perPublisher"],
            ),
            Self::Pages => (&["price", "info"], &[]),
            Self::Feeds => (&["pricing", "info"], &["messages"]),
            Self::Discovery => (
                &["pricing", "info"],
                &[
                    "placements",
                    "bytes",
                    "perRequester",
                    "perSigner",
                    "perKey",
                    "records",
                ],
            ),
            Self::Files => (&["pricing", "info"], &["shares", "bytes"]),
            Self::Computation => (
                &["pricing", "info"],
                &["running", "perIdentity", "memoryBytes"],
            ),
        }
    }

    // The pinned acceptance offering, the base every section's omitted terms come from.
    fn fixture(self) -> &'static str {
        tracing::trace!("Reading a family's pinned offering fixture");
        match self {
            Self::Messaging => include_str!("../../../modules/messaging/fixtures/offering.json"),
            Self::Hosted => {
                include_str!("../../../modules/hosted_publications/fixtures/offering.json")
            }
            Self::Pages => include_str!("../../../modules/pages/service/fixtures/offering.json"),
            Self::Feeds => include_str!("../../../modules/public_feeds/fixtures/offering.json"),
            Self::Discovery => include_str!("../../../modules/discovery/fixtures/offering.json"),
            Self::Files => include_str!("../../../modules/file_sharing/fixtures/offering.json"),
            Self::Computation => {
                include_str!("../../../modules/computation/fixtures/offering.json")
            }
        }
    }

    // Profile-sized `info` values replacing the fixture's deliberately tiny acceptance bounds.
    fn profile_info(self) -> Value {
        tracing::trace!("Reading a family's profile-sized info");
        match self {
            Self::Messaging => json!({
                "maximumPayloadBytes": PROFILE_MAXIMUM_CONTENT_BYTES,
                "maximumRetentionSeconds": DEFAULT_RETENTION_SECONDS,
                "maximumTotalRetentionSeconds": DEFAULT_TOTAL_RETENTION_SECONDS,
                "maximumDiscoverResults": 64,
            }),
            Self::Hosted => json!({
                "maximumContentBytes": PROFILE_MAXIMUM_CONTENT_BYTES,
                "maximumRetentionSeconds": DEFAULT_RETENTION_SECONDS,
                "maximumTotalRetentionSeconds": DEFAULT_TOTAL_RETENTION_SECONDS,
                "maximumListResults": 16,
                "maximumAudience": 16,
                "maximumManifestResources": 32,
            }),
            Self::Pages => json!({ "maximumResourceBytes": PROFILE_MAXIMUM_CONTENT_BYTES }),
            Self::Feeds => json!({
                "maximumResults": 16,
                "maximumBodyBytes": 4096,
                "maximumAttachmentBytes": 8192,
                "maximumMessageBytes": public_feeds::terms::PROFILE_MAXIMUM_MESSAGE_BYTES,
                "maximumResponseBytes": public_feeds::terms::PROFILE_MAXIMUM_RESPONSE_BYTES,
            }),
            // The pinned example's limits, narrowed so a batch, a lookup and a page fit the finite value budget.
            Self::Discovery => json!({
                "maximumIndexRecords": 16,
                "maximumIndexBytes": PROFILE_MAXIMUM_INDEX_BYTES,
                "maximumIndexRetentionSeconds": DEFAULT_TOTAL_RETENTION_SECONDS,
                "maximumLookupResults": 32,
                "maximumListResults": 256,
            }),
            // The finite File Sharing profile: one 16384-byte piece per download and manifests within the value budget.
            Self::Files => json!({
                "maximumManifestBytes": file_sharing::profile::MAXIMUM_MANIFEST_BYTES,
                "maximumDownloadBytes": file_sharing::profile::MAXIMUM_DOWNLOAD_BYTES,
                "maximumFiles": file_sharing::profile::MAXIMUM_FILES,
                "maximumCatalogResults": file_sharing::profile::MAXIMUM_CATALOG_RESULTS,
            }),
            // Up to ten seconds per computation, 64 KiB of source and of result.
            Self::Computation => json!({
                "minimumExecutionMilliseconds": 1,
                "maximumExecutionMilliseconds": 10_000,
                "maximumSourceBytes": PROFILE_MAXIMUM_COMPUTATION_TEXT_BYTES,
                "maximumResultBytes": PROFILE_MAXIMUM_COMPUTATION_TEXT_BYTES,
                "runtimes": computation::runtime::installed()
                    .iter()
                    .map(|pair| json!({"language": pair.language, "languageVersion": pair.version}))
                    .collect::<Vec<_>>(),
            }),
        }
    }

    // Profile prices replacing the fixture's deliberately steep acceptance factors: one credit per 256 bytes moved and per 256
    // byte-hours held, so a full 16384-byte item kept for an hour costs about 128 credits rather than hundreds of millions.
    fn profile_pricing(self) -> Value {
        tracing::trace!("Reading a family's profile pricing");
        let per_byte = json!({"numerator": 1, "denominator": 256});
        let per_byte_second = json!({"numerator": 1, "denominator": 921_600});
        match self {
            Self::Messaging => json!({
                "payloadByteUsageFactor": per_byte, "payloadByteStorageDurationFactor": per_byte_second,
                "recoveryByteUsageFactor": per_byte, "renewalByteStorageDurationFactor": per_byte_second,
            }),
            Self::Hosted => json!({
                "contentByteUsageFactor": per_byte, "contentByteStorageDurationFactor": per_byte_second,
                "readByteUsageFactor": per_byte, "renewalByteStorageDurationFactor": per_byte_second,
            }),
            // Pages, feeds and Discovery have fixed whole-credit prices, already profile-sized in their fixtures; the
            // Computation fixture already charges one credit per second of execution with a minimum of one.
            Self::Pages | Self::Feeds | Self::Discovery | Self::Computation => json!({}),
            // One credit per MiB moved (and at least one per request): a 43 GB share costs about 41000 credits, within a
            // node's default issuance, while every request still pays something.
            Self::Files => json!({
                "manifestByteFactor": {"numerator": 1, "denominator": 1_048_576},
                "downloadByteFactor": {"numerator": 1, "denominator": 1_048_576},
            }),
        }
    }

    // Default finite capacity of a provider of this family.
    fn default_capacity(self) -> Vec<(&'static str, u64)> {
        tracing::trace!("Reading a family's default capacity");
        match self {
            Self::Messaging => vec![
                ("placements", 256),
                ("payloadBytes", 1_048_576),
                ("perSender", 64),
                ("perRecipient", 64),
            ],
            Self::Hosted => vec![
                ("placements", 512),
                ("contentBytes", 4_194_304),
                ("perPublisher", 128),
            ],
            Self::Pages => vec![],
            Self::Feeds => vec![("messages", 256)],
            Self::Discovery => vec![
                ("placements", 4096),
                ("bytes", 4_194_304),
                ("perRequester", 256),
                ("perSigner", 64),
                ("perKey", 16),
                ("records", 4096),
            ],
            Self::Files => vec![("shares", 64), ("bytes", 268_435_456)],
            // Two computations at once, one per requester, each worker limited to 256 MiB of address space.
            Self::Computation => vec![
                ("running", 2),
                ("perIdentity", 1),
                ("memoryBytes", 268_435_456),
            ],
        }
    }

    // Admission settings an operator may set beside the terms, with their defaults and largest values. Computation runs only
    // for requesters whose local trust, in millionths, is at least `minimumTrust`; it can be lowered to 1 but never to 0,
    // so an unknown identity is never admitted.
    fn settings(self) -> &'static [(&'static str, u64, u64)] {
        tracing::trace!("Listing a family's admission settings");
        match self {
            Self::Computation => &[("minimumTrust", 1, 1_000_000)],
            _ => &[],
        }
    }
}

/// Failure to accept a family section; names the member, never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionError {
    /// The section or one of its members has the wrong shape or an unknown name.
    Member(String),
    /// A value is out of range, or the terms are refused by the Board or by the family's term parser.
    Value(String),
}

/// One family's validated provider configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The family this section configures.
    pub family: Family,
    /// The operator's offering terms (`pricing`, `checkPrice` or `price`, `info`), defaults applied.
    terms: Map<String, Value>,
    /// Finite provider capacity by member name, defaults applied; every value is positive.
    capacity: Vec<(&'static str, u64)>,
    /// Admission settings by member name, defaults applied; every value is within its range.
    settings: Vec<(&'static str, u64)>,
}

impl Section {
    /// The configuration a present but empty section (`{}`) selects.
    pub fn defaults(family: Family) -> Self {
        tracing::trace!("Building the default family section");
        let fixture: Value = serde_json::from_str(family.fixture()).unwrap_or(Value::Null);
        let (term_names, _) = family.members();
        let mut terms = Map::new();
        for name in term_names {
            if let Some(value) = fixture.get(*name) {
                terms.insert((*name).to_string(), value.clone());
            }
        }
        if let (Some(Value::Object(info)), Value::Object(profile)) =
            (terms.get_mut("info"), family.profile_info())
        {
            info.extend(profile);
        }
        if let (Some(Value::Object(pricing)), Value::Object(profile)) =
            (terms.get_mut("pricing"), family.profile_pricing())
        {
            pricing.extend(profile);
        }
        Self {
            family,
            terms,
            capacity: family.default_capacity(),
            settings: family
                .settings()
                .iter()
                .map(|(name, default, _)| (*name, *default))
                .collect(),
        }
    }

    /// Parse one section: `null` installs nothing, an object replaces the defaults it names.
    /// # Errors
    /// `Member` for a non-object section, an unknown member or a malformed `info`; `Value` for a non-positive capacity or terms
    /// the Board or the family refuses (see [`Section::validate`]).
    pub fn parse(family: Family, value: &Value) -> Result<Option<Self>, SectionError> {
        tracing::trace!("Parsing a family section");
        let name = family.section();
        if value.is_null() {
            return Ok(None);
        }
        let members = value
            .as_object()
            .ok_or_else(|| SectionError::Member(name.into()))?;
        let (term_names, capacity_names) = family.members();
        let mut section = Self::defaults(family);
        for (member, given) in members {
            match member.as_str() {
                "capacity" => section.parse_capacity(given, capacity_names)?,
                "info" => {
                    let given = given
                        .as_object()
                        .ok_or_else(|| SectionError::Member(format!("{name}.info")))?;
                    if let Some(Value::Object(info)) = section.terms.get_mut("info") {
                        info.extend(given.clone());
                    }
                }
                other if term_names.contains(&other) => {
                    section.terms.insert(other.to_string(), given.clone());
                }
                other
                    if family
                        .settings()
                        .iter()
                        .any(|(known, _, _)| *known == other) =>
                {
                    section.parse_setting(other, given)?;
                }
                other => return Err(SectionError::Member(format!("{name}.{other}"))),
            }
        }
        section.validate()?;
        Ok(Some(section))
    }

    // Replace one admission setting; it must be an exact integer from 1 to the setting's largest value.
    fn parse_setting(&mut self, name: &str, value: &Value) -> Result<(), SectionError> {
        tracing::trace!("Parsing a family section's admission setting");
        let section = self.family.section();
        let refused = || SectionError::Value(format!("{section}.{name}"));
        let (known, _, maximum) = self
            .family
            .settings()
            .iter()
            .find(|(known, _, _)| *known == name)
            .ok_or_else(refused)?;
        let given = value
            .as_u64()
            .filter(|n| *n > 0 && n <= maximum)
            .ok_or_else(refused)?;
        if let Some(slot) = self.settings.iter_mut().find(|(n, _)| n == known) {
            slot.1 = given;
        }
        Ok(())
    }

    // Replace the supplied capacity members; each must be a positive exact integer.
    fn parse_capacity(&mut self, value: &Value, names: &[&str]) -> Result<(), SectionError> {
        tracing::trace!("Parsing a family section's capacity");
        let section = self.family.section();
        let members = value
            .as_object()
            .ok_or_else(|| SectionError::Member(format!("{section}.capacity")))?;
        for (member, given) in members {
            let slot = self
                .capacity
                .iter_mut()
                .find(|(known, _)| *known == member && names.contains(known))
                .ok_or_else(|| SectionError::Member(format!("{section}.capacity.{member}")))?;
            slot.1 = given
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| SectionError::Value(format!("{section}.capacity.{member}")))?;
        }
        Ok(())
    }

    /// Check the terms against the Board, the family's term parser and the finite profile, using a placeholder issuer.
    /// # Errors
    /// `Value` naming the section when any check refuses.
    pub fn validate(&self) -> Result<(), SectionError> {
        tracing::trace!("Validating a family section");
        let refused = || SectionError::Value(self.family.section().into());
        if self.capacity.iter().any(|(_, value)| *value == 0) {
            return Err(refused());
        }
        let placeholder = IdentityId([1; 32]);
        let offering = self.offering(placeholder).map_err(|_| refused())?;
        let within = |name: &str| {
            offering.source["info"]
                .get(name)
                .and_then(Value::as_u64)
                .is_some_and(|n| n > 0 && n <= PROFILE_MAXIMUM_CONTENT_BYTES)
        };
        let accepted = match self.family {
            Family::Messaging => {
                within("maximumPayloadBytes")
                    && messaging::terms::Terms::parse(&offering, placeholder).is_ok()
            }
            Family::Hosted => {
                within("maximumContentBytes")
                    && hosted_publications::terms::Terms::parse(&offering, placeholder).is_ok()
            }
            Family::Pages => {
                within("maximumResourceBytes")
                    && pages::service::terms::Terms::parse(&offering).is_ok()
            }
            Family::Feeds => public_feeds::terms::Terms::parse(&offering).is_ok(),
            Family::Discovery => discovery::terms::Terms::parse(&offering, placeholder)
                .is_ok_and(|t| t.maximum_index_bytes <= PROFILE_MAXIMUM_INDEX_BYTES),
            Family::Files => {
                file_sharing::terms::Terms::parse(&offering, placeholder).is_ok_and(|t| {
                    t.maximum_manifest_bytes <= file_sharing::profile::MAXIMUM_MANIFEST_BYTES
                        && t.maximum_download_bytes <= file_sharing::profile::MAXIMUM_DOWNLOAD_BYTES
                        && t.maximum_files <= file_sharing::profile::MAXIMUM_FILES
                        && t.maximum_catalog_results
                            <= file_sharing::profile::MAXIMUM_CATALOG_RESULTS
                })
            }
            Family::Computation => {
                let installed = computation::runtime::installed();
                self.capacity("perIdentity") <= self.capacity("running")
                    && computation::terms::Terms::parse(&offering, placeholder).is_ok_and(|t| {
                        t.maximum_source_bytes <= PROFILE_MAXIMUM_COMPUTATION_TEXT_BYTES
                            && t.maximum_result_bytes <= PROFILE_MAXIMUM_COMPUTATION_TEXT_BYTES
                            && t.maximum_execution_ms <= PROFILE_MAXIMUM_EXECUTION_MS
                            // Pseudocode section 3: only runtimes this node can run are ever advertised.
                            && t.runtimes.iter().all(|pair| installed.contains(pair))
                    })
            }
        };
        accepted.then_some(()).ok_or_else(refused)
    }

    /// Every offering value this section publishes for `issuer`: the family's offering and, for File Sharing, its version
    /// 2 offering with the same terms (CR2SE section 23.1: each version is its own offering).
    pub fn offering_values(&self, issuer: IdentityId) -> Vec<Value> {
        tracing::trace!("Assembling every offering value of a family section");
        let mut values = vec![self.offering_value(issuer)];
        if self.family == Family::Files {
            let mut tree = self.offering_value(issuer);
            let pinned: Value = serde_json::from_str(include_str!(
                "../../../modules/file_sharing/fixtures/offering-v2.json"
            ))
            .unwrap_or(Value::Null);
            tree["id"] = FILES_TREE_OFFERING_ID.into();
            tree["serviceVersion"] = 2.into();
            tree["description"] = pinned["description"].clone();
            values.push(tree);
        }
        values
    }

    /// Every offering of this section parsed through the Board, in the order of [`Section::offering_values`].
    /// # Errors
    /// `Value` when the Board refuses one.
    pub fn offerings(&self, issuer: IdentityId) -> Result<Vec<Offering>, SectionError> {
        tracing::trace!("Parsing every offering of a family section");
        let refused = || SectionError::Value(self.family.section().into());
        let values = self.offering_values(issuer);
        let ids: Vec<String> = values
            .iter()
            .filter_map(|v| v["id"].as_str().map(str::to_string))
            .collect();
        let document = json!({"version": 1, "providedServices": values, "wantedServices": []});
        let mut parsed = Board::parse(document.to_string().as_bytes(), Default::default())
            .map_err(|_| refused())?
            .offerings;
        ids.iter()
            .map(|id| parsed.remove(id).ok_or_else(refused))
            .collect()
    }

    /// The complete offering value published for `issuer`: the pinned identifier, service, version, description and
    /// preconditions with this section's terms.
    pub fn offering_value(&self, issuer: IdentityId) -> Value {
        tracing::trace!("Assembling a family offering value");
        let mut value: Value = serde_json::from_str(self.family.fixture()).unwrap_or(Value::Null);
        if let Value::Object(object) = &mut value {
            object.extend(self.terms.clone());
            object.insert("id".into(), self.family.offering_id().into());
            object.insert(
                "creditIssuer".into(),
                crate::modules::identity::text::format(issuer).into(),
            );
        }
        value
    }

    /// The offering parsed through the Board, as a peer reading this node's Board would see it.
    /// # Errors
    /// `Value` when the Board refuses the assembled offering.
    pub fn offering(&self, issuer: IdentityId) -> Result<Offering, SectionError> {
        tracing::trace!("Parsing a family offering through the Board");
        let refused = || SectionError::Value(self.family.section().into());
        let document = json!({
            "version": 1, "providedServices": [self.offering_value(issuer)], "wantedServices": []
        });
        Board::parse(document.to_string().as_bytes(), Default::default())
            .map_err(|_| refused())?
            .offerings
            .remove(self.family.offering_id())
            .ok_or_else(refused)
    }

    /// One capacity value by member name; `None` for a name this family does not have.
    pub fn capacity(&self, name: &str) -> Option<u64> {
        tracing::trace!("Reading a family capacity value");
        self.capacity
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| *value)
    }

    /// One admission setting by member name; `None` for a name this family does not have.
    pub fn setting(&self, name: &str) -> Option<u64> {
        tracing::trace!("Reading a family admission setting");
        self.settings
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| *value)
    }

    /// The section as an operator document that parses back to the same configuration.
    pub fn to_json(&self) -> Value {
        tracing::trace!("Serializing a family section");
        let mut object = self.terms.clone();
        for (name, value) in &self.settings {
            object.insert((*name).to_string(), (*value).into());
        }
        if !self.capacity.is_empty() {
            let capacity: Map<String, Value> = self
                .capacity
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).into()))
                .collect();
            object.insert("capacity".into(), Value::Object(capacity));
        }
        Value::Object(object)
    }
}

/// The optional families a node provides; each is present only when its section is configured.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Families {
    sections: Vec<Section>,
}

impl Families {
    /// Read one family section from `node.json`, replacing any earlier one for the same family.
    /// # Errors
    /// As [`Section::parse`].
    pub fn set(&mut self, family: Family, value: &Value) -> Result<(), SectionError> {
        tracing::trace!("Setting a family section");
        self.sections.retain(|section| section.family != family);
        if let Some(section) = Section::parse(family, value)? {
            self.sections.push(section);
            self.sections.sort_by_key(|section| section.family);
        }
        Ok(())
    }

    /// The section of `family`, when configured.
    pub fn get(&self, family: Family) -> Option<&Section> {
        tracing::trace!("Reading a configured family section");
        self.sections
            .iter()
            .find(|section| section.family == family)
    }

    /// Every configured section in [`Family::ALL`] order.
    pub fn iter(&self) -> impl Iterator<Item = &Section> {
        tracing::trace!("Listing configured family sections");
        self.sections.iter()
    }

    /// The section members of a `node.json` document, `null` for unconfigured families.
    pub fn to_json(&self) -> Vec<(&'static str, Value)> {
        tracing::trace!("Serializing every family section");
        Family::ALL
            .iter()
            .map(|family| {
                (
                    family.section(),
                    self.get(*family).map_or(Value::Null, Section::to_json),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // An empty section installs every family with profile-sized terms that the Board and the family parsers accept.
    #[test]
    fn empty_sections_select_valid_profile_defaults() {
        for family in Family::ALL {
            let section = Section::parse(family, &json!({})).unwrap().unwrap();
            assert_eq!(section, Section::defaults(family));
            let offering = section.offering(IdentityId([7; 32])).unwrap();
            assert_eq!(offering.id, family.offering_id());
        }
        let hosted = Section::defaults(Family::Hosted);
        assert_eq!(hosted.capacity("perPublisher"), Some(128));
        assert_eq!(hosted.capacity("perSender"), None);
        // Profile prices: a full item held for an hour costs about 128 credits at the default terms.
        let messaging = messaging::terms::Terms::parse(
            &Section::defaults(Family::Messaging)
                .offering(IdentityId([7; 32]))
                .unwrap(),
            IdentityId([7; 32]),
        )
        .unwrap();
        let price = messaging::pricing::store(
            16384,
            3600,
            messaging.payload_usage,
            messaging.payload_storage,
            messaging.minimum_price,
        )
        .unwrap();
        assert!((100..=200).contains(&price), "{price}");
    }

    // A null section installs nothing, and a section round-trips through its operator document.
    #[test]
    fn null_installs_nothing_and_sections_round_trip() {
        assert_eq!(Section::parse(Family::Feeds, &Value::Null).unwrap(), None);
        let given = json!({"checkPrice": 5, "info": {"maximumDiscoverResults": 8}, "capacity": {"perSender": 3}});
        let section = Section::parse(Family::Messaging, &given).unwrap().unwrap();
        assert_eq!(section.capacity("perSender"), Some(3));
        let offering = section.offering(IdentityId([2; 32])).unwrap();
        assert_eq!(offering.source["info"]["maximumDiscoverResults"], 8);
        // The profile's payload bound survives a partial info override.
        assert_eq!(
            offering.source["info"]["maximumPayloadBytes"],
            PROFILE_MAXIMUM_CONTENT_BYTES
        );
        let again = Section::parse(Family::Messaging, &section.to_json())
            .unwrap()
            .unwrap();
        assert_eq!(again, section);
    }

    // Unknown members, wrong shapes, zero capacity, sizes above the profile and terms a family refuses are rejected by name.
    #[test]
    fn invalid_sections_are_refused_without_echoing_values() {
        let cases = [
            (Family::Messaging, json!([])),
            (Family::Messaging, json!({"typo": 1})),
            (Family::Messaging, json!({"info": 3})),
            (Family::Messaging, json!({"capacity": {"perSender": 0}})),
            (Family::Messaging, json!({"capacity": {"contentBytes": 1}})),
            (
                Family::Messaging,
                json!({"info": {"maximumPayloadBytes": PROFILE_MAXIMUM_CONTENT_BYTES + 1}}),
            ),
            (Family::Hosted, json!({"info": {"maximumContentBytes": 0}})),
            (Family::Hosted, json!({"checkPrice": 0})),
            (Family::Pages, json!({"checkPrice": 1})),
            (
                Family::Pages,
                json!({"info": {"maximumResourceBytes": PROFILE_MAXIMUM_CONTENT_BYTES + 1}}),
            ),
            (
                Family::Feeds,
                json!({"pricing": {"model": "other", "readPrice": 3}}),
            ),
            (Family::Feeds, json!({"info": {"maximumResults": 1000}})),
            (Family::Feeds, json!({"capacity": {"messages": "many"}})),
        ];
        for (family, value) in cases {
            let error = Section::parse(family, &value).unwrap_err();
            let text = format!("{error:?}");
            assert!(text.contains(family.section()), "{text}");
            assert!(!text.contains("1000") && !text.contains("many"), "{text}");
        }
    }

    // Families keep one section each, in the fixed order, and serialize unconfigured families as null.
    #[test]
    fn families_hold_one_section_each_in_order() {
        let mut families = Families::default();
        families.set(Family::Feeds, &json!({})).unwrap();
        families.set(Family::Messaging, &json!({})).unwrap();
        families
            .set(Family::Messaging, &json!({"checkPrice": 4}))
            .unwrap();
        let order: Vec<Family> = families.iter().map(|s| s.family).collect();
        assert_eq!(order, vec![Family::Messaging, Family::Feeds]);
        families.set(Family::Feeds, &Value::Null).unwrap();
        assert!(families.get(Family::Feeds).is_none());
        let json = families.to_json();
        assert_eq!(json.len(), 7);
        assert!(
            json.iter()
                .any(|(name, v)| *name == "computation" && v.is_null())
        );
        assert!(json.iter().any(|(name, v)| *name == "pages" && v.is_null()));
        assert!(
            json.iter()
                .any(|(name, v)| *name == "discovery" && v.is_null())
        );
    }

    // An empty Computation section selects ten seconds, 64 KiB texts, two running computations (one per requester) and a
    // minimum trust of 1; `minimumTrust` round-trips, while 0, a value above one million, more per identity than overall,
    // a longer limit or text than the profile carries and a runtime this node does not have are refused.
    #[test]
    fn computation_sections_stay_within_the_profile() {
        let section = Section::parse(Family::Computation, &json!({}))
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                section.capacity("running"),
                section.capacity("perIdentity"),
                section.setting("minimumTrust")
            ),
            (Some(2), Some(1), Some(1))
        );
        let terms = computation::terms::Terms::parse(
            &section.offering(IdentityId([1; 32])).unwrap(),
            IdentityId([1; 32]),
        )
        .unwrap();
        assert_eq!(
            (
                terms.maximum_execution_ms,
                terms.maximum_source_bytes,
                terms.maximum_result_bytes
            ),
            (10_000, 65_536, 65_536)
        );
        assert_eq!(terms.runtimes, computation::runtime::installed());
        let trusted = Section::parse(Family::Computation, &json!({"minimumTrust": 500_000}))
            .unwrap()
            .unwrap();
        assert_eq!(trusted.setting("minimumTrust"), Some(500_000));
        assert_eq!(trusted.to_json()["minimumTrust"], 500_000);
        assert_eq!(
            Section::parse(Family::Computation, &trusted.to_json()).unwrap(),
            Some(trusted)
        );
        assert_eq!(
            Section::defaults(Family::Files).setting("minimumTrust"),
            None
        );
        for refused in [
            json!({"minimumTrust": 0}),
            json!({"minimumTrust": 1_000_001}),
            json!({"minimumTrust": "1"}),
            json!({"capacity": {"perIdentity": 3}}),
            json!({"info": {"maximumExecutionMilliseconds": 60_001}}),
            json!({"info": {"maximumSourceBytes": 65_537}}),
            json!({"info": {"maximumResultBytes": 65_537}}),
            json!({"info": {"runtimes": [{"language": "python", "languageVersion": "3.12"}]}}),
        ] {
            assert!(
                matches!(
                    Section::parse(Family::Computation, &refused),
                    Err(SectionError::Value(_))
                ),
                "{refused}"
            );
        }
        assert!(Section::parse(Family::Files, &json!({"minimumTrust": 1})).is_err());
    }

    // An empty Discovery section selects the profile limits; a batch larger than the finite value budget, an unknown
    // capacity member and a zero capacity are refused.
    #[test]
    fn discovery_sections_stay_within_the_profile() {
        let section = Section::parse(Family::Discovery, &json!({}))
            .unwrap()
            .unwrap();
        assert_eq!(section.capacity("perSigner"), Some(64));
        let offering = section.offering(IdentityId([1; 32])).unwrap();
        assert_eq!(
            offering.source["info"]["maximumIndexBytes"],
            PROFILE_MAXIMUM_INDEX_BYTES
        );
        let too_large = json!({"info": {"maximumIndexBytes": PROFILE_MAXIMUM_INDEX_BYTES + 1}});
        assert!(matches!(
            Section::parse(Family::Discovery, &too_large),
            Err(SectionError::Value(_))
        ));
        assert!(matches!(
            Section::parse(Family::Discovery, &json!({"capacity": {"shelves": 1}})),
            Err(SectionError::Member(_))
        ));
        assert!(matches!(
            Section::parse(Family::Discovery, &json!({"capacity": {"perKey": 0}})),
            Err(SectionError::Value(_))
        ));
        let priced = json!({"pricing": {"model": "cr2se.discovery.v1", "indexBasePrice": 3, "indexRecordPrice": 1,
            "resolveIdentityPrice": 1, "locateSharePrice": 1, "findTrustPrice": 1, "listIdentitiesPrice": 2,
            "listTrustPrice": 2}});
        assert!(Section::parse(Family::Discovery, &priced).is_ok());
    }

    // An empty files section selects the finite profile; larger piece downloads or manifests than the value budget allows
    // and unknown or zero capacities are refused.
    #[test]
    fn file_sections_stay_within_the_profile() {
        let section = Section::parse(Family::Files, &json!({})).unwrap().unwrap();
        assert_eq!(section.capacity("shares"), Some(64));
        let offering = section.offering(IdentityId([1; 32])).unwrap();
        assert_eq!(offering.source["info"]["maximumDownloadBytes"], 4_194_304);
        assert_eq!(offering.source["info"]["maximumManifestBytes"], 4_194_304);
        for too_large in [
            json!({"info": {"maximumDownloadBytes": 4_194_305}}),
            json!({"info": {"maximumManifestBytes": 4_194_305}}),
            json!({"info": {"maximumFiles": 16_385}}),
            json!({"info": {"maximumCatalogResults": 65}}),
        ] {
            assert!(matches!(
                Section::parse(Family::Files, &too_large),
                Err(SectionError::Value(_))
            ));
        }
        assert!(matches!(
            Section::parse(Family::Files, &json!({"capacity": {"disks": 1}})),
            Err(SectionError::Member(_))
        ));
        assert!(matches!(
            Section::parse(Family::Files, &json!({"capacity": {"bytes": 0}})),
            Err(SectionError::Value(_))
        ));
    }
}
