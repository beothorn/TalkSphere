//! Hosted feed posts: building one from canonical message bytes and opening one as a reader (Hosted Publications section 12 and acceptance case HP-09).
//!
//! Callers: the publisher tool (a phone that cannot accept connections) and the reader. A hosted feed post is one `feed-post` publication whose content is the
//! Public Feeds canonical message bytes with attachments inline, so a host stores and prices it like any other publication. Because the canonical bytes carry no key or
//! signature, the authenticator is the *publication* signature; the reader additionally requires three bindings between the signed metadata and the embedded message: its
//! `messageId` equals the publication ID, its `publisherId` the publication's publisher and its `publishedAt` the publication's time. A mismatch makes the post invalid, and
//! a restricted post opens only for an audience member holding the key. Hosting never enables `cr2se.open-social-messaging` under a host's identity.
use super::{error::Error, message::Content, terms::Limits};
use crate::modules::{
    hosted_publications::{
        envelope,
        ids::{ContentHash, PublicationId},
        metadata::{Kind, Metadata, Publication, Visibility},
        signing::{Draft, sign_publication},
        verify::{Bounds, verify},
    },
    identity::api::IdentityId,
    messaging::{
        encryption::PersistentAgreement,
        ports::{Entropy, Signer},
    },
};

/// Who may read a hosted post and the keys that encrypt it for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Audience {
    /// Plaintext, readable by every reader.
    Public,
    /// Encrypted for these readers, in strictly ascending identity order, each with its verified X25519 encryption key.
    Restricted(Vec<(IdentityId, [u8; 32])>),
}

/// What the publisher chooses for one hosted post.
#[derive(Debug, Clone)]
pub struct PostDraft {
    /// Plain text; empty only with an attachment.
    pub body: String,
    /// Ordered attachments, kept inline in the message bytes.
    pub attachments: Vec<super::message::Attachment>,
    /// The publisher's claimed time in Unix seconds.
    pub published_at: u64,
    /// The ordering number of the publisher's feed-post stream; a host accepts one pending post per sequence.
    pub sequence: u64,
    /// Who may read the post.
    pub audience: Audience,
}

/// A hosted post a reader accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    /// The publication ID, which is also the message ID.
    pub publication_id: PublicationId,
    /// The verified publisher.
    pub publisher: IdentityId,
    /// The publisher-assigned stream sequence.
    pub sequence: u64,
    /// The embedded message fields.
    pub content: Content,
    /// The exact canonical message bytes, the representation shared with direct reads for comparison.
    pub canonical: Vec<u8>,
}

/// What a reader brings to open a post: the limits and, for restricted posts, the private key it holds.
pub struct Opening<'a> {
    /// The publication verification limits (audience and content bounds).
    pub bounds: Bounds,
    /// The message limits applied to the embedded message.
    pub limits: Limits,
    /// The reader's persistent agreement and the X25519 public key it holds, needed only to open restricted posts.
    pub key: Option<(&'a dyn PersistentAgreement, [u8; 32])>,
}

