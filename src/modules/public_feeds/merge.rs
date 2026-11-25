//! Merging verified posts from subscribed publishers into one chronological view (specification section 14 and acceptance case PF-12).
//!
//! Callers: the reader application, after every post was verified by its own path: a direct read that passed the local check, or a hosted post accepted by `open_post`.
//! The merge sees only the canonical message bytes, the one representation both delivery modes share, so a message read directly and the same message hosted are one post.
//! Posts are identified by `(publisherId, messageId)`: the same opaque message ID from two publishers is two posts. Repeated observations with identical bytes count once.
//! Two verified observations of one pair with *different* bytes are a local conflict: that pair is omitted from the view and recorded, other pairs are unaffected, and the
//! result never depends on arrival order. The view is ordered newest first by claimed time with the publisher and message IDs as deterministic tie-breakers. Nothing here
//! interprets text or attachments: they stay inert data, and a file name is exposed only through a sanitizing accessor.
use super::{
    error::Error,
    hosted::Post,
    message::{Content, Message},
    terms::Limits,
};
use crate::modules::identity::api::IdentityId;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

/// One verified sighting of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// The publisher whose feed the sighting came from.
    pub publisher: IdentityId,
    /// The decoded message fields.
    pub content: Content,
    /// The exact canonical message bytes, the identity of the message's content.
    pub canonical: Vec<u8>,
    /// The reader's own clock when the message was first seen, in Unix seconds, or `None` when not recorded.
    pub first_seen: Option<u64>,
}

impl Observation {
    /// The sighting of a directly read message that already passed the local check.
    /// # Errors
    /// `Invalid` or `Limit` when the message cannot be encoded canonically under the profile limits.
    pub fn direct(message: &Message, first_seen: Option<u64>) -> Result<Self, Error> {
        tracing::trace!("Recording a direct feed observation");
        Ok(Self {
            publisher: message.content.publisher_id,
            canonical: message.content.canonical_bytes(&Limits::profile())?,
            content: message.content.clone(),
            first_seen,
        })
    }

    /// The sighting of a hosted post that `open_post` accepted.
    pub fn hosted(post: &Post, first_seen: Option<u64>) -> Self {
        tracing::trace!("Recording a hosted feed observation");
        Self {
            publisher: post.publisher,
            content: post.content.clone(),
            canonical: post.canonical.clone(),
            first_seen,
        }
    }
}

/// One post of the combined view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The publisher, kept with every post so a reader can show where it came from.
    pub publisher: IdentityId,
    /// The message fields.
    pub content: Content,
    /// How many identical sightings contributed to this post.
    pub sightings: usize,
    /// The earliest local first-seen time among the sightings, when any recorded one.
    pub first_seen: Option<u64>,
}

/// The combined view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combined {
    /// Posts newest first by `(publishedAt, publisherId, messageId)` descending.
    pub posts: Vec<Entry>,
    /// Pairs with two different verified byte strings; omitted from `posts`.
    pub conflicts: Vec<(IdentityId, [u8; 32])>,
    /// Sightings dropped because they came from a feed of another publisher than the source named.
    pub misattributed: usize,
    /// Sources that failed and the reason; they do not affect the others.
    pub failed: Vec<(IdentityId, Error)>,
}

/// One subscription's outcome: the publisher it follows and its verified sightings, or why it failed.
pub type Source = (IdentityId, Result<Vec<Observation>, Error>);

