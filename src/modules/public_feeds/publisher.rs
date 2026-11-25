//! Local publication: the administrative way a publisher adds a message to its own feed (specification section 11).
//!
//! Callers: an authorized local application (a command, a local API or a file watcher) and the node composition. Publication is not a peer operation and costs
//! no credits, so nothing a peer sends can reach it. The publisher draws a fresh random message ID, builds the canonical bytes, signs with the node's protected
//! identity key (never exposing it), and adds the complete message durably before reporting success. Imported already-signed messages go through exactly the same verification
//! as a reader's, inside the store. A returned string, attachment or instruction can never authorize publication.
use super::{
    error::Error,
    message::{Attachment, Message},
    signing::sign,
    store::{FeedStore, text_content},
};
use crate::modules::messaging::ports::{Clock, Entropy, Signer};
use std::sync::Arc;

/// What the authorized application supplies for one new message.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// Plain text; empty only with an attachment.
    pub body: String,
    /// Ordered attachments.
    pub attachments: Vec<Attachment>,
    /// The claimed publication time in Unix seconds, or the clock's current time when absent.
    pub published_at: Option<u64>,
}

/// The local publication tool of one feed.
pub struct Publisher {
    signer: Arc<dyn Signer>,
    entropy: Arc<dyn Entropy>,
    clock: Arc<dyn Clock>,
    store: Arc<FeedStore>,
}

impl Publisher {
    /// Bind the identity key, randomness, clock and feed. The feed's owner must be the signer's identity.
    /// # Errors
    /// `Invalid` when the feed belongs to another identity.
    pub fn new(
        signer: Arc<dyn Signer>,
        entropy: Arc<dyn Entropy>,
        clock: Arc<dyn Clock>,
        store: Arc<FeedStore>,
    ) -> Result<Self, Error> {
        tracing::trace!("Binding the local feed publisher");
        if store.owner() != signer.identity() {
            return Err(Error::Invalid);
        }
        Ok(Self {
            signer,
            entropy,
            clock,
            store,
        })
    }

    /// Create, sign and durably add one message, returning it.
    /// # Errors
    /// `Invalid` or `Limit` for a draft that breaks a rule or an offering limit; `Unavailable` for missing randomness, time or signing key; `Storage` when the
    /// durable write fails. In every error case the message is not visible to `read`.
    pub fn publish(&self, draft: Draft) -> Result<Message, Error> {
        tracing::trace!("Publishing a message to the local feed");
        let mut message_id = [0u8; 32];
        self.entropy
            .fill(&mut message_id)
            .map_err(|_| Error::Unavailable)?;
        let published_at = match draft.published_at {
            Some(time) => time,
            None => self.clock.now().map_err(|_| Error::Unavailable)?,
        };
        let content = text_content(
            message_id,
            self.signer.identity(),
            published_at,
            &draft.body,
            draft.attachments,
        );
        let message = sign(self.signer.as_ref(), content, &self.store.limits())?;
        self.store.insert(message.clone())?;
        Ok(message)
    }

    /// Import an already signed message after the same verification a reader applies.
    /// # Errors
    /// As [`FeedStore::insert`].
    pub fn import(&self, message: Message) -> Result<(), Error> {
        tracing::trace!("Importing a signed message into the local feed");
        self.store.insert(message)
    }

