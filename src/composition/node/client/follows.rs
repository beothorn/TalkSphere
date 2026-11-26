//! The client's durable subscriptions and its merged view of the feeds it follows.
//!
//! Callers: the feed commands. Each followed publisher is recorded with where to read it: its direct feed contact and the
//! hosts holding its posts, and each source's exclusive cursor so the next read continues where the last stopped. Verified
//! posts are kept as their exact canonical message bytes in one bounded file per publisher; the merged view is rebuilt
//! from them with the Public Feeds merge rules, so a conflict (two verified byte strings for one message ID) is detected
//! across reads and restarts. Post text and attachments are untrusted content: they are stored and shown inert.
use super::durable::{CatalogError, Durable};
use crate::{
    composition::node::control::protocol::{hex, unhex},
    modules::{
        identity::{api::IdentityId, text},
        public_feeds::{
            merge::{self, Combined, Observation},
            message::Content,
            terms::Limits,
        },
    },
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Most publishers followed.
pub const MAXIMUM_FOLLOWS: usize = 64;
/// Most hosts recorded per publisher.
pub const MAXIMUM_HOSTS: usize = 8;
/// Most verified posts kept per publisher (the newest are kept).
pub const MAXIMUM_POSTS: usize = 256;
/// Largest subscription file.
const MAXIMUM_FOLLOW_FILE_BYTES: u64 = 1_048_576;
/// Largest post file of one publisher: the most posts at the profile's largest message, hex encoded.
const MAXIMUM_POST_FILE_BYTES: u64 = 16 * 1_048_576;

/// Where one source of a publisher's posts stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    /// The source: the publisher itself (direct feed) or a host.
    pub source: IdentityId,
    /// For a host: the last `(sequence, publicationId)` read; for the direct feed: the last `(publishedAt, messageId)`.
    pub after: Option<(u64, [u8; 32])>,
}

/// One followed publisher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Follow {
    /// The publisher.
    pub publisher: IdentityId,
    /// The publisher's own contact when it serves its feed directly.
    pub direct: Option<String>,
    /// Contacts of hosts holding its posts.
    pub hosts: Vec<String>,
    /// One cursor per source read so far.
    pub cursors: Vec<Cursor>,
}

/// One verified sighting of a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// The exact canonical message bytes.
    pub canonical: Vec<u8>,
    /// Unix seconds when this node first saw these bytes.
    pub first_seen: u64,
}

/// The durable subscriptions and posts of one identity under one directory.
pub struct Follows {
    dir: PathBuf,
    owner: IdentityId,
    follows: Durable<Follow>,
}

impl Follows {
    /// Open the subscriptions under `dir` for `owner`.
    /// # Errors
    /// As [`Durable::open`].
    pub fn open(dir: &Path, owner: IdentityId) -> Result<Self, CatalogError> {
        tracing::trace!("Opening the client subscriptions");
        Ok(Self {
            dir: dir.to_path_buf(),
            owner,
            follows: Durable::open(
                &dir.join("follows.json"),
                owner,
                MAXIMUM_FOLLOWS,
                MAXIMUM_FOLLOW_FILE_BYTES,
                encode_follow,
                decode_follow,
            )?,
        })
    }

    /// Every followed publisher.
    pub fn list(&self) -> Vec<Follow> {
        tracing::trace!("Listing followed publishers");
        self.follows.list()
    }

    /// The subscription to one publisher.
    pub fn get(&self, publisher: IdentityId) -> Option<Follow> {
        tracing::trace!("Reading one subscription");
        self.follows
            .list()
            .into_iter()
            .find(|f| f.publisher == publisher)
    }

    /// Follow a publisher, or add sources to an existing subscription; cursors are kept.
    /// # Errors
    /// `Full` (too many publishers or hosts) or `Write`.
    pub fn follow(
        &self,
        publisher: IdentityId,
        direct: Option<String>,
        hosts: Vec<String>,
    ) -> Result<Follow, CatalogError> {
        tracing::trace!("Following a publisher");
        self.follows.update(|entries| {
            let position = entries.iter().position(|f| f.publisher == publisher);
            let follow = match position {
                Some(i) => &mut entries[i],
                None => {
                    entries.push(Follow {
                        publisher,
                        direct: None,
                        hosts: Vec::new(),
                        cursors: Vec::new(),
                    });
                    entries.last_mut().ok_or(CatalogError::Write)?
                }
            };
            if direct.is_some() {
                follow.direct = direct;
            }
            for host in hosts {
                if !follow.hosts.contains(&host) {
                    follow.hosts.push(host);
                }
            }
            if follow.hosts.len() > MAXIMUM_HOSTS {
                return Err(CatalogError::Full);
            }
            Ok(follow.clone())
        })
    }

    /// Stop following a publisher and forget its posts.
    /// # Errors
    /// `Write`.
    pub fn unfollow(&self, publisher: IdentityId) -> Result<bool, CatalogError> {
        tracing::trace!("Unfollowing a publisher");
        let removed = self.follows.update(|entries| {
            let before = entries.len();
            entries.retain(|f| f.publisher != publisher);
            Ok(entries.len() != before)
        })?;
        let _ = std::fs::remove_file(self.posts_path(publisher));
        Ok(removed)
    }