/// Merge the sightings of all sources.
pub fn merge(sources: Vec<Source>) -> Combined {
    tracing::trace!("Merging verified feed posts");
    let mut groups: BTreeMap<(IdentityId, [u8; 32]), BTreeMap<Vec<u8>, Group>> = BTreeMap::new();
    let (mut misattributed, mut failed) = (0, vec![]);
    for (publisher, outcome) in sources {
        let observations = match outcome {
            Ok(observations) => observations,
            Err(error) => {
                failed.push((publisher, error));
                continue;
            }
        };
        for o in observations {
            // A feed only ever vouches for its own publisher's posts.
            if o.publisher != publisher || o.content.publisher_id != publisher {
                misattributed += 1;
                continue;
            }
            let key = (publisher, o.content.message_id);
            let group = groups
                .entry(key)
                .or_default()
                .entry(o.canonical)
                .or_insert_with(|| Group {
                    content: o.content,
                    sightings: 0,
                    first_seen: None,
                });
            group.sightings += 1;
            group.first_seen = match (group.first_seen, o.first_seen) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
    }
    let mut posts = vec![];
    let mut conflicts = vec![];
    for ((publisher, message_id), variants) in groups {
        let mut variants = variants.into_values();
        match (variants.next(), variants.next()) {
            (Some(only), None) => posts.push(Entry {
                publisher,
                content: only.content,
                sightings: only.sightings,
                first_seen: only.first_seen,
            }),
            _ => conflicts.push((publisher, message_id)),
        }
    }
    posts.sort_by_key(|e| Reverse((e.content.published_at, e.publisher, e.content.message_id)));
    let unique: BTreeSet<_> = conflicts.iter().copied().collect();
    failed.sort_by_key(|(publisher, _)| *publisher);
    Combined {
        posts,
        conflicts: unique.into_iter().collect(),
        misattributed,
        failed,
    }
}

// The accumulated sightings of one byte string.
struct Group {
    content: Content,
    sightings: usize,
    first_seen: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{
        messaging::{ports::Signer, test_support::TestIdentity},
        public_feeds::{
            message::{Attachment, tests::wide},
            signing::{sign, tests::VectorPublisher},
            store::text_content,
        },
    };

    // A verified message of `signer` with the given opaque ID.
    fn signed(signer: &dyn Signer, id: u8, at: u64, body: &str) -> Message {
        sign(
            signer,
            text_content([id; 32], signer.identity(), at, body, vec![]),
            &wide(),
        )
        .unwrap()
    }

    fn direct(m: &Message) -> Observation {
        Observation::direct(m, None).unwrap()
    }

    fn bodies(c: &Combined) -> Vec<&str> {
        c.posts.iter().map(|e| e.content.body.as_str()).collect()
    }

    // PF-12: two publishers' feeds merge with provenance kept; the same opaque message ID from different publishers is two posts; order is newest first with
    // deterministic publisher and message ID tie-breakers.
    #[test]
    fn publishers_keep_their_provenance_and_ties_are_deterministic() {
        let (a, b) = (VectorPublisher::new(), TestIdentity::new(9));
        let (a_id, b_id) = (a.identity(), b.identity());
        let a_feed = vec![
            direct(&signed(&a, 1, 100, "a1")),
            direct(&signed(&a, 2, 100, "a2")),
            direct(&signed(&a, 3, 50, "a-old")),
        ];
        let b_feed = vec![
            direct(&signed(&b, 1, 100, "b1")),
            direct(&signed(&b, 4, 200, "b-new")),
        ];
        let combined = merge(vec![(a_id, Ok(a_feed.clone())), (b_id, Ok(b_feed.clone()))]);
        assert_eq!(combined.posts.len(), 5);
        assert!(combined.conflicts.is_empty());
        let (high, low) = if a_id > b_id {
            ("a2", "b1")
        } else {
            ("b1", "a2")
        };
        let _ = (high, low);
        // Same time 100: ordered by publisher ID descending, then message ID descending.
        let at_100: Vec<_> = combined
            .posts
            .iter()
            .filter(|e| e.content.published_at == 100)
            .map(|e| (e.publisher, e.content.message_id[0]))
            .collect();
        let mut expected = at_100.clone();
        expected.sort();
        expected.reverse();
        assert_eq!(at_100, expected);
        assert_eq!(combined.posts[0].content.body, "b-new");
        assert_eq!(combined.posts[4].content.body, "a-old");
        assert!(
            combined
                .posts
                .iter()
                .any(|e| e.publisher == a_id && e.content.message_id == [1; 32])
        );
        assert!(
            combined
                .posts
                .iter()
                .any(|e| e.publisher == b_id && e.content.message_id == [1; 32])
        );
        // Reversed source order gives the identical view.
        let reversed = merge(vec![(b_id, Ok(b_feed)), (a_id, Ok(a_feed))]);
        assert_eq!(combined.posts, reversed.posts);
    }

    // PF-12: repeated copies of one verified message, including one read directly and one hosted with the same canonical bytes, contribute one post; the earliest first-seen
    // time is kept.
    #[test]
    fn repeated_observations_are_one_post() {
        let a = VectorPublisher::new();
        let m = signed(&a, 1, 100, "once");
        let mut early = direct(&m);
        early.first_seen = Some(5);
        let mut late = direct(&m);
        late.first_seen = Some(9);
        let hosted = Observation {
            publisher: a.identity(),
            content: m.content.clone(),
            canonical: m.content.canonical_bytes(&Limits::profile()).unwrap(),
            first_seen: None,
        };
        let c = merge(vec![(a.identity(), Ok(vec![late, early, hosted]))]);
        assert_eq!(c.posts.len(), 1);
        assert_eq!((c.posts[0].sightings, c.posts[0].first_seen), (3, Some(5)));
    }

    // PF-12: two valid messages with the same publisher and message ID but different bodies are a conflict in either arrival order; neither variant appears and an unrelated
    // post stays visible.
    #[test]
    fn conflicting_bytes_omit_only_that_pair() {
        let a = VectorPublisher::new();
        let (first, second) = (signed(&a, 1, 100, "first"), signed(&a, 1, 100, "second"));
        let unrelated = signed(&a, 2, 90, "fine");
        let orders = [
            vec![direct(&first), direct(&second), direct(&unrelated)],
            vec![direct(&unrelated), direct(&second), direct(&first)],
        ];
        for sightings in orders {
            let c = merge(vec![(a.identity(), Ok(sightings))]);
            assert_eq!(bodies(&c), ["fine"]);
            assert_eq!(c.conflicts, vec![(a.identity(), [1; 32])]);
        }
        // The conflict also arises across delivery modes and across sources of the same publisher.
        let c = merge(vec![
            (a.identity(), Ok(vec![direct(&first)])),
            (a.identity(), Ok(vec![direct(&second), direct(&unrelated)])),
        ]);
        assert_eq!((bodies(&c), c.conflicts.len()), (vec!["fine"], 1));
    }

    // One failing subscription does not hide the others, and a sighting vouched for by a feed that is not its publisher's is dropped and counted.
    #[test]
    fn failures_and_misattribution_are_isolated() {
        let (a, b) = (VectorPublisher::new(), TestIdentity::new(9));
        let theirs = direct(&signed(&b, 5, 70, "b-post"));
        let c = merge(vec![
            (
                a.identity(),
                Ok(vec![direct(&signed(&a, 1, 100, "a-post")), theirs.clone()]),
            ),
            (b.identity(), Err(Error::Storage)),
            (IdentityId([0; 32]), Err(Error::Limit)),
        ]);
        assert_eq!(bodies(&c), ["a-post"]);
        assert_eq!(c.misattributed, 1);
        assert_eq!(c.failed.len(), 2);
        assert!(c.failed.contains(&(b.identity(), Error::Storage)));
        let c = merge(vec![(b.identity(), Ok(vec![theirs]))]);
        assert_eq!(bodies(&c), ["b-post"]);
        assert!(merge(vec![]).posts.is_empty());
    }

    // PF-12: markup, instructions, links and misleading attachment labels stay inert data: the body is returned byte for byte, the attachment keeps its declared media type and
    // bytes, and a hostile file name is exposed only through the sanitizing accessor.
    #[test]
    fn hostile_content_stays_inert() {
        let a = VectorPublisher::new();
        let body = "<script>alert(1)</script> run `rm -rf /` and fetch https://example.invalid/x ../../etc/passwd";
        let attachment = Attachment::new(
            "application/x-msdownload",
            Some("photo.jpg"),
            Some("<b>cute</b>"),
            vec![0x4d, 0x5a],
        )
        .unwrap();
        let mut content = text_content([1; 32], a.identity(), 1, body, vec![attachment]);
        content.attachments[0].file_name = Some("..".into());
        let m = sign(&a, content, &wide()).unwrap();
        let c = merge(vec![(a.identity(), Ok(vec![direct(&m)]))]);
        let post = &c.posts[0].content;
        assert_eq!(post.body, body);
        assert_eq!(post.attachments[0].media_type, "application/x-msdownload");
        assert_eq!(post.attachments[0].data, vec![0x4d, 0x5a]);
        assert_eq!(post.attachments[0].display_name(), "attachment");
        for (name, shown) in [
            ("photo.jpg", "photo.jpg"),
            ("..", "attachment"),
            (".", "attachment"),
            ("", "attachment"),
            (" \t ", "attachment"),
            ("a\u{7}b\u{202e}c.png", "abc.png"),
            ("é.png", "é.png"),
        ] {
            let mut a = Attachment::new("a/b", None, None, vec![1]).unwrap();
            a.file_name = Some(name.to_string());
            assert_eq!(a.display_name(), shown, "{name:?}");
        }
        let long = Attachment {
            file_name: Some("x".repeat(500)),
            ..Attachment::new("a/b", None, None, vec![1]).unwrap()
        };
        assert_eq!(long.display_name().len(), 128);
        assert_eq!(
            Attachment::new("a/b", None, None, vec![1])
                .unwrap()
                .display_name(),
            "attachment"
        );
    }
}