/// Build the signed `feed-post` publication of a draft: draw one random ID used as both message ID and publication ID, encode the canonical message bytes, encrypt them
/// when restricted and sign the publication.
/// # Errors
/// `Invalid` or `Limit` for a message that breaks a rule or `limits`, a restricted audience that is empty or unordered, or content above the finite profile;
/// `Unavailable` when randomness or the signer is missing.
pub fn build_post(
    signer: &dyn Signer,
    draft: PostDraft,
    limits: &Limits,
    entropy: &dyn Entropy,
) -> Result<Publication, Error> {
    tracing::trace!("Building a hosted feed post");
    let mut id = [0u8; 32];
    entropy.fill(&mut id).map_err(|_| Error::Unavailable)?;
    let publication_id = PublicationId(id);
    let content = Content {
        message_id: id,
        publisher_id: signer.identity(),
        published_at: draft.published_at,
        body: draft.body,
        attachments: draft.attachments,
    };
    let canonical = content.canonical_bytes(limits)?;
    let (visibility, audience, keys) = match &draft.audience {
        Audience::Public => (Visibility::Public, vec![], vec![]),
        Audience::Restricted(readers) => (
            Visibility::Restricted,
            readers.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            readers.iter().map(|(_, key)| *key).collect::<Vec<_>>(),
        ),
    };
    let stored = match visibility {
        Visibility::Public => canonical,
        Visibility::Restricted => {
            // The encryption metadata covers only the fields the publication signs; its size and hash describe the stored (encrypted) bytes and are not part of it.
            let metadata = Metadata {
                publication_id,
                publisher_id: signer.identity(),
                kind: Kind::FeedPost,
                sequence: draft.sequence,
                published_at: draft.published_at,
                visibility,
                audience: vec![],
                content_size: 0,
                content_hash: ContentHash([0; 32]),
            };
            envelope::seal(&canonical, &metadata, &keys, entropy)?
        }
    };
    Ok(sign_publication(
        signer,
        Draft {
            publication_id,
            kind: Kind::FeedPost,
            sequence: draft.sequence,
            published_at: draft.published_at,
            visibility,
            audience,
        },
        stored,
    )?)
}