    /// Record verified sightings from one source and move that source's cursor; both are durable before this returns.
    /// Identical bytes are kept once; the newest [`MAXIMUM_POSTS`] by publication time are kept.
    /// # Errors
    /// `Corrupt` for an unfollowed publisher, otherwise `Write`.
    pub fn record(
        &self,
        publisher: IdentityId,
        seen: Vec<Seen>,
        cursor: Cursor,
    ) -> Result<(), CatalogError> {
        tracing::trace!("Recording verified feed sightings");
        if self.get(publisher).is_none() {
            return Err(CatalogError::Corrupt);
        }
        let posts = self.posts(publisher)?;
        posts.update(|entries| {
            for s in seen {
                if !entries.iter().any(|e| e.canonical == s.canonical) {
                    entries.push(s);
                }
            }
            if entries.len() > MAXIMUM_POSTS {
                entries.sort_by_key(|e| std::cmp::Reverse(published_at(&e.canonical)));
                entries.truncate(MAXIMUM_POSTS);
            }
            Ok(())
        })?;
        self.follows.update(|entries| {
            let follow = entries
                .iter_mut()
                .find(|f| f.publisher == publisher)
                .ok_or(CatalogError::Corrupt)?;
            follow.cursors.retain(|c| c.source != cursor.source);
            follow.cursors.push(cursor);
            Ok(())
        })
    }

    /// The merged view of every followed publisher's recorded posts, newest first, with conflicts reported apart.
    pub fn view(&self) -> Combined {
        tracing::trace!("Merging the followed feeds");
        let sources = self
            .list()
            .into_iter()
            .map(|f| {
                let observations = self
                    .posts(f.publisher)
                    .map(|posts| {
                        posts
                            .list()
                            .into_iter()
                            .filter_map(|s| observation(f.publisher, &s))
                            .collect()
                    })
                    .map_err(|_| crate::modules::public_feeds::error::Error::Unavailable);
                (f.publisher, observations)
            })
            .collect();
        merge::merge(sources)
    }

    // The post file of one publisher.
    fn posts(&self, publisher: IdentityId) -> Result<Durable<Seen>, CatalogError> {
        tracing::trace!("Opening one publisher's recorded posts");
        Durable::open(
            &self.posts_path(publisher),
            self.owner,
            MAXIMUM_POSTS,
            MAXIMUM_POST_FILE_BYTES,
            encode_seen,
            decode_seen,
        )
    }

    // Where one publisher's posts are kept.
    fn posts_path(&self, publisher: IdentityId) -> PathBuf {
        self.dir
            .join("posts")
            .join(format!("{}.json", hex(&publisher.0)))
    }
}

// The observation a recorded sighting stands for; bytes that no longer decode are skipped.
fn observation(publisher: IdentityId, seen: &Seen) -> Option<Observation> {
    tracing::trace!("Rebuilding a feed observation from recorded bytes");
    let content = Content::decode(&seen.canonical, &Limits::profile()).ok()?;
    Some(Observation {
        publisher,
        content,
        canonical: seen.canonical.clone(),
        first_seen: Some(seen.first_seen),
    })
}

// The claimed publication time of recorded bytes, zero when they do not decode.
fn published_at(canonical: &[u8]) -> u64 {
    Content::decode(canonical, &Limits::profile()).map_or(0, |c| c.published_at)
}

fn encode_follow(f: &Follow) -> Value {
    tracing::trace!("Encoding a subscription");
    json!({
        "publisher": text::format(f.publisher), "direct": f.direct, "hosts": f.hosts,
        "cursors": f.cursors.iter().map(|c| json!({
            "source": text::format(c.source),
            "after": c.after.map(|(n, id)| json!({"position": n, "id": hex(&id)})),
        })).collect::<Vec<_>>(),
    })
}

