//! Reading a publisher's hosted feed from independent hosts under finite budgets (Hosted Publications section 12 and acceptance case HP-09).
//!
//! Callers: the reader application. A host is untrusted: it only lists and returns publications, and the reader decides everything. For each host the reader lists the
//! publisher's `feed-post` stream newest first, paging with the exclusive `(sequence, publicationId)` cursor of the last entry, fetches each listed post bounded by the size
//! the entry states, and accepts it only after [`open_post`] authenticates the publication signature, opens restricted content locally and checks the three HP-09 bindings.
//! A listing that breaks the order, repeats an entry or ignores the cursor is a misbehaving host and its whole read is refused. Entries the host omits, posts that fail a check
//! and restricted posts the reader cannot open are counted separately and never poison the other hosts. Every read is bounded by pages, entries and fetched bytes, so a host
//! cannot make the reader spend without limit. Reading several hosts deduplicates by publication ID and reports a sequence used by two different posts.
use super::{
    error::Error,
    hosted::{Opening, Post, open_post},
};
use crate::modules::{
    hosted_publications::{
        ids::PublicationId,
        metadata::{Kind, Publication},
        operation::{GetRequest, ListOutput, ListRequest},
    },
    identity::api::IdentityId,
};
use std::collections::{BTreeMap, BTreeSet};

/// One hosting provider as the reader sees it: a lister and a getter, both untrusted.
pub trait Host {
    /// One page of the host's listing for the request.
    /// # Errors
    /// Any failure to obtain the page; the read of this host stops with it.
    fn list(&self, request: ListRequest) -> Result<ListOutput, Error>;

    /// One complete publication, or `None` when the host omitted it, no longer has it or conceals it from this reader.
    /// # Errors
    /// Any failure other than an absent publication.
    fn get(&self, request: GetRequest) -> Result<Option<Publication>, Error>;
}

/// What one read may spend at one host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// Entries asked per list page, within the host's `maximumListResults`.
    pub page_size: u32,
    /// Most list pages requested.
    pub maximum_pages: usize,
    /// Most entries examined.
    pub maximum_entries: usize,
    /// Most publication content bytes fetched, summed over the sizes the entries state.
    pub maximum_fetch_bytes: u64,
}

/// What one host yielded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRead {
    /// The accepted posts in listing order, newest first by `(sequence, publicationId)`.
    pub posts: Vec<Post>,
    /// Entries whose publication the host did not supply.
    pub missing: usize,
    /// Publications supplied but refused by a check (signature, kind, binding, limit or a publication other than the listed one).
    pub rejected: usize,
    /// Restricted posts this reader cannot open.
    pub unreadable: usize,
    /// Entries skipped because fetching them would exceed the byte budget.
    pub skipped: usize,
    /// Whether the whole listing was examined; false when a budget ended the read first.
    pub complete: bool,
}

/// Read one host's feed-post stream for `publisher`.
/// # Errors
/// `Invalid` when the host's listing is for another publisher, has an entry of another kind, breaks the newest-first order, repeats an entry or ignores the cursor; any
/// error the host itself returns for a list or a get.
pub fn read_host(
    host: &dyn Host,
    publisher: IdentityId,
    opening: &Opening<'_>,
    budget: &Budget,
) -> Result<HostRead, Error> {
    tracing::trace!("Reading one host's hosted feed");
    let mut result = HostRead {
        posts: vec![],
        missing: 0,
        rejected: 0,
        unreadable: 0,
        skipped: 0,
        complete: false,
    };
    let mut before: Option<(u64, PublicationId)> = None;
    let (mut examined, mut fetched) = (0usize, 0u64);
    for _ in 0..budget.maximum_pages {
        let page = host.list(ListRequest {
            publisher_id: publisher,
            kind: Kind::FeedPost,
            before,
            limit: budget.page_size,
        })?;
        if page.publisher_id != publisher {
            return Err(Error::Invalid);
        }
        for entry in &page.entries {
            let key = (entry.sequence, entry.publication_id);
            // The listing must continue strictly after the cursor, which also forbids repeating an entry.
            if entry.kind != Kind::FeedPost || before.is_some_and(|b| key >= b) {
                return Err(Error::Invalid);
            }
            before = Some(key);
            if examined >= budget.maximum_entries {
                return Ok(result);
            }
            examined += 1;
            let size_ok = entry.content_size <= opening.bounds.maximum_content_bytes
                && fetched.saturating_add(entry.content_size) <= budget.maximum_fetch_bytes;
            if !size_ok {
                result.skipped += 1;
                continue;
            }
            fetched += entry.content_size;
            let got = host.get(GetRequest {
                publisher_id: publisher,
                publication_id: entry.publication_id,
                maximum_bytes: entry.content_size,
            })?;
            let Some(publication) = got else {
                result.missing += 1;
                continue;
            };
            if publication.metadata.publication_id != entry.publication_id {
                result.rejected += 1;
                continue;
            }
            match open_post(&publication, publisher, opening) {
                Ok(post) => result.posts.push(post),
                Err(Error::NotAvailable) => result.unreadable += 1,
                Err(_) => result.rejected += 1,
            }
        }
        if !page.more {
            result.complete = true;
            return Ok(result);
        }
        if page.entries.is_empty() {
            // A page that claims more but lists nothing can never make progress.
            return Err(Error::Invalid);
        }
    }
    Ok(result)
}

