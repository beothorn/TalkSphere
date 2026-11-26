//! The hosted publication provider engine: validation, pricing and the durable commit of each operation.
//!
//! Callers: the participant and Services adapter (plan step 12), and tests. Every operation is split in two so the Services coordinator
//! can quote before work and apply once afterwards: an `assess_*` step checks every rule and computes the exact price without changing
//! anything, and a `commit_*` step applies the effect durably at a decision time. The one-shot methods call both. A failure before the
//! commit changes nothing and is uncharged. The authenticated requester is always supplied by the caller, never read from a request.
use super::{
    envelope,
    error::Error,
    ids::{PlacementId, PublicationId},
    metadata::{Metadata, Publication, Visibility},
    operation::{
        GetOutput, GetRequest, ListEntry, ListOutput, ListRequest, StoreOutput, StoreRequest,
    },
    placement::{Placement, Record, State},
    store::Store,
    terms::Terms,
    verify::{Bounds, check_metadata, verify},
};
use crate::modules::{
    identity::api::IdentityId,
    messaging::ports::{Clock, Entropy, NoRelease, PendingLimits, ReleaseIssuer, ReleasePolicy},
};
use std::sync::Arc;

mod publisher;
pub use publisher::{RemovalQuote, RemovePlan, RenewPlan};

/// A store that passed every check and is priced, ready to be committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorePlan {
    /// The authenticated publisher.
    pub publisher: IdentityId,
    /// The verified publication.
    pub publication: Publication,
    /// The agreed initial retention in seconds.
    pub retention_seconds: u64,
    /// The exact store price.
    pub price: u64,
}

/// The provider engine over one placement store.
pub struct Provider {
    terms: Terms,
    store: Arc<Store>,
    clock: Arc<dyn Clock>,
    entropy: Arc<dyn Entropy>,
    limits: Arc<dyn PendingLimits>,
    release: Arc<dyn ReleasePolicy>,
    issuer: Option<Arc<dyn ReleaseIssuer>>,
    // Serializes the one-shot mutating methods so assess-then-commit is atomic for them; the Services participant holds a per-placement
    // lock across the same two steps instead.
    serial: std::sync::Mutex<()>,
}

impl Provider {
    /// Build an engine from validated terms and its dependencies.
    /// `limits.per_sender` bounds the active placements of one publisher.
    pub fn new(
        terms: Terms,
        store: Arc<Store>,
        clock: Arc<dyn Clock>,
        entropy: Arc<dyn Entropy>,
        limits: Arc<dyn PendingLimits>,
    ) -> Self {
        tracing::trace!("Creating the hosted publication provider");
        Self {
            terms,
            store,
            clock,
            entropy,
            limits,
            release: Arc::new(NoRelease),
            issuer: None,
            serial: std::sync::Mutex::new(()),
        }
    }

    /// Use `policy` to choose early-release credits when removals are quoted; without it none are offered.
    pub fn with_release_policy(mut self, policy: Arc<dyn ReleasePolicy>) -> Self {
        tracing::trace!("Installing the release credit policy");
        self.release = policy;
        self
    }

    /// Install the issuer used when a removal that releases credits commits; without it such a removal is `Unsupported`.
    pub fn with_release_issuer(mut self, issuer: Arc<dyn ReleaseIssuer>) -> Self {
        tracing::trace!("Installing the release credit issuer");
        self.issuer = Some(issuer);
        self
    }

    /// The validated terms this provider enforces.
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// The current time from the injected clock.
    /// # Errors
    /// `Unavailable` without a trustworthy clock.
    pub fn now(&self) -> Result<u64, Error> {
        self.clock.now().map_err(Error::from)
    }

    /// The placement store, for composition and tests.
    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    /// Check a store request from the authenticated `publisher` and price it, changing nothing.
    ///
    /// The checks are the specification's: the signature rules of [`verify`] against the offering limits, the envelope structure of
    /// restricted content, retention within the offering, room in the finite tables and the publisher's active-placement quota. The
    /// duplicate and same-sequence rules are enforced atomically at commit.
    /// # Errors
    /// `Invalid` for a malformed or unverifiable publication or retention outside the offering; `Limit` when a table or quota is full or
    /// the price overflows; `Unavailable` without a trustworthy clock.
    pub fn assess_store(
        &self,
        publisher: IdentityId,
        request: &StoreRequest,
    ) -> Result<StorePlan, Error> {
        tracing::trace!("Assessing a hosted store request");
        let publication = &request.publication;
        let bounds = self.bounds();
        verify(publication, publisher, bounds)?;
        if publication.metadata.visibility == Visibility::Restricted {
            envelope::check_structure(&publication.content, publication.metadata.audience.len())?;
        }
        let price =
            self.assess_header(publisher, &publication.metadata, request.retention_seconds)?;
        Ok(StorePlan {
            publisher,
            publication: publication.clone(),
            retention_seconds: request.retention_seconds,
            price,
        })
    }