fn decode_follow(v: &Value) -> Option<Follow> {
    tracing::trace!("Decoding a subscription");
    if v.as_object()?.len() != 4 {
        return None;
    }
    let contact = |c: &Value| -> Option<String> {
        c.as_str()
            .filter(|t| !t.is_empty() && t.len() <= 512)
            .map(str::to_string)
    };
    let hosts = v["hosts"]
        .as_array()?
        .iter()
        .map(contact)
        .collect::<Option<Vec<_>>>()?;
    if hosts.len() > MAXIMUM_HOSTS {
        return None;
    }
    let cursors = v["cursors"]
        .as_array()?
        .iter()
        .map(|c| {
            Some(Cursor {
                source: text::parse(c["source"].as_str()?).ok()?,
                after: match &c["after"] {
                    Value::Null => None,
                    a => Some((
                        a["position"].as_u64()?,
                        unhex(a["id"].as_str()?)?.try_into().ok()?,
                    )),
                },
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Follow {
        publisher: text::parse(v["publisher"].as_str()?).ok()?,
        direct: match &v["direct"] {
            Value::Null => None,
            d => Some(contact(d)?),
        },
        hosts,
        cursors,
    })
}

fn encode_seen(s: &Seen) -> Value {
    tracing::trace!("Encoding a recorded post");
    json!({"canonical": hex(&s.canonical), "firstSeen": s.first_seen})
}

fn decode_seen(v: &Value) -> Option<Seen> {
    tracing::trace!("Decoding a recorded post");
    if v.as_object()?.len() != 2 {
        return None;
    }
    Some(Seen {
        canonical: unhex(v["canonical"].as_str()?)?,
        first_seen: v["firstSeen"].as_u64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{messaging::test_support::TestIdentity, public_feeds::signing};

    // A fresh subscription directory.
    fn dir() -> PathBuf {
        super::super::durable::tests::path()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    // Canonical bytes of a post signed by `signer`.
    fn post(signer: &TestIdentity, id: u8, at: u64, body: &str) -> Vec<u8> {
        use crate::modules::messaging::ports::Signer as _;
        let content = crate::modules::public_feeds::store::text_content(
            [id; 32],
            signer.identity(),
            at,
            body,
            vec![],
        );
        signing::sign(signer, content, &Limits::profile())
            .unwrap()
            .content
            .canonical_bytes(&Limits::profile())
            .unwrap()
    }

    // Subscriptions keep their sources and cursors across a reopen; posts merge newest first and a conflict is reported.
    #[test]
    fn subscriptions_cursors_and_the_merged_view_persist() {
        use crate::modules::messaging::ports::Signer as _;
        let d = dir();
        let me = IdentityId([1; 32]);
        let alice = TestIdentity::new(3);
        let follows = Follows::open(&d, me).unwrap();
        follows
            .follow(alice.identity(), None, vec!["host-a".into()])
            .unwrap();
        follows
            .follow(
                alice.identity(),
                Some("direct".into()),
                vec!["host-a".into(), "host-b".into()],
            )
            .unwrap();
        let first = post(&alice, 1, 100, "first");
        let second = post(&alice, 2, 200, "second");
        let host = IdentityId([7; 32]);
        follows
            .record(
                alice.identity(),
                vec![Seen {
                    canonical: first.clone(),
                    first_seen: 5,
                }],
                Cursor {
                    source: host,
                    after: Some((1, [1; 32])),
                },
            )
            .unwrap();
        follows
            .record(
                alice.identity(),
                vec![
                    Seen {
                        canonical: first.clone(),
                        first_seen: 6,
                    },
                    Seen {
                        canonical: second,
                        first_seen: 6,
                    },
                ],
                Cursor {
                    source: host,
                    after: Some((2, [2; 32])),
                },
            )
            .unwrap();
        drop(follows);
        let follows = Follows::open(&d, me).unwrap();
        let f = follows.get(alice.identity()).unwrap();
        assert_eq!(f.direct.as_deref(), Some("direct"));
        assert_eq!(f.hosts, vec!["host-a".to_string(), "host-b".to_string()]);
        assert_eq!(
            f.cursors,
            vec![Cursor {
                source: host,
                after: Some((2, [2; 32]))
            }]
        );
        let view = follows.view();
        assert_eq!(
            view.posts
                .iter()
                .map(|p| p.content.message_id)
                .collect::<Vec<_>>(),
            vec![[2; 32], [1; 32]]
        );
        assert!(view.conflicts.is_empty());
        // Different verified bytes for message 1 make a conflict, and the pair leaves the view.
        let other = post(&alice, 1, 100, "edited");
        follows
            .record(
                alice.identity(),
                vec![Seen {
                    canonical: other,
                    first_seen: 9,
                }],
                Cursor {
                    source: alice.identity(),
                    after: None,
                },
            )
            .unwrap();
        let view = follows.view();
        assert_eq!(view.conflicts, vec![(alice.identity(), [1; 32])]);
        assert_eq!(view.posts.len(), 1);
        // Unfollowing forgets the publisher and its posts; recording for an unfollowed publisher is refused.
        assert!(follows.unfollow(alice.identity()).unwrap());
        assert!(follows.view().posts.is_empty());
        assert_eq!(
            follows.record(
                alice.identity(),
                vec![],
                Cursor {
                    source: host,
                    after: None
                }
            ),
            Err(CatalogError::Corrupt)
        );
    }

    // Too many hosts are refused, and damaged subscription records are corruption.
    #[test]
    fn bounds_and_damage_are_refused() {
        let follows = Follows::open(&dir(), IdentityId([1; 32])).unwrap();
        let hosts = (0..=MAXIMUM_HOSTS).map(|n| format!("host-{n}")).collect();
        assert_eq!(
            follows.follow(IdentityId([2; 32]), None, hosts),
            Err(CatalogError::Full)
        );
        assert!(follows.list().is_empty());
        let mut bad = encode_follow(&Follow {
            publisher: IdentityId([2; 32]),
            direct: None,
            hosts: vec![],
            cursors: vec![],
        });
        bad["hosts"] = json!([""]);
        assert!(decode_follow(&bad).is_none());
        assert!(decode_seen(&json!({"canonical": "zz", "firstSeen": 1})).is_none());
    }
}