/// The posts of several hosts combined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostedFeed {
    /// Distinct accepted posts (the same publication from several hosts counts once), newest first by `(sequence, publicationId)`.
    pub posts: Vec<Post>,
    /// Sequences used by two different posts: the publisher (or a host) put two publications at one stream position.
    pub sequence_conflicts: Vec<u64>,
    /// Each host's own result, in the order given; a failing host carries its error and does not affect the others.
    pub hosts: Vec<Result<HostRead, Error>>,
}

/// Read every host independently and combine the accepted posts.
pub fn read_hosts(
    hosts: &[&dyn Host],
    publisher: IdentityId,
    opening: &Opening<'_>,
    budget: &Budget,
) -> HostedFeed {
    tracing::trace!("Reading a hosted feed from several hosts");
    let reads: Vec<Result<HostRead, Error>> = hosts
        .iter()
        .map(|host| read_host(*host, publisher, opening, budget))
        .collect();
    let mut by_id: BTreeMap<PublicationId, Post> = BTreeMap::new();
    for post in reads.iter().flatten().flat_map(|read| read.posts.iter()) {
        // Identical signed bytes from another host are the same post; a publication ID is bound to its content by its signature, so a second copy is that one.
        by_id
            .entry(post.publication_id)
            .or_insert_with(|| post.clone());
    }
    let mut posts: Vec<Post> = by_id.into_values().collect();
    posts.sort_by_key(|p| std::cmp::Reverse((p.sequence, p.publication_id)));
    let mut seen = BTreeSet::new();
    let mut sequence_conflicts = BTreeSet::new();
    for post in &posts {
        if !seen.insert(post.sequence) {
            sequence_conflicts.insert(post.sequence);
        }
    }
    HostedFeed {
        posts,
        sequence_conflicts: sequence_conflicts.into_iter().collect(),
        hosts: reads,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{
        hosted_publications::{
            ids::{ContentHash, PlacementId},
            metadata::Visibility,
            operation::ListEntry,
        },
        messaging::{ports::Signer, test_support::SequenceEntropy},
        public_feeds::{
            hosted::{
                Audience, build_post,
                tests::{draft, key_of, opening, secret_of},
            },
            message::tests::wide,
            signing::tests::VectorPublisher,
        },
    };
    use std::cell::{Cell, RefCell};

    // A host holding publications, listing only what the reader may see, with switches for the misbehaviors under test.
    struct Fake {
        held: Vec<Publication>,
        reader: Option<IdentityId>,
        omit_get: BTreeSet<PublicationId>,
        lists: Cell<usize>,
        gets: RefCell<Vec<u64>>,
        ignore_cursor: bool,
        wrong_publisher: bool,
        swap: Option<(PublicationId, Publication)>,
    }

    impl Fake {
        fn new(held: Vec<Publication>) -> Self {
            Self {
                held,
                reader: None,
                omit_get: BTreeSet::new(),
                lists: Cell::new(0),
                gets: RefCell::new(vec![]),
                ignore_cursor: false,
                wrong_publisher: false,
                swap: None,
            }
        }
        fn visible(&self, p: &Publication) -> bool {
            p.metadata.visibility == Visibility::Public
                || self
                    .reader
                    .is_some_and(|r| p.metadata.audience.contains(&r))
        }
    }

    impl Host for Fake {
        fn list(&self, request: ListRequest) -> Result<ListOutput, Error> {
            self.lists.set(self.lists.get() + 1);
            let mut entries: Vec<ListEntry> = self
                .held
                .iter()
                .filter(|p| self.visible(p))
                .map(|p| ListEntry {
                    placement_id: PlacementId([0; 32]),
                    publication_id: p.metadata.publication_id,
                    kind: p.metadata.kind,
                    sequence: p.metadata.sequence,
                    published_at: p.metadata.published_at,
                    visibility: p.metadata.visibility,
                    content_size: p.metadata.content_size,
                    content_hash: ContentHash(p.metadata.content_hash.0),
                    accepted_at: 0,
                    expires_at: u64::MAX,
                })
                .collect();
            entries.sort_by_key(|e| std::cmp::Reverse((e.sequence, e.publication_id)));
            if !self.ignore_cursor
                && let Some(before) = request.before
            {
                entries.retain(|e| (e.sequence, e.publication_id) < before);
            }
            let more = entries.len() > request.limit as usize;
            entries.truncate(request.limit as usize);
            Ok(ListOutput {
                publisher_id: if self.wrong_publisher {
                    IdentityId([1; 32])
                } else {
                    request.publisher_id
                },
                entries,
                more,
            })
        }

        fn get(&self, request: GetRequest) -> Result<Option<Publication>, Error> {
            self.gets.borrow_mut().push(request.maximum_bytes);
            if self.omit_get.contains(&request.publication_id) {
                return Ok(None);
            }
            if let Some((id, replacement)) = &self.swap
                && *id == request.publication_id
            {
                return Ok(Some(replacement.clone()));
            }
            Ok(self
                .held
                .iter()
                .find(|p| p.metadata.publication_id == request.publication_id && self.visible(p))
                .cloned())
        }
    }

    const BUDGET: Budget = Budget {
        page_size: 2,
        maximum_pages: 10,
        maximum_entries: 100,
        maximum_fetch_bytes: 1_000_000,
    };

    // Five public posts at sequences 1 to 5 and the publisher.
    fn posts(audience: impl Fn(u64) -> Audience) -> (VectorPublisher, Vec<Publication>) {
        let publisher = VectorPublisher::new();
        let entropy = SequenceEntropy::new(1);
        let held = (1..=5u64)
            .map(|n| {
                build_post(
                    &publisher,
                    draft(&format!("post {n}"), n, 1000 + n, audience(n)),
                    &wide(),
                    &entropy,
                )
                .unwrap()
            })
            .collect();
        (publisher, held)
    }

    fn bodies(read: &HostRead) -> Vec<String> {
        read.posts.iter().map(|p| p.content.body.clone()).collect()
    }

    // Host pagination follows the exclusive `(sequence, publicationId)` cursor across pages: three list calls of two entries return all five posts newest first.
    #[test]
    fn pages_follow_the_cursor() {
        let (publisher, held) = posts(|_| Audience::Public);
        let host = Fake::new(held);
        let read = read_host(&host, publisher.identity(), &opening(None), &BUDGET).unwrap();
        assert_eq!(
            bodies(&read),
            ["post 5", "post 4", "post 3", "post 2", "post 1"]
        );
        assert!(read.complete);
        assert_eq!(
            (read.missing, read.rejected, read.unreadable, read.skipped),
            (0, 0, 0, 0)
        );
        assert_eq!(host.lists.get(), 3);
        // The bound of each get is the size its entry stated.
        assert_eq!(host.gets.borrow().len(), 5);
    }

    // Two posts at one sequence on one host are ordered by publication ID descending and both are listed across a page boundary without repeats.
    #[test]
    fn equal_sequences_are_paged_by_publication_id() {
        let publisher = VectorPublisher::new();
        let entropy = SequenceEntropy::new(1);
        let held: Vec<Publication> = (0..4)
            .map(|n| {
                build_post(
                    &publisher,
                    draft(&format!("tie {n}"), 7, 50 + n, Audience::Public),
                    &wide(),
                    &entropy,
                )
                .unwrap()
            })
            .collect();
        let host = Fake::new(held.clone());
        let read = read_host(&host, publisher.identity(), &opening(None), &BUDGET).unwrap();
        let ids: Vec<_> = read.posts.iter().map(|p| p.publication_id).collect();
        let mut expected: Vec<_> = held.iter().map(|p| p.metadata.publication_id).collect();
        expected.sort();
        expected.reverse();
        assert_eq!(ids, expected);
    }

    // Unauthorized and authorized readers: a non-member sees only public posts, a member without the key lists them but cannot open them, and a member with the key reads all.
    #[test]
    fn restricted_posts_depend_on_membership_and_key() {
        let readers = vec![
            (IdentityId([1; 32]), key_of(1)),
            (IdentityId([2; 32]), key_of(2)),
        ];
        let (publisher, held) = posts(|n| {
            if n % 2 == 0 {
                Audience::Restricted(readers.clone())
            } else {
                Audience::Public
            }
        });
        let me = publisher.identity();
        let mut host = Fake::new(held);
        let outsider = read_host(&host, me, &opening(None), &BUDGET).unwrap();
        assert_eq!(bodies(&outsider), ["post 5", "post 3", "post 1"]);
        host.reader = Some(IdentityId([1; 32]));
        let keyless = read_host(&host, me, &opening(None), &BUDGET).unwrap();
        assert_eq!(
            (bodies(&keyless), keyless.unreadable),
            (
                vec!["post 5".to_string(), "post 3".into(), "post 1".into()],
                2
            )
        );
        let secret = secret_of(1);
        let member = read_host(&host, me, &opening(Some((&secret, key_of(1)))), &BUDGET).unwrap();
        assert_eq!(
            bodies(&member),
            ["post 5", "post 4", "post 3", "post 2", "post 1"]
        );
        assert_eq!(member.unreadable, 0);
    }

    // Omission and forgery: a listed post the host will not return is counted missing; a different publication, a post signed by someone else and a damaged signature are
    // rejected, and the remaining posts are still accepted.
    #[test]
    fn omitted_and_forged_posts_are_not_accepted() {
        let (publisher, held) = posts(|_| Audience::Public);
        let mut host = Fake::new(held.clone());
        host.omit_get.insert(held[1].metadata.publication_id);
        let mut forged = held[2].clone();
        forged.publisher_signature.0[0] ^= 1;
        host.swap = Some((held[2].metadata.publication_id, forged));
        let read = read_host(&host, publisher.identity(), &opening(None), &BUDGET).unwrap();
        assert_eq!((read.missing, read.rejected), (1, 1));
        assert_eq!(bodies(&read), ["post 5", "post 4", "post 1"]);
        // A host that answers a get with another listed publication is refused, not trusted.
        let mut host = Fake::new(held.clone());
        host.swap = Some((held[0].metadata.publication_id, held[3].clone()));
        let read = read_host(&host, publisher.identity(), &opening(None), &BUDGET).unwrap();
        assert_eq!(read.rejected, 1);
        assert_eq!(read.posts.len(), 4);
        // Another publisher's posts, even if genuine, are rejected for this feed.
        let other = crate::modules::messaging::test_support::TestIdentity::new(9);
        let foreign = crate::modules::hosted_publications::signing::sign_publication(
            &other,
            crate::modules::hosted_publications::signing::Draft {
                publication_id: held[4].metadata.publication_id,
                kind: Kind::FeedPost,
                sequence: 5,
                published_at: 1005,
                visibility: Visibility::Public,
                audience: vec![],
            },
            held[4].content.clone(),
        )
        .unwrap();
        let mut host = Fake::new(held);
        host.swap = Some((foreign.metadata.publication_id, foreign));
        let read = read_host(&host, publisher.identity(), &opening(None), &BUDGET).unwrap();
        assert_eq!((read.rejected, read.posts.len()), (1, 4));
    }

    // A host whose listing ignores the cursor, answers for another publisher or claims more with nothing listed is a misbehaving host and the read of it is refused.
    #[test]
    fn misbehaving_listings_are_refused() {
        let (publisher, held) = posts(|_| Audience::Public);
        let me = publisher.identity();
        let mut repeats = Fake::new(held.clone());
        repeats.ignore_cursor = true;
        assert_eq!(
            read_host(&repeats, me, &opening(None), &BUDGET),
            Err(Error::Invalid)
        );
        let mut wrong = Fake::new(held.clone());
        wrong.wrong_publisher = true;
        assert_eq!(
            read_host(&wrong, me, &opening(None), &BUDGET),
            Err(Error::Invalid)
        );
        struct Stuck;
        impl Host for Stuck {
            fn list(&self, request: ListRequest) -> Result<ListOutput, Error> {
                Ok(ListOutput {
                    publisher_id: request.publisher_id,
                    entries: vec![],
                    more: true,
                })
            }
            fn get(&self, _: GetRequest) -> Result<Option<Publication>, Error> {
                Ok(None)
            }
        }
        assert_eq!(
            read_host(&Stuck, me, &opening(None), &BUDGET),
            Err(Error::Invalid)
        );
    }

    // Budgets bound the read: pages, entries and fetched bytes each end it early with an incomplete result and never exceed their limit.
    #[test]
    fn budgets_bound_the_read() {
        let (publisher, held) = posts(|_| Audience::Public);
        let me = publisher.identity();
        let host = Fake::new(held.clone());
        let two_pages = Budget {
            maximum_pages: 2,
            ..BUDGET
        };
        let read = read_host(&host, me, &opening(None), &two_pages).unwrap();
        assert_eq!(
            (read.posts.len(), read.complete, host.lists.get()),
            (4, false, 2)
        );
        let host = Fake::new(held.clone());
        let three = Budget {
            maximum_entries: 3,
            ..BUDGET
        };
        let read = read_host(&host, me, &opening(None), &three).unwrap();
        assert_eq!((read.posts.len(), read.complete), (3, false));
        let host = Fake::new(held.clone());
        let size = held[0].metadata.content_size;
        let bytes = Budget {
            maximum_fetch_bytes: size * 2 + 1,
            ..BUDGET
        };
        let read = read_host(&host, me, &opening(None), &bytes).unwrap();
        assert_eq!((read.posts.len(), read.skipped), (2, 3));
        assert_eq!(host.gets.borrow().len(), 2);
        let mut small = opening(None);
        small.bounds.maximum_content_bytes = 1;
        let read = read_host(&host, me, &small, &BUDGET).unwrap();
        assert_eq!((read.posts.len(), read.skipped), (0, 5));
    }

    // Independent hosts: the same post from two hosts counts once, an omitting host does not hide a post another host has, a failing host does not poison the rest and a
    // sequence used by two different posts is reported as a conflict while both posts remain.
    #[test]
    fn independent_hosts_combine_without_trusting_any() {
        let (publisher, held) = posts(|_| Audience::Public);
        let me = publisher.identity();
        let a = Fake::new(held[..3].to_vec());
        let b = Fake::new(held[2..].to_vec());
        let mut omitting = Fake::new(held.clone());
        for p in &held {
            omitting.omit_get.insert(p.metadata.publication_id);
        }
        struct Down;
        impl Host for Down {
            fn list(&self, _: ListRequest) -> Result<ListOutput, Error> {
                Err(Error::Storage)
            }
            fn get(&self, _: GetRequest) -> Result<Option<Publication>, Error> {
                Err(Error::Storage)
            }
        }
        let feed = read_hosts(&[&a, &b, &omitting, &Down], me, &opening(None), &BUDGET);
        let bodies: Vec<_> = feed.posts.iter().map(|p| p.content.body.as_str()).collect();
        assert_eq!(bodies, ["post 5", "post 4", "post 3", "post 2", "post 1"]);
        assert!(feed.sequence_conflicts.is_empty());
        assert_eq!(feed.hosts.len(), 4);
        assert_eq!(feed.hosts[3], Err(Error::Storage));
        assert_eq!(feed.hosts[2].as_ref().unwrap().missing, 5);
        // The publisher signs a second, different post at sequence 3 and a host holds it.
        let rival = build_post(
            &publisher,
            draft("rival 3", 3, 2000, Audience::Public),
            &wide(),
            &SequenceEntropy::new(900),
        )
        .unwrap();
        let c = Fake::new(vec![rival]);
        let feed = read_hosts(&[&a, &b, &c], me, &opening(None), &BUDGET);
        assert_eq!(feed.sequence_conflicts, vec![3]);
        assert_eq!(feed.posts.len(), 6);
    }
}