    /// Check a store from its header alone, before the content has arrived, and return its exact price. This is every rule that does not
    /// need the content or the signature: the header names the authenticated publisher, passes the metadata rules, a restricted size can hold
    /// its envelope, the retention is within the offering, there is room, and the publisher is under its quota. The full
    /// [`Provider::assess_store`] repeats these after the content is received.
    /// # Errors
    /// `Invalid` for a rule violation or retention outside the offering; `Limit` when a table or quota is full or the price overflows;
    /// `Unavailable` without a trustworthy clock.
    pub fn assess_header(
        &self,
        publisher: IdentityId,
        metadata: &Metadata,
        retention_seconds: u64,
    ) -> Result<u64, Error> {
        tracing::trace!("Assessing a hosted store header");
        let now = self.clock.now()?;
        let terms = &self.terms;
        if metadata.publisher_id != publisher {
            return Err(Error::Invalid);
        }
        check_metadata(metadata, self.bounds())?;
        if metadata.visibility == Visibility::Restricted
            && metadata.content_size < envelope::minimum_bytes(metadata.audience.len()) as u64
        {
            return Err(Error::Invalid);
        }
        if retention_seconds < terms.minimum_retention_seconds
            || retention_seconds > terms.maximum_retention_seconds
            || retention_seconds > terms.maximum_total_retention_seconds
            || now.checked_add(retention_seconds).is_none()
        {
            return Err(Error::Invalid);
        }
        if !self.store.has_room(metadata.content_size)
            || self.store.active_count(publisher, now) >= self.limits.per_sender(publisher)
        {
            return Err(Error::Limit);
        }
        terms.store_price(metadata.content_size, retention_seconds)
    }

    // The bounds the offering puts on every publication.
    fn bounds(&self) -> Bounds {
        Bounds {
            maximum_audience: usize::from(self.terms.maximum_audience),
            maximum_content_bytes: self.terms.maximum_content_bytes,
        }
    }

    /// The content size of the publication `get` would return to `reader`, when it is readable now. Used to state the exact get price
    /// before the work, and concealed like `get` itself: an unreadable publication gives `NotAvailable`.
    /// # Errors
    /// `NotAvailable` for an unknown, expired, removed or unauthorized publication; `Unavailable` without a clock.
    pub fn readable_content_size(
        &self,
        reader: IdentityId,
        publisher: IdentityId,
        publication: PublicationId,
    ) -> Result<u64, Error> {
        tracing::trace!("Finding the size of a readable publication");
        let now = self.clock.now()?;
        self.store
            .active_publication(publisher, publication, now)
            .filter(|record| may_read(record, reader))
            .map(|record| record.metadata.content_size)
            .ok_or(Error::NotAvailable)
    }

    /// Commit an assessed store durably under `placement_id` at the decision time `at`, then report it. Repeating the exact commit (same
    /// placement ID and publication) returns the recorded output, so a crash between applying and reporting is repaired by committing
    /// again with the original time.
    /// # Errors
    /// `Conflict` for a duplicate publication or a sequence already used by another publication of this publisher and kind; `Limit` for a
    /// full table; `Storage` when the write fails (nothing is recorded).
    pub fn commit_store(
        &self,
        plan: &StorePlan,
        placement_id: PlacementId,
        at: u64,
    ) -> Result<StoreOutput, Error> {
        tracing::trace!("Committing a hosted store");
        let metadata = &plan.publication.metadata;
        if let Some(existing) = self.store.record(placement_id) {
            let same = existing.metadata == *metadata
                && existing.publisher_signature == plan.publication.publisher_signature;
            return if same {
                Ok(output_of(&existing))
            } else {
                Err(Error::Conflict)
            };
        }
        let expires_at = at
            .checked_add(plan.retention_seconds)
            .ok_or(Error::Invalid)?;
        let record = Record {
            id: placement_id,
            metadata: metadata.clone(),
            publisher_public_key: plan.publication.publisher_public_key,
            publisher_signature: plan.publication.publisher_signature,
            accepted_at: at,
            expires_at,
            state: State::Pending,
            payments: plan.price,
            removal: None,
        };
        self.store.insert(
            &Placement {
                record: record.clone(),
                content: plan.publication.content.clone(),
            },
            at,
        )?;
        Ok(output_of(&record))
    }