/// Open a hosted post as a reader: verify the publication signature for the intended publisher, require a `feed-post`, open restricted content locally, decode the
/// embedded message under the reader's limits and check the three HP-09 bindings.
/// # Errors
/// `Invalid` when the publication fails verification, is not a feed post, its message is malformed or any binding differs; `NotAvailable` when it is restricted and the
/// reader holds no key that opens it (indistinguishable from unauthorized); `Limit` for a message above the reader's limits.
pub fn open_post(
    publication: &Publication,
    expected_publisher: IdentityId,
    opening: &Opening<'_>,
) -> Result<Post, Error> {
    tracing::trace!("Opening a hosted feed post");
    verify(publication, expected_publisher, opening.bounds)?;
    let metadata = &publication.metadata;
    if metadata.kind != Kind::FeedPost {
        return Err(Error::Invalid);
    }
    let canonical = match metadata.visibility {
        Visibility::Public => publication.content.clone(),
        Visibility::Restricted => {
            let (agreement, public_key) = opening.key.ok_or(Error::NotAvailable)?;
            envelope::open(&publication.content, metadata, agreement, &public_key)
                .map_err(|_| Error::NotAvailable)?
                .to_vec()
        }
    };
    let content = Content::decode(&canonical, &opening.limits)?;
    let bound = content.message_id == metadata.publication_id.0
        && content.publisher_id == metadata.publisher_id
        && content.published_at == metadata.published_at;
    if !bound {
        return Err(Error::Invalid);
    }
    Ok(Post {
        publication_id: metadata.publication_id,
        publisher: metadata.publisher_id,
        sequence: metadata.sequence,
        content,
        canonical,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::{
        cryptography::secrets::{Persistent, Secret},
        messaging::test_support::SequenceEntropy,
        public_feeds::{
            message::{Attachment, tests::wide},
            signing::tests::VectorPublisher,
        },
    };
    use zeroize::Zeroizing;

    /// The reader's X25519 public key for a private seed byte.
    pub(crate) fn key_of(n: u8) -> [u8; 32] {
        x25519_dalek::PublicKey::from(&x25519_dalek::StaticSecret::from([n; 32])).to_bytes()
    }

    /// The reader's private key holder for a seed byte.
    pub(crate) fn secret_of(n: u8) -> Secret<Persistent> {
        Secret::<Persistent>::new(Zeroizing::new([n; 32]))
    }

    /// A reader's opening with the default test bounds and limits.
    pub(crate) fn opening(key: Option<(&dyn PersistentAgreement, [u8; 32])>) -> Opening<'_> {
        Opening {
            bounds: Bounds {
                maximum_audience: 4,
                maximum_content_bytes: 16384,
            },
            limits: wide(),
            key,
        }
    }

    /// A draft of a public post.
    pub(crate) fn draft(body: &str, sequence: u64, at: u64, audience: Audience) -> PostDraft {
        PostDraft {
            body: body.into(),
            attachments: vec![],
            published_at: at,
            sequence,
            audience,
        }
    }

    // HP-09: the message ID is the publication ID, the publisher and time are the publication's, the content is exactly the canonical message bytes and a reader accepts it.
    #[test]
    fn a_public_post_binds_the_message_to_the_publication() {
        let publisher = VectorPublisher::new();
        let mut d = draft("hello", 4, 1000, Audience::Public);
        d.attachments =
            vec![Attachment::new("image/png", Some("a.png"), Some("alt"), vec![1, 2, 3]).unwrap()];
        let publication = build_post(&publisher, d, &wide(), &SequenceEntropy::new(1)).unwrap();
        let m = &publication.metadata;
        assert_eq!(
            (m.kind, m.sequence, m.published_at),
            (Kind::FeedPost, 4, 1000)
        );
        let post = open_post(&publication, publisher.identity(), &opening(None)).unwrap();
        assert_eq!(post.canonical, publication.content);
        assert_eq!(post.content.message_id, m.publication_id.0);
        assert_eq!(post.content.publisher_id, publisher.identity());
        assert_eq!(post.content.attachments[0].data, vec![1, 2, 3]);
        assert_eq!((post.sequence, post.publication_id), (4, m.publication_id));
    }

    // HP-09: a post whose message ID, publisher or time differs from the publication's is invalid even though the publication signature is genuine.
    #[test]
    fn a_mismatching_binding_makes_the_post_invalid() {
        use crate::modules::hosted_publications::signing::sign_publication;
        let publisher = VectorPublisher::new();
        let signed_with = |message_id: [u8; 32], publisher_id: IdentityId, content_time: u64| {
            let canonical = Content {
                message_id,
                publisher_id,
                published_at: content_time,
                body: "x".into(),
                attachments: vec![],
            }
            .canonical_bytes(&wide())
            .unwrap();
            sign_publication(
                &publisher,
                Draft {
                    publication_id: PublicationId([7; 32]),
                    kind: Kind::FeedPost,
                    sequence: 1,
                    published_at: 500,
                    visibility: Visibility::Public,
                    audience: vec![],
                },
                canonical,
            )
            .unwrap()
        };
        let me = publisher.identity();
        let good = signed_with([7; 32], me, 500);
        assert!(open_post(&good, me, &opening(None)).is_ok());
        for (name, bad) in [
            ("message id", signed_with([8; 32], me, 500)),
            ("publisher", signed_with([7; 32], IdentityId([9; 32]), 500)),
            ("time", signed_with([7; 32], me, 501)),
        ] {
            assert_eq!(
                open_post(&bad, me, &opening(None)),
                Err(Error::Invalid),
                "{name}"
            );
        }
    }

    // A post is refused when the publication fails verification, belongs to another publisher, is not a feed post, has a malformed or oversized message or has trailing bytes.
    #[test]
    fn invalid_publications_and_messages_are_refused() {
        use crate::modules::hosted_publications::signing::sign_publication;
        let publisher = VectorPublisher::new();
        let me = publisher.identity();
        let good = build_post(
            &publisher,
            draft("hi", 1, 5, Audience::Public),
            &wide(),
            &SequenceEntropy::new(1),
        )
        .unwrap();
        let mut tampered = good.clone();
        tampered.publisher_signature.0[0] ^= 1;
        assert_eq!(
            open_post(&tampered, me, &opening(None)),
            Err(Error::Invalid)
        );
        assert_eq!(
            open_post(&good, IdentityId([3; 32]), &opening(None)),
            Err(Error::Invalid)
        );
        let signed = |kind: Kind, content: Vec<u8>| {
            sign_publication(
                &publisher,
                Draft {
                    publication_id: good.metadata.publication_id,
                    kind,
                    sequence: 1,
                    published_at: 5,
                    visibility: Visibility::Public,
                    audience: vec![],
                },
                content,
            )
            .unwrap()
        };
        assert_eq!(
            open_post(
                &signed(Kind::Page, good.content.clone()),
                me,
                &opening(None)
            ),
            Err(Error::Invalid)
        );
        let mut trailing = good.content.clone();
        trailing.push(0);
        assert_eq!(
            open_post(&signed(Kind::FeedPost, trailing), me, &opening(None)),
            Err(Error::Invalid)
        );
        assert!(
            open_post(
                &signed(Kind::FeedPost, b"not a message".to_vec()),
                me,
                &opening(None)
            )
            .is_err()
        );
        let mut tight = opening(None);
        tight.limits.maximum_body_bytes = 1;
        assert_eq!(open_post(&good, me, &tight), Err(Error::Limit));
    }

    // Building refuses an invalid message, an empty restricted audience and missing randomness or signing key, and a restricted post is not readable as plaintext.
    #[test]
    fn building_validates_and_restricted_posts_are_encrypted() {
        let publisher = VectorPublisher::new();
        assert_eq!(
            build_post(
                &publisher,
                draft("", 1, 1, Audience::Public),
                &wide(),
                &SequenceEntropy::new(1)
            )
            .err(),
            Some(Error::Invalid)
        );
        let entropy = SequenceEntropy::new(1);
        entropy.fail();
        assert_eq!(
            build_post(
                &publisher,
                draft("x", 1, 1, Audience::Public),
                &wide(),
                &entropy
            )
            .err(),
            Some(Error::Unavailable)
        );
        assert!(
            build_post(
                &publisher,
                draft("x", 1, 1, Audience::Restricted(vec![])),
                &wide(),
                &SequenceEntropy::new(1)
            )
            .is_err()
        );
        let readers = vec![
            (IdentityId([1; 32]), key_of(1)),
            (IdentityId([2; 32]), key_of(2)),
        ];
        let publication = build_post(
            &publisher,
            draft("secret words", 2, 9, Audience::Restricted(readers)),
            &wide(),
            &SequenceEntropy::new(1),
        )
        .unwrap();
        assert_eq!(publication.metadata.visibility, Visibility::Restricted);
        assert_eq!(
            publication.metadata.audience,
            vec![IdentityId([1; 32]), IdentityId([2; 32])]
        );
        assert!(!publication.content.windows(6).any(|w| w == b"secret"));
    }

    // Restricted posts open only for an audience member who holds the key; no key, another key and a changed publication metadata all fail without plaintext.
    #[test]
    fn restricted_posts_open_only_for_the_audience() {
        let publisher = VectorPublisher::new();
        let me = publisher.identity();
        let readers = vec![
            (IdentityId([1; 32]), key_of(1)),
            (IdentityId([2; 32]), key_of(2)),
        ];
        let publication = build_post(
            &publisher,
            draft("secret words", 2, 9, Audience::Restricted(readers)),
            &wide(),
            &SequenceEntropy::new(1),
        )
        .unwrap();
        let (one, two, stranger) = (secret_of(1), secret_of(2), secret_of(3));
        for (secret, public) in [(&one, key_of(1)), (&two, key_of(2))] {
            let post = open_post(&publication, me, &opening(Some((secret, public)))).unwrap();
            assert_eq!(post.content.body, "secret words");
        }
        assert_eq!(
            open_post(&publication, me, &opening(None)),
            Err(Error::NotAvailable)
        );
        assert_eq!(
            open_post(&publication, me, &opening(Some((&stranger, key_of(3))))),
            Err(Error::NotAvailable)
        );
        assert_eq!(
            open_post(&publication, me, &opening(Some((&stranger, key_of(1))))),
            Err(Error::NotAvailable)
        );
        // Changing the signed sequence breaks the publication signature before any decryption.
        let mut moved = publication.clone();
        moved.metadata.sequence += 1;
        assert_eq!(
            open_post(&moved, me, &opening(Some((&one, key_of(1))))),
            Err(Error::Invalid)
        );
    }
}