    /// Stop serving a message by local policy.
    /// # Errors
    /// As [`FeedStore::withdraw`].
    pub fn withdraw(&self, message_id: &[u8; 32]) -> Result<(), Error> {
        tracing::trace!("Withdrawing a message through the local publisher");
        self.store.withdraw(message_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{
        messaging::test_support::{FixedClock, SequenceEntropy},
        public_feeds::{
            message::tests::wide,
            signing::{tests::VectorPublisher, verify},
            store::tests::{message, store},
        },
    };

    fn rig() -> (
        Publisher,
        Arc<FeedStore>,
        Arc<SequenceEntropy>,
        Arc<FixedClock>,
        Arc<VectorPublisher>,
    ) {
        let feed = Arc::new(store());
        let entropy = Arc::new(SequenceEntropy::new(10));
        let clock = Arc::new(FixedClock::at(1_000));
        let signer = Arc::new(VectorPublisher::new());
        let publisher =
            Publisher::new(signer.clone(), entropy.clone(), clock.clone(), feed.clone()).unwrap();
        (publisher, feed, entropy, clock, signer)
    }

    // PF-03: a valid publication gets a random ID, the publisher's identity and the clock time, is signed, verifies like a reader's check and is durable before success.
    #[test]
    fn a_valid_publication_is_signed_and_available() {
        let (publisher, feed, _, _, signer) = rig();
        let first = publisher
            .publish(Draft {
                body: "hello".into(),
                ..Draft::default()
            })
            .unwrap();
        let second = publisher
            .publish(Draft {
                body: "again".into(),
                published_at: Some(5),
                ..Draft::default()
            })
            .unwrap();
        assert_ne!(first.content.message_id, second.content.message_id);
        assert_eq!(
            (first.content.published_at, second.content.published_at),
            (1_000, 5)
        );
        assert_eq!(first.content.publisher_id, signer.identity());
        assert_eq!(verify(&first, signer.identity(), &wide()), Ok(()));
        assert_eq!(feed.len(), 2);
        assert_eq!(*feed.get(&first.content.message_id).unwrap(), first);
    }

    // PF-03: an empty body is refused without an attachment and allowed with one; the attachment rules still apply.
    #[test]
    fn empty_bodies_need_an_attachment() {
        let (publisher, feed, ..) = rig();
        assert_eq!(
            publisher.publish(Draft::default()).err(),
            Some(Error::Invalid)
        );
        let attachment = Attachment::new("image/png", Some("a.png"), None, vec![1, 2, 3]).unwrap();
        assert!(
            publisher
                .publish(Draft {
                    attachments: vec![attachment],
                    ..Draft::default()
                })
                .is_ok()
        );
        let mut broken = Attachment::new("image/png", None, None, vec![1]).unwrap();
        broken.data_hash[0] ^= 1;
        assert_eq!(
            publisher
                .publish(Draft {
                    body: "x".into(),
                    attachments: vec![broken],
                    ..Draft::default()
                })
                .err(),
            Some(Error::Invalid)
        );
        assert_eq!(feed.len(), 1);
    }

    // PF-03: size and count limits are enforced and leave nothing visible.
    #[test]
    fn limits_leave_nothing_visible() {
        let (publisher, feed, ..) = rig();
        let too_long = "x".repeat(65_537);
        assert_eq!(
            publisher
                .publish(Draft {
                    body: too_long,
                    ..Draft::default()
                })
                .err(),
            Some(Error::Limit)
        );
        let many: Vec<Attachment> = (0..9)
            .map(|_| Attachment::new("a/b", None, None, vec![1]).unwrap())
            .collect();
        assert_eq!(
            publisher
                .publish(Draft {
                    body: "x".into(),
                    attachments: many,
                    ..Draft::default()
                })
                .err(),
            Some(Error::Limit)
        );
        assert!(feed.is_empty());
    }

    // PF-03: missing randomness, time or a signing failure, and a failing write, each expose no partial message and a later success is unaffected.
    #[test]
    fn dependency_and_write_failures_expose_nothing() {
        let (publisher, feed, entropy, clock, _) = rig();
        entropy.fail();
        assert_eq!(
            publisher
                .publish(Draft {
                    body: "a".into(),
                    ..Draft::default()
                })
                .err(),
            Some(Error::Unavailable)
        );
        let (publisher, feed2, _, clock2, _) = rig();
        clock2.fail();
        assert_eq!(
            publisher
                .publish(Draft {
                    body: "a".into(),
                    ..Draft::default()
                })
                .err(),
            Some(Error::Unavailable)
        );
        clock2.set(7);
        feed2.fail_writes(true);
        assert_eq!(
            publisher
                .publish(Draft {
                    body: "a".into(),
                    ..Draft::default()
                })
                .err(),
            Some(Error::Storage)
        );
        assert!(feed2.is_empty() && feed.is_empty());
        feed2.fail_writes(false);
        assert!(
            publisher
                .publish(Draft {
                    body: "a".into(),
                    ..Draft::default()
                })
                .is_ok()
        );
        let _ = clock;
    }

    // PF-04: importing a valid signed message works and an invalid one is refused exactly like a reader would.
    #[test]
    fn imports_get_reader_verification() {
        let (publisher, feed, ..) = rig();
        assert_eq!(publisher.import(message(9, 9, "imported")), Ok(()));
        let mut bad = message(8, 9, "bad");
        bad.publisher_signature[0] ^= 1;
        assert_eq!(publisher.import(bad), Err(Error::Invalid));
        assert_eq!(feed.len(), 1);
        assert_eq!(publisher.withdraw(&[9; 32]), Ok(()));
        assert!(feed.is_empty());
    }

    // A publisher cannot be bound to another identity's feed.
    #[test]
    fn the_feed_must_belong_to_the_signer() {
        let other = Arc::new(FeedStore::volatile(
            crate::modules::identity::api::IdentityId([5; 32]),
            wide(),
            4,
        ));
        let built = Publisher::new(
            Arc::new(VectorPublisher::new()),
            Arc::new(SequenceEntropy::new(1)),
            Arc::new(FixedClock::at(1)),
            other,
        );
        assert_eq!(built.err(), Some(Error::Invalid));
    }
}