    /// Check, price and commit a store in one step with a fresh placement ID at the current time; returns the output and the price. The
    /// check and the commit are serialized against other one-shot mutations of this provider.
    /// # Errors
    /// As [`Provider::assess_store`] and [`Provider::commit_store`], plus `Unavailable` without entropy.
    pub fn store_publication(
        &self,
        publisher: IdentityId,
        request: &StoreRequest,
    ) -> Result<(StoreOutput, u64), Error> {
        tracing::trace!("Storing a publication");
        let _serial = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        let plan = self.assess_store(publisher, request)?;
        let at = self.clock.now()?;
        let output = self.commit_store(&plan, self.new_placement_id()?, at)?;
        Ok((output, plan.price))
    }

    /// List one publisher's readable publications of one kind, newest first, and the exact list price.
    ///
    /// A reader may read every public publication and the restricted ones that name it in the audience, or that it published itself.
    /// Publications the reader may not read are omitted without any difference in the shape of the result, `more` or the price, so an
    /// unauthorized reader learns nothing about their existence. An empty page is a successful, charged list.
    /// # Errors
    /// `Invalid` for a resource kind or a limit outside `1 ..= maximumListResults`; `Unavailable` without a clock.
    pub fn list(
        &self,
        reader: IdentityId,
        request: &ListRequest,
    ) -> Result<(ListOutput, u64), Error> {
        tracing::trace!("Listing hosted publications");
        let now = self.clock.now()?;
        if !request.kind.is_listed()
            || request.limit == 0
            || request.limit > self.terms.maximum_list_results
        {
            return Err(Error::Invalid);
        }
        let limit = request.limit as usize;
        let mut readable = self
            .store
            .active_of_kind(request.publisher_id, request.kind, now)
            .into_iter()
            .filter(|record| may_read(record, reader))
            // Strictly after the cursor in the descending order means a smaller `(sequence, publicationId)`.
            .filter(|record| {
                request.before.is_none_or(|cursor| {
                    (record.metadata.sequence, record.metadata.publication_id) < cursor
                })
            });
        let entries: Vec<ListEntry> = readable
            .by_ref()
            .take(limit)
            .map(|r| entry_of(&r))
            .collect();
        let more = readable.next().is_some();
        Ok((
            ListOutput {
                publisher_id: request.publisher_id,
                entries,
                more,
            },
            self.terms.list_price,
        ))
    }

    /// Return one complete readable publication and the exact get price: `max(minimum, ceil(contentSize * R))`.
    ///
    /// The publication must be an active placement of the intended publisher that the reader may read. Unknown, expired, removed and
    /// unauthorized publications are indistinguishable (`NotAvailable`). The reader verifies the returned bytes itself; repeating a get is
    /// a new invocation and charge because it changes no state.
    /// # Errors
    /// `Invalid` for a zero `maximum_bytes` or one above the offering; `NotAvailable` as above; `Limit` when the content is larger than the
    /// reader's `maximum_bytes`; `Storage` when the stored bytes cannot be returned completely; `Unavailable` without a clock.
    pub fn get(&self, reader: IdentityId, request: &GetRequest) -> Result<(GetOutput, u64), Error> {
        tracing::trace!("Getting a hosted publication");
        let now = self.clock.now()?;
        if request.maximum_bytes == 0 || request.maximum_bytes > self.terms.maximum_content_bytes {
            return Err(Error::Invalid);
        }
        let record = self
            .store
            .active_publication(request.publisher_id, request.publication_id, now)
            .filter(|record| may_read(record, reader))
            .ok_or(Error::NotAvailable)?;
        if record.metadata.content_size > request.maximum_bytes {
            return Err(Error::Limit);
        }
        let price = self.terms.get_price(record.metadata.content_size)?;
        let placement = self.store.get(record.id)?.ok_or(Error::Storage)?;
        Ok((
            GetOutput {
                publication: placement.publication(),
            },
            price,
        ))
    }

    /// A fresh unpredictable placement identifier that no stored placement uses.
    /// # Errors
    /// `Unavailable` without entropy; never derived from a fallback.
    pub fn new_placement_id(&self) -> Result<PlacementId, Error> {
        tracing::trace!("Choosing a hosted placement identifier");
        loop {
            let mut bytes = [0u8; 32];
            self.entropy.fill(&mut bytes)?;
            let id = PlacementId(bytes);
            if self.store.record(id).is_none() {
                return Ok(id);
            }
        }
    }
}

// Whether `reader` may list or get the publication of a placement: public ones, the audience and the publisher itself.
fn may_read(record: &Record, reader: IdentityId) -> bool {
    let metadata = &record.metadata;
    metadata.visibility == Visibility::Public
        || metadata.publisher_id == reader
        || metadata
            .audience
            .binary_search_by(|id| id.0.cmp(&reader.0))
            .is_ok()
}

// The list entry of a recorded placement.
fn entry_of(record: &Record) -> ListEntry {
    let m = &record.metadata;
    ListEntry {
        placement_id: record.id,
        publication_id: m.publication_id,
        kind: m.kind,
        sequence: m.sequence,
        published_at: m.published_at,
        visibility: m.visibility,
        content_size: m.content_size,
        content_hash: m.content_hash,
        accepted_at: record.accepted_at,
        expires_at: record.expires_at,
    }
}

// The store output of a recorded placement.
fn output_of(record: &Record) -> StoreOutput {
    StoreOutput {
        placement_id: record.id,
        publication_id: record.metadata.publication_id,
        accepted_at: record.accepted_at,
        expires_at: record.expires_at,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::{
        hosted_publications::{
            ids::PublicationId,
            metadata::{Kind, Visibility},
            signing::{Draft, sign_publication, tests::VectorPublisher},
            store::Limits,
            terms::tests::terms,
        },
        messaging::{
            ports::{FixedLimits, Signer},
            test_support::{FixedClock, SequenceEntropy},
        },
    };

    /// A provider over a volatile store, its clock and the vector publisher, shared by the operation tests.
    pub(crate) struct Harness {
        pub(crate) provider: Provider,
        pub(crate) clock: Arc<FixedClock>,
        pub(crate) publisher: VectorPublisher,
    }

    /// The acceptance harness: provider terms of the HP cases, time 1000 and the vector publisher.
    pub(crate) fn harness() -> Harness {
        let clock = Arc::new(FixedClock::at(1000));
        let store = Arc::new(Store::volatile(Limits {
            placements: 16,
            content_bytes: 1000,
        }));
        let provider = Provider::new(
            terms(),
            store,
            clock.clone(),
            Arc::new(SequenceEntropy::new(100)),
            Arc::new(FixedLimits::default()),
        );
        Harness {
            provider,
            clock,
            publisher: VectorPublisher::new(),
        }
    }

    /// A signed public publication by `signer` with the given kind, sequence and content.
    pub(crate) fn public(
        signer: &dyn Signer,
        id: u8,
        kind: Kind,
        sequence: u64,
        content: &[u8],
    ) -> Publication {
        let draft = Draft {
            publication_id: PublicationId([id; 32]),
            kind,
            sequence,
            published_at: 900,
            visibility: Visibility::Public,
            audience: vec![],
        };
        sign_publication(signer, draft, content.to_vec()).unwrap()
    }

    /// A store request with retention `seconds`.
    pub(crate) fn request(publication: Publication, seconds: u64) -> StoreRequest {
        StoreRequest {
            publication,
            retention_seconds: seconds,
        }
    }

    // HP-02: storing `abc` for ten seconds at time 1000 creates a durable placement with a 32-byte ID, acceptance 1000, expiry 1010
    // and the price of 17 from the formula, and the placement holds exactly the signed bytes.
    #[test]
    fn a_store_creates_the_priced_durable_placement() {
        let h = harness();
        let publication = public(&h.publisher, 1, Kind::Resource, 0, b"abc");
        let (output, price) = h
            .provider
            .store_publication(h.publisher.identity(), &request(publication.clone(), 10))
            .unwrap();
        assert_eq!(
            (output.accepted_at, output.expires_at, price),
            (1000, 1010, 17)
        );
        assert_eq!(output.publication_id, PublicationId([1; 32]));
        let stored = h
            .provider
            .store()
            .get(output.placement_id)
            .unwrap()
            .unwrap();
        assert_eq!(stored.publication(), publication);
        assert_eq!(stored.record.payments, 17);
        // A second store of the same bytes is a duplicate publication, never silently a new placement.
        assert_eq!(
            h.provider
                .store_publication(h.publisher.identity(), &request(publication, 10))
                .err(),
            Some(Error::Conflict)
        );
    }

    // Repeating the exact commit with the original decision time returns the recorded output without a second placement (crash repair),
    // while the same placement ID for a different publication is a conflict.
    #[test]
    fn committing_again_is_idempotent() {
        let h = harness();
        let me = h.publisher.identity();
        let plan = h
            .provider
            .assess_store(
                me,
                &request(public(&h.publisher, 1, Kind::Page, 1, b"abc"), 10),
            )
            .unwrap();
        let id = h.provider.new_placement_id().unwrap();
        let first = h.provider.commit_store(&plan, id, 1000).unwrap();
        h.clock.advance(50);
        assert_eq!(h.provider.commit_store(&plan, id, 1000), Ok(first));
        assert_eq!(h.provider.store().records().len(), 1);
        let other = h
            .provider
            .assess_store(
                me,
                &request(public(&h.publisher, 2, Kind::Page, 2, b"abc"), 10),
            )
            .unwrap();
        assert_eq!(
            h.provider.commit_store(&other, id, 1050),
            Err(Error::Conflict)
        );
    }

    // HP-03: every rejection leaves no placement; retention bounds, price overflow limits and the unavailable clock are distinct.
    #[test]
    fn rejections_change_nothing() {
        let h = harness();
        let me = h.publisher.identity();
        let good = public(&h.publisher, 1, Kind::Page, 1, b"abc");
        let mut bad_sig = good.clone();
        bad_sig.publisher_signature.0[0] ^= 1;
        let mut bad_content = good.clone();
        bad_content.content[0] ^= 1;
        let mut wrong_size = good.clone();
        wrong_size.metadata.content_size = 4;
        let mut resource_sequence = public(&h.publisher, 2, Kind::Resource, 0, b"abc");
        resource_sequence.metadata.sequence = 1;
        let mut public_audience = good.clone();
        public_audience.metadata.audience = vec![IdentityId([9; 32])];
        let too_big = public(&h.publisher, 3, Kind::Resource, 0, &[1u8; 101]);
        let cases = [
            (bad_sig, 10),
            (bad_content, 10),
            (wrong_size, 10),
            (resource_sequence, 10),
            (public_audience, 10),
            (too_big, 10),
            (good.clone(), 0),
            (good.clone(), 101),
            (good.clone(), u64::MAX),
        ];
        for (publication, seconds) in cases {
            assert_eq!(
                h.provider
                    .store_publication(me, &request(publication, seconds))
                    .err(),
                Some(Error::Invalid)
            );
        }
        // Another authenticated caller cannot store the publisher's publication.
        assert_eq!(
            h.provider
                .store_publication(IdentityId([1; 32]), &request(good.clone(), 10))
                .err(),
            Some(Error::Invalid)
        );
        assert!(h.provider.store().records().is_empty());
        h.clock.fail();
        assert_eq!(
            h.provider.store_publication(me, &request(good, 10)).err(),
            Some(Error::Unavailable)
        );
    }

    // A restricted publication must carry an envelope whose entry count equals the audience; a plain value is refused.
    #[test]
    fn restricted_content_needs_a_matching_envelope() {
        let h = harness();
        let me = h.publisher.identity();
        let draft = |content: &[u8]| {
            let d = Draft {
                publication_id: PublicationId([4; 32]),
                kind: Kind::FeedPost,
                sequence: 1,
                published_at: 900,
                visibility: Visibility::Restricted,
                audience: vec![IdentityId([9; 32])],
            };
            sign_publication(&h.publisher, d, content.to_vec()).unwrap()
        };
        // The independent V3 envelope is 295 bytes, above this offering's 100-byte maximum, so use a bounded one.
        let key =
            x25519_dalek::PublicKey::from(&x25519_dalek::StaticSecret::from([4; 32])).to_bytes();
        let mut metadata = draft(b"x").metadata;
        metadata.content_size = 0;
        let sealed = envelope::seal(b"hi", &metadata, &[key], &SequenceEntropy::new(1)).unwrap();
        assert_eq!(
            sealed.len(),
            envelope::HEADER_BYTES + envelope::ENTRY_BYTES + 2 + 16
        );
        assert!(sealed.len() > 100);
        let wide = Terms {
            maximum_content_bytes: 200,
            ..terms()
        };
        let provider = Provider::new(
            wide,
            Arc::new(Store::volatile(Limits {
                placements: 4,
                content_bytes: 1000,
            })),
            h.clock.clone(),
            Arc::new(SequenceEntropy::new(7)),
            Arc::new(FixedLimits::default()),
        );
        assert_eq!(
            provider
                .store_publication(me, &request(draft(b"plain value"), 10))
                .err(),
            Some(Error::Invalid)
        );
        assert!(
            provider
                .store_publication(me, &request(draft(&sealed), 10))
                .is_ok()
        );
    }

    // Quotas and tables are finite: a publisher's active placements, the placement count and the content bytes each give `Limit`, and a
    // lapsed placement stops counting against the quota.
    #[test]
    fn quotas_and_tables_are_finite() {
        let h = harness();
        let me = h.publisher.identity();
        let quota = Provider::new(
            terms(),
            Arc::new(Store::volatile(Limits {
                placements: 4,
                content_bytes: 10,
            })),
            h.clock.clone(),
            Arc::new(SequenceEntropy::new(9)),
            Arc::new(FixedLimits {
                per_sender: 2,
                per_recipient: 2,
            }),
        );
        for n in 1..=2u8 {
            quota
                .store_publication(
                    me,
                    &request(public(&h.publisher, n, Kind::Resource, 0, b"abc"), 10),
                )
                .unwrap();
        }
        let third = request(public(&h.publisher, 3, Kind::Resource, 0, b"abc"), 10);
        assert_eq!(
            quota.store_publication(me, &third).err(),
            Some(Error::Limit)
        );
        h.clock.advance(10);
        assert!(quota.store_publication(me, &third).is_ok());
        let bytes = request(public(&h.publisher, 4, Kind::Resource, 0, &[2u8; 9]), 10);
        assert_eq!(
            quota.store_publication(me, &bytes).err(),
            Some(Error::Limit)
        );
    }

    // A failed durable write records nothing and reports `Storage`; an unavailable entropy source reports `Unavailable` and no ID is invented.
    #[test]
    fn dependency_failures_are_reported_and_record_nothing() {
        let h = harness();
        let me = h.publisher.identity();
        let publication = public(&h.publisher, 1, Kind::Page, 1, b"abc");
        h.provider.store().fail_writes(true);
        assert_eq!(
            h.provider
                .store_publication(me, &request(publication.clone(), 10))
                .err(),
            Some(Error::Storage)
        );
        h.provider.store().fail_writes(false);
        assert!(h.provider.store().records().is_empty());
        let silent = SequenceEntropy::new(1);
        silent.fail();
        let broken = Provider::new(
            terms(),
            h.provider.store().clone(),
            h.clock.clone(),
            Arc::new(silent),
            Arc::new(FixedLimits::default()),
        );
        assert_eq!(
            broken
                .store_publication(me, &request(publication, 10))
                .err(),
            Some(Error::Unavailable)
        );
        assert!(h.provider.store().records().is_empty());
    }

    // A request for one publisher's kind with an optional cursor.
    fn list_request(
        publisher: IdentityId,
        kind: Kind,
        before: Option<(u64, PublicationId)>,
        limit: u32,
    ) -> ListRequest {
        ListRequest {
            publisher_id: publisher,
            kind,
            before,
            limit,
        }
    }

    // HP-05: posts at sequences 7 (two publications), 5 are listed newest first with publication ID breaking the tie, in pages of two
    // that continue strictly after the cursor, each charged the list price, and invalid requests are refused.
    #[test]
    fn list_orders_pages_and_charges() {
        let h = harness();
        let me = h.publisher.identity();
        let reader = IdentityId([8; 32]);
        // HP-05 as accepted upstream: feed posts (9,idB), (7,idA) and (5,idC); a fourth post reusing sequence 7 is a conflict.
        for (id, sequence) in [(2u8, 9u64), (1, 7), (3, 5)] {
            h.provider
                .store_publication(
                    me,
                    &request(
                        public(&h.publisher, id, Kind::FeedPost, sequence, b"hi"),
                        10,
                    ),
                )
                .unwrap();
        }
        assert_eq!(
            h.provider
                .store_publication(
                    me,
                    &request(public(&h.publisher, 4, Kind::FeedPost, 7, b"hi"), 10),
                )
                .err(),
            Some(Error::Conflict)
        );
        h.provider
            .store_publication(
                me,
                &request(public(&h.publisher, 9, Kind::Page, 1, b"page"), 10),
            )
            .unwrap();
        let (first, price) = h
            .provider
            .list(reader, &list_request(me, Kind::FeedPost, None, 2))
            .unwrap();
        assert_eq!(price, 1);
        assert_eq!(
            first.entries.iter().map(|e| e.sequence).collect::<Vec<_>>(),
            vec![9, 7]
        );
        assert!(first.more);
        let last = first.entries.last().unwrap();
        let cursor = (last.sequence, last.publication_id);
        let (second, _) = h
            .provider
            .list(reader, &list_request(me, Kind::FeedPost, Some(cursor), 2))
            .unwrap();
        assert_eq!(
            second
                .entries
                .iter()
                .map(|e| e.sequence)
                .collect::<Vec<_>>(),
            vec![5]
        );
        assert!(!second.more);
        // Pages list only the asked kind and publisher; the entry mirrors the placement.
        let (pages, _) = h
            .provider
            .list(reader, &list_request(me, Kind::Page, None, 2))
            .unwrap();
        assert_eq!(pages.entries.len(), 1);
        assert_eq!(
            (
                pages.entries[0].accepted_at,
                pages.entries[0].expires_at,
                pages.entries[0].content_size
            ),
            (1000, 1010, 4)
        );
        // An empty page is a successful charged list, and expired placements are not listed.
        let (none, price) = h
            .provider
            .list(
                reader,
                &list_request(IdentityId([1; 32]), Kind::Page, None, 1),
            )
            .unwrap();
        assert_eq!((none.entries.len(), none.more, price), (0, false, 1));
        h.clock.advance(10);
        assert!(
            h.provider
                .list(reader, &list_request(me, Kind::FeedPost, None, 2))
                .unwrap()
                .0
                .entries
                .is_empty()
        );
        for (kind, limit) in [(Kind::Resource, 1), (Kind::Page, 0), (Kind::Page, 3)] {
            assert_eq!(
                h.provider
                    .list(reader, &list_request(me, kind, None, limit))
                    .err(),
                Some(Error::Invalid)
            );
        }
        h.clock.fail();
        assert_eq!(
            h.provider
                .list(reader, &list_request(me, Kind::Page, None, 1))
                .err(),
            Some(Error::Unavailable)
        );
    }

    // HP-04: restricted publications are listed only for their audience and the publisher; everyone else sees an empty page with the same
    // shape, flag and price as an empty publisher, and a hidden item never affects `more` or the position of public items.
    #[test]
    fn restricted_items_are_hidden_without_a_trace() {
        let h = harness();
        let me = h.publisher.identity();
        let (reader, stranger) = (IdentityId([8; 32]), IdentityId([9; 32]));
        let key =
            x25519_dalek::PublicKey::from(&x25519_dalek::StaticSecret::from([4; 32])).to_bytes();
        let draft = |id: u8,
                     sequence: u64,
                     visibility: Visibility,
                     audience: Vec<IdentityId>,
                     content: Vec<u8>| {
            let d = Draft {
                publication_id: PublicationId([id; 32]),
                kind: Kind::FeedPost,
                sequence,
                published_at: 900,
                visibility,
                audience,
            };
            sign_publication(&h.publisher, d, content).unwrap()
        };
        let mut metadata = public(&h.publisher, 5, Kind::FeedPost, 9, b"x").metadata;
        metadata.visibility = Visibility::Restricted;
        let sealed = envelope::seal(b"hi", &metadata, &[key], &SequenceEntropy::new(1)).unwrap();
        // The seal is a bounded 100+ byte envelope, so use a wider offering for this scenario.
        let wide = Terms {
            maximum_content_bytes: 200,
            ..terms()
        };
        let provider = Provider::new(
            wide,
            Arc::new(Store::volatile(Limits {
                placements: 8,
                content_bytes: 1000,
            })),
            h.clock.clone(),
            Arc::new(SequenceEntropy::new(7)),
            Arc::new(FixedLimits::default()),
        );
        let restricted = draft(5, 9, Visibility::Restricted, vec![reader], sealed);
        provider
            .store_publication(me, &request(restricted, 10))
            .unwrap();
        provider
            .store_publication(
                me,
                &request(
                    draft(6, 4, Visibility::Public, vec![], b"open".to_vec()),
                    10,
                ),
            )
            .unwrap();
        let ask = |who| {
            provider
                .list(who, &list_request(me, Kind::FeedPost, None, 1))
                .unwrap()
        };
        // The audience member and the publisher see the restricted item first.
        assert_eq!(ask(reader).0.entries[0].visibility, Visibility::Restricted);
        assert_eq!(ask(me).0.entries[0].sequence, 9);
        // A stranger sees only the public post, with `more` false, exactly as if the hidden one did not exist.
        let (seen, price) = ask(stranger);
        assert_eq!(
            (
                seen.entries.len(),
                seen.entries[0].sequence,
                seen.more,
                price
            ),
            (1, 4, false, 1)
        );
        let (empty_for_stranger, _) = provider
            .list(
                stranger,
                &list_request(IdentityId([3; 32]), Kind::FeedPost, None, 1),
            )
            .unwrap();
        assert_eq!(
            (empty_for_stranger.entries.len(), empty_for_stranger.more),
            (0, false)
        );
    }

    // HP-02 and HP-06: a get returns exactly the signed bytes, which verify without trusting the host; the price is
    // max(1, ceil(size * 1/2)) and repeating the get charges again.
    #[test]
    fn get_returns_the_exact_signed_publication() {
        let h = harness();
        let me = h.publisher.identity();
        let reader = IdentityId([8; 32]);
        let publication = public(&h.publisher, 1, Kind::Resource, 0, b"abc");
        h.provider
            .store_publication(me, &request(publication.clone(), 10))
            .unwrap();
        let ask = GetRequest {
            publisher_id: me,
            publication_id: PublicationId([1; 32]),
            maximum_bytes: 3,
        };
        let (output, price) = h.provider.get(reader, &ask).unwrap();
        assert_eq!((output.publication.clone(), price), (publication, 2));
        assert_eq!(verify(&output.publication, me, Bounds::default()), Ok(()));
        assert_eq!(h.provider.get(reader, &ask).unwrap().1, 2);
        // A one-byte publication costs the minimum.
        h.provider
            .store_publication(
                me,
                &request(public(&h.publisher, 2, Kind::Resource, 0, b"x"), 10),
            )
            .unwrap();
        let one = GetRequest {
            publication_id: PublicationId([2; 32]),
            maximum_bytes: 1,
            ..ask
        };
        assert_eq!(h.provider.get(reader, &one).unwrap().1, 1);
    }

    // HP-06: a bound below the content size, a zero bound and a bound above the offering fail; unknown, wrong-publisher, expired and
    // removed publications are all the same concealed failure, as is a restricted one for a stranger.
    #[test]
    fn get_failures_are_bounded_and_concealed() {
        let h = harness();
        let me = h.publisher.identity();
        let reader = IdentityId([8; 32]);
        h.provider
            .store_publication(
                me,
                &request(public(&h.publisher, 1, Kind::Resource, 0, b"abc"), 10),
            )
            .unwrap();
        let ask = GetRequest {
            publisher_id: me,
            publication_id: PublicationId([1; 32]),
            maximum_bytes: 100,
        };
        assert_eq!(
            h.provider
                .get(
                    reader,
                    &GetRequest {
                        maximum_bytes: 2,
                        ..ask
                    }
                )
                .err(),
            Some(Error::Limit)
        );
        assert_eq!(
            h.provider
                .get(
                    reader,
                    &GetRequest {
                        maximum_bytes: 0,
                        ..ask
                    }
                )
                .err(),
            Some(Error::Invalid)
        );
        assert_eq!(
            h.provider
                .get(
                    reader,
                    &GetRequest {
                        maximum_bytes: 101,
                        ..ask
                    }
                )
                .err(),
            Some(Error::Invalid)
        );
        let unknown = GetRequest {
            publication_id: PublicationId([7; 32]),
            ..ask
        };
        let other_publisher = GetRequest {
            publisher_id: IdentityId([2; 32]),
            ..ask
        };
        assert_eq!(
            h.provider.get(reader, &unknown).err(),
            Some(Error::NotAvailable)
        );
        assert_eq!(
            h.provider.get(reader, &other_publisher).err(),
            Some(Error::NotAvailable)
        );
        h.clock.advance(10);
        assert_eq!(
            h.provider.get(reader, &ask).err(),
            Some(Error::NotAvailable)
        );
        h.clock.fail();
        assert_eq!(h.provider.get(reader, &ask).err(), Some(Error::Unavailable));
    }

    // HP-04: a restricted publication is returned to its audience and its publisher and is indistinguishable from an unknown one for
    // everyone else; a content file lost from the store is a storage failure, never a partial result.
    #[test]
    fn restricted_gets_and_lost_content() {
        let h = harness();
        let me = h.publisher.identity();
        let (reader, stranger) = (IdentityId([8; 32]), IdentityId([9; 32]));
        let key =
            x25519_dalek::PublicKey::from(&x25519_dalek::StaticSecret::from([4; 32])).to_bytes();
        let mut metadata = public(&h.publisher, 5, Kind::FeedPost, 9, b"x").metadata;
        metadata.visibility = Visibility::Restricted;
        let sealed = envelope::seal(b"hi", &metadata, &[key], &SequenceEntropy::new(1)).unwrap();
        let d = Draft {
            publication_id: PublicationId([5; 32]),
            kind: Kind::FeedPost,
            sequence: 9,
            published_at: 900,
            visibility: Visibility::Restricted,
            audience: vec![reader],
        };
        let restricted = sign_publication(&h.publisher, d, sealed).unwrap();
        let wide = Terms {
            maximum_content_bytes: 200,
            ..terms()
        };
        let provider = Provider::new(
            wide,
            Arc::new(Store::volatile(Limits {
                placements: 8,
                content_bytes: 1000,
            })),
            h.clock.clone(),
            Arc::new(SequenceEntropy::new(7)),
            Arc::new(FixedLimits::default()),
        );
        provider
            .store_publication(me, &request(restricted.clone(), 10))
            .unwrap();
        let ask = GetRequest {
            publisher_id: me,
            publication_id: PublicationId([5; 32]),
            maximum_bytes: 200,
        };
        assert_eq!(
            provider.get(reader, &ask).unwrap().0.publication,
            restricted
        );
        assert_eq!(provider.get(me, &ask).unwrap().0.publication, restricted);
        let missing = GetRequest {
            publication_id: PublicationId([6; 32]),
            ..ask
        };
        assert_eq!(
            provider.get(stranger, &ask).err(),
            provider.get(stranger, &missing).err()
        );
        assert_eq!(
            provider.get(stranger, &ask).err(),
            Some(Error::NotAvailable)
        );
        let id = provider.store().records()[0].id;
        provider.store().release_content(id).unwrap();
        assert_eq!(provider.get(reader, &ask).err(), Some(Error::Storage));
    }
}
