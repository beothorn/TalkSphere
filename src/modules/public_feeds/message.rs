//! Feed messages, attachments and their canonical bytes (specification sections 2 to 5).
//!
//! Callers: signing, the feed store, the read service, the reader's verification and hosted feed posts. A [`Content`] holds exactly the signed fields of a
//! message; a [`Message`] adds the publisher's key, the signature and the calculated hash. The canonical bytes use big-endian lengths, a one-byte
//! presence tag for optional strings and the attachments in order, so independent implementations compute identical hashes. Encoding checks every
//! rule first, and decoding checks each length against the bytes that remain *before* allocating, so a hostile length can never size an allocation.
//! Nothing here interprets text or attachment bytes: they are untrusted data.
use super::{error::Error, terms::Limits};
use crate::modules::{cryptography::primitives::hash, identity::api::IdentityId};

/// Bytes of a message ID, publisher ID, public key and attachment hash.
pub const ID_BYTES: usize = 32;
/// The exact ASCII prefix of canonical message bytes.
pub const MESSAGE_PREFIX: &[u8] = b"CR2SE-OPEN-SOCIAL-MESSAGE-V1";
/// The exact ASCII prefix of canonical attachment bytes.
pub const ATTACHMENT_PREFIX: &[u8] = b"CR2SE-OPEN-SOCIAL-ATTACHMENT-V1";

/// One immutable byte string carried by a message, with its untrusted labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// Lowercase parameter-free `type/subtype` label of the bytes.
    pub media_type: String,
    /// Optional display suggestion; never a path.
    pub file_name: Option<String>,
    /// Optional plain-text description.
    pub alt_text: Option<String>,
    /// The exact number of bytes in `data`.
    pub data_size: u64,
    /// SHA-256 of `data`.
    pub data_hash: [u8; 32],
    /// The complete attachment bytes.
    pub data: Vec<u8>,
}

impl Attachment {
    /// Build an attachment from its labels and bytes, calculating `data_size` and `data_hash`.
    /// # Errors
    /// `Invalid` for a media type or file name that breaks the rules; `Limit` when the data is too large to hash.
    pub fn new(
        media_type: &str,
        file_name: Option<&str>,
        alt_text: Option<&str>,
        data: Vec<u8>,
    ) -> Result<Self, Error> {
        tracing::trace!("Building a feed attachment");
        let attachment = Self {
            media_type: media_type.to_string(),
            file_name: file_name.map(str::to_string),
            alt_text: alt_text.map(str::to_string),
            data_size: data.len() as u64,
            data_hash: hash::sha256(&data, data.len()).map_err(|_| Error::Limit)?,
            data,
        };
        attachment.validate()?;
        Ok(attachment)
    }

    /// Check the media type, the file name and the size and hash against the data.
    /// # Errors
    /// `Invalid` for the first rule that fails; `Limit` when the data is too large to hash.
    pub fn validate(&self) -> Result<(), Error> {
        tracing::trace!("Validating a feed attachment");
        if !valid_media_type(&self.media_type)
            || self
                .file_name
                .as_deref()
                .is_some_and(|name| name.contains(['\0', '/', '\\']))
            || self.data_size != self.data.len() as u64
        {
            return Err(Error::Invalid);
        }
        let actual = hash::sha256(&self.data, self.data.len()).map_err(|_| Error::Limit)?;
        if actual != self.data_hash {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

impl Attachment {
    /// A file name that is safe to show: the suggested name without control characters, bidirectional overrides and path separators, at most 128 bytes, or `attachment` when
    /// nothing usable remains (an absent, empty, `.` or `..` name). It is a display suggestion and must still never be joined to a filesystem path as is.
    pub fn display_name(&self) -> String {
        tracing::trace!("Sanitizing an attachment file name for display");
        let cleaned: String = self
            .file_name
            .as_deref()
            .unwrap_or("")
            .chars()
            .filter(|c| {
                !c.is_control()
                    && !matches!(c, '/' | '\\' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            .collect();
        let mut shown = cleaned.trim().to_string();
        while shown.len() > 128 {
            shown.pop();
        }
        if matches!(shown.as_str(), "" | "." | "..") {
            return "attachment".to_string();
        }
        shown
    }
}

/// The signed fields of one message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// Publisher-generated random identifier, unique per publisher.
    pub message_id: [u8; 32],
    /// The feed owner's CR2SE ID.
    pub publisher_id: IdentityId,
    /// The publisher's claimed publication time in Unix seconds; not a trusted clock.
    pub published_at: u64,
    /// Plain Unicode text.
    pub body: String,
    /// Ordered attachments; their order is signed.
    pub attachments: Vec<Attachment>,
}

/// A complete signed message as stored and returned by a feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The signed fields.
    pub content: Content,
    /// The publisher's Ed25519 public key; its CR2SE ID must equal `content.publisher_id`.
    pub publisher_public_key: [u8; 32],
    /// The publisher's signature over the message signing bytes.
    pub publisher_signature: [u8; 64],
    /// SHA-256 of the canonical message bytes; a convenience value readers recalculate.
    pub message_hash: [u8; 32],
}

impl Content {
    /// Check the structure against the limits: the body and attachment rules, the empty-body rule and the message size.
    /// # Errors
    /// `Invalid` for an empty body without attachments or a broken attachment; `Limit` for a body, attachment count, attachment or message above `limits`.
    pub fn validate(&self, limits: &Limits) -> Result<(), Error> {
        tracing::trace!("Validating feed message content");
        if self.body.is_empty() && self.attachments.is_empty() {
            return Err(Error::Invalid);
        }
        if self.body.len() as u64 > limits.maximum_body_bytes
            || self.attachments.len() as u64 > u64::from(limits.maximum_attachments_per_message)
            || u32::try_from(self.attachments.len()).is_err()
        {
            return Err(Error::Limit);
        }
        for attachment in &self.attachments {
            attachment.validate()?;
            if attachment.data_size > limits.maximum_attachment_bytes {
                return Err(Error::Limit);
            }
        }
        if self.canonical_len()? > limits.maximum_message_bytes {
            return Err(Error::Limit);
        }
        Ok(())
    }

    /// The exact canonical message length in bytes, calculated with checked arithmetic.
    /// # Errors
    /// `Limit` when the length does not fit `uint64`.
    pub fn canonical_len(&self) -> Result<u64, Error> {
        tracing::trace!("Calculating a canonical message length");
        let mut total = (MESSAGE_PREFIX.len() + 32 + 32 + 8 + 8 + 4) as u64;
        total = total
            .checked_add(self.body.len() as u64)
            .ok_or(Error::Limit)?;
        for attachment in &self.attachments {
            let optional = |text: &Option<String>| 1 + text.as_ref().map_or(0, |t| 8 + t.len());
            let fixed = ATTACHMENT_PREFIX.len()
                + 8
                + attachment.media_type.len()
                + optional(&attachment.file_name)
                + optional(&attachment.alt_text)
                + 8
                + 32;
            total = total
                .checked_add(fixed as u64)
                .and_then(|n| n.checked_add(attachment.data.len() as u64))
                .ok_or(Error::Limit)?;
        }
        Ok(total)
    }

    /// The canonical message bytes of this content, checked against `limits` first.
    /// # Errors
    /// As [`Content::validate`].
    pub fn canonical_bytes(&self, limits: &Limits) -> Result<Vec<u8>, Error> {
        tracing::trace!("Encoding canonical feed message bytes");
        self.validate(limits)?;
        let mut out =
            Vec::with_capacity(usize::try_from(self.canonical_len()?).map_err(|_| Error::Limit)?);
        out.extend_from_slice(MESSAGE_PREFIX);
        out.extend_from_slice(&self.message_id);
        out.extend_from_slice(&self.publisher_id.0);
        out.extend_from_slice(&self.published_at.to_be_bytes());
        put_text(&mut out, &self.body);
        out.extend_from_slice(&(self.attachments.len() as u32).to_be_bytes());
        for attachment in &self.attachments {
            out.extend_from_slice(ATTACHMENT_PREFIX);
            put_text(&mut out, &attachment.media_type);
            put_optional(&mut out, attachment.file_name.as_deref());
            put_optional(&mut out, attachment.alt_text.as_deref());
            out.extend_from_slice(&attachment.data_size.to_be_bytes());
            out.extend_from_slice(&attachment.data_hash);
            out.extend_from_slice(&attachment.data);
        }
        Ok(out)
    }

    /// Decode canonical message bytes, validating every rule against `limits`.
    /// # Errors
    /// `Invalid` for a wrong prefix, truncation, trailing bytes, invalid UTF-8, a bad media type or file name, a size or hash that disagrees with the data,
    /// an optional-string tag other than 0 or 1, or an empty body without attachments; `Limit` for any value above `limits`.
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self, Error> {
        tracing::trace!("Decoding canonical feed message bytes");
        if bytes.len() as u64 > limits.maximum_message_bytes {
            return Err(Error::Limit);
        }
        let mut reader = Reader(bytes);
        reader.expect(MESSAGE_PREFIX)?;
        let message_id = reader.array()?;
        let publisher_id = IdentityId(reader.array()?);
        let published_at = u64::from_be_bytes(reader.array()?);
        let body = reader.text(limits.maximum_body_bytes)?;
        let count = u32::from_be_bytes(reader.array()?);
        if u64::from(count) > u64::from(limits.maximum_attachments_per_message) {
            return Err(Error::Limit);
        }
        let mut attachments = Vec::new();
        for _ in 0..count {
            reader.expect(ATTACHMENT_PREFIX)?;
            let media_type = reader.text(255)?;
            let file_name = reader.optional(limits.maximum_message_bytes)?;
            let alt_text = reader.optional(limits.maximum_message_bytes)?;
            let data_size = u64::from_be_bytes(reader.array()?);
            let data_hash = reader.array()?;
            if data_size > limits.maximum_attachment_bytes {
                return Err(Error::Limit);
            }
            let data = reader.take(data_size)?.to_vec();
            attachments.push(Attachment {
                media_type,
                file_name,
                alt_text,
                data_size,
                data_hash,
                data,
            });
        }
        if !reader.0.is_empty() {
            return Err(Error::Invalid);
        }
        let content = Self {
            message_id,
            publisher_id,
            published_at,
            body,
            attachments,
        };
        content.validate(limits)?;
        Ok(content)
    }
}

/// Whether `text` is a valid attachment media type: 3 to 255 bytes of exactly `token "/" token` over `a-z 0-9 ! # $ & ^ _ . + -`.
pub fn valid_media_type(text: &str) -> bool {
    tracing::trace!("Checking an attachment media type");
    let token = |t: &str| {
        !t.is_empty()
            && t.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"!#$&^_.+-".contains(&b))
    };
    (3..=255).contains(&text.len())
        && text
            .split_once('/')
            .is_some_and(|(kind, subtype)| token(kind) && token(subtype))
}

// Append a length-prefixed UTF-8 string.
fn put_text(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as u64).to_be_bytes());
    out.extend_from_slice(text.as_bytes());
}

// Append an optional string: tag 0 when absent, otherwise tag 1 and the length-prefixed text.
fn put_optional(out: &mut Vec<u8>, text: Option<&str>) {
    match text {
        None => out.push(0),
        Some(text) => {
            out.push(1);
            put_text(out, text);
        }
    }
}

// A cursor over the remaining bytes that checks every length before taking or allocating.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    // Take exactly `count` bytes, failing when fewer remain.
    fn take(&mut self, count: u64) -> Result<&'a [u8], Error> {
        let count = usize::try_from(count).map_err(|_| Error::Invalid)?;
        if count > self.0.len() {
            return Err(Error::Invalid);
        }
        let (head, tail) = self.0.split_at(count);
        self.0 = tail;
        Ok(head)
    }

    // Take a fixed-size array.
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N as u64)?.try_into().map_err(|_| Error::Invalid)
    }

    // Require an exact byte prefix.
    fn expect(&mut self, expected: &[u8]) -> Result<(), Error> {
        if self.take(expected.len() as u64)? == expected {
            Ok(())
        } else {
            Err(Error::Invalid)
        }
    }

    // A length-prefixed string no longer than `maximum` bytes, which must be valid UTF-8.
    fn text(&mut self, maximum: u64) -> Result<String, Error> {
        let length = u64::from_be_bytes(self.array()?);
        if length > maximum {
            return Err(Error::Limit);
        }
        String::from_utf8(self.take(length)?.to_vec()).map_err(|_| Error::Invalid)
    }

    // An optional string with a strict 0 or 1 presence tag.
    fn optional(&mut self, maximum: u64) -> Result<Option<String>, Error> {
        match self.take(1)?[0] {
            0 => Ok(None),
            1 => self.text(maximum).map(Some),
            _ => Err(Error::Invalid),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modules::public_feeds::vectors::{Vector, vectors};

    /// Wide limits that never interfere with a structural test.
    pub(crate) fn wide() -> Limits {
        Limits {
            maximum_results: 10,
            maximum_attachments_per_message: 8,
            maximum_body_bytes: 1 << 16,
            maximum_attachment_bytes: 1 << 14,
            maximum_message_bytes: 1 << 14,
            maximum_response_bytes: 1 << 15,
        }
    }

    // Build the content of a vector exactly as the independent generator described it.
    pub(crate) fn content_of(v: &Vector, publisher: [u8; 32], id: [u8; 32]) -> Content {
        Content {
            message_id: id,
            publisher_id: IdentityId(publisher),
            published_at: v.published_at,
            body: v.body.clone(),
            attachments: v
                .attachments
                .iter()
                .map(|a| {
                    Attachment::new(
                        &a.media_type,
                        a.file_name.as_deref(),
                        a.alt_text.as_deref(),
                        a.data.clone(),
                    )
                    .unwrap()
                })
                .collect(),
        }
    }

    // PF-01/PF-02: the encoder reproduces the independently generated canonical bytes (including the specification's own vector), and decoding them returns
    // the same content.
    #[test]
    fn canonical_bytes_match_the_independent_vectors() {
        let all = vectors();
        for (name, v) in all.messages() {
            let content = content_of(v, all.publisher_id, all.message_id);
            let bytes = content.canonical_bytes(&wide()).unwrap();
            assert_eq!(bytes, v.canonical_bytes, "{name}");
            assert_eq!(Content::decode(&bytes, &wide()).unwrap(), content, "{name}");
            assert_eq!(content.canonical_len().unwrap(), bytes.len() as u64);
        }
        assert_eq!(
            vectors().pf01.canonical_bytes.len(),
            MESSAGE_PREFIX.len() + 32 + 32 + 8 + 8 + 2 + 4
        );
    }

    // PF-02: length prefixes count UTF-8 bytes, so a multibyte body is longer in bytes than in characters and the prefix says so.
    #[test]
    fn multibyte_text_is_prefixed_by_its_utf8_length() {
        let all = vectors();
        let v = &all.pf02;
        assert!(v.body.len() > v.body.chars().count());
        let offset = MESSAGE_PREFIX.len() + 32 + 32 + 8;
        let prefix = u64::from_be_bytes(v.canonical_bytes[offset..offset + 8].try_into().unwrap());
        assert_eq!(prefix, v.body.len() as u64);
    }

    // PF-02: a reordered attachment list, an altered alt text, and an absent versus a present-empty file name each give different canonical bytes.
    #[test]
    fn order_alt_text_and_optional_presence_change_the_bytes() {
        let all = vectors();
        let distinct = [
            &all.pf02.canonical_bytes,
            &all.pf02_reordered.canonical_bytes,
            &all.pf02_altered_alt.canonical_bytes,
        ];
        assert_ne!(distinct[0], distinct[1]);
        assert_ne!(distinct[0], distinct[2]);
        assert_ne!(
            all.absent_file_name.canonical_bytes,
            all.empty_file_name.canonical_bytes
        );
        let absent = content_of(&all.absent_file_name, all.publisher_id, all.message_id);
        let empty = content_of(&all.empty_file_name, all.publisher_id, all.message_id);
        assert_eq!(absent.attachments[0].file_name, None);
        assert_eq!(empty.attachments[0].file_name.as_deref(), Some(""));
        assert_ne!(absent, empty);
    }

    // The decoder refuses trailing bytes, truncation at every position, a wrong prefix, an invalid presence tag and invalid UTF-8.
    #[test]
    fn malformed_canonical_bytes_are_rejected() {
        let all = vectors();
        let good = all.pf02.canonical_bytes.clone();
        assert!(Content::decode(&good, &wide()).is_ok());
        let mut trailing = good.clone();
        trailing.push(0);
        assert_eq!(Content::decode(&trailing, &wide()), Err(Error::Invalid));
        for cut in 0..good.len() {
            assert!(Content::decode(&good[..cut], &wide()).is_err(), "cut {cut}");
        }
        let mut prefix = good.clone();
        prefix[0] ^= 1;
        assert_eq!(Content::decode(&prefix, &wide()), Err(Error::Invalid));
        // The first attachment's file name tag sits after its prefix and media type.
        let tag = MESSAGE_PREFIX.len()
            + 32
            + 32
            + 8
            + 8
            + all.pf02.body.len()
            + 4
            + ATTACHMENT_PREFIX.len()
            + 8
            + "image/png".len();
        let mut bad_tag = good.clone();
        assert_eq!(bad_tag[tag], 1);
        bad_tag[tag] = 2;
        assert_eq!(Content::decode(&bad_tag, &wide()), Err(Error::Invalid));
        let body_at = MESSAGE_PREFIX.len() + 32 + 32 + 8 + 8;
        let mut bad_utf8 = good.clone();
        bad_utf8[body_at] = 0xff;
        assert_eq!(Content::decode(&bad_utf8, &wide()), Err(Error::Invalid));
    }

    // A declared length larger than the remaining bytes fails without allocating that length, even for a length near the end of uint64.
    #[test]
    fn hostile_lengths_do_not_allocate() {
        let all = vectors();
        let mut bytes = all.pf01.canonical_bytes.clone();
        let at = MESSAGE_PREFIX.len() + 32 + 32 + 8;
        bytes[at..at + 8].copy_from_slice(&u64::MAX.to_be_bytes());
        assert_eq!(Content::decode(&bytes, &wide()), Err(Error::Limit));
        let mut limits = wide();
        limits.maximum_body_bytes = u64::MAX;
        assert_eq!(Content::decode(&bytes, &limits), Err(Error::Invalid));
        // A huge attachment count is refused by the limit before any attachment is read.
        let mut many = all.pf01.canonical_bytes.clone();
        let count_at = many.len() - 4;
        many[count_at..].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(Content::decode(&many, &wide()), Err(Error::Limit));
        // A huge attachment size is refused by the limit.
        let mut big = all.pf02.canonical_bytes.clone();
        let size_at = big.len() - 3 - 32 - 8;
        big[size_at..size_at + 8].copy_from_slice(&u64::MAX.to_be_bytes());
        assert_eq!(Content::decode(&big, &wide()), Err(Error::Limit));
    }

    // PF-03: media types follow the exact lowercase token grammar.
    #[test]
    fn media_types_are_exact() {
        for good in [
            "image/png",
            "a/b",
            "application/vnd.api+json",
            "text/x-c#",
            "audio/ogg",
            "x/y!#$&^_.+-",
        ] {
            assert!(valid_media_type(good), "{good}");
        }
        for bad in [
            "",
            "a/",
            "/b",
            "ab",
            "image",
            "Image/png",
            "image/PNG",
            "image/png; charset=utf-8",
            "image /png",
            "image/ png",
            "image/png\n",
            "a/b/c",
            "é/b",
            "image//png",
            &format!("a/{}", "b".repeat(254)),
        ] {
            assert!(!valid_media_type(bad), "{bad:?}");
        }
        assert!(valid_media_type(&format!("a/{}", "b".repeat(253))));
    }

    // PF-03: file names may not contain NUL, slash or reverse solidus, and an attachment's size and hash must equal its data.
    #[test]
    fn attachment_rules_are_enforced() {
        for name in ["a/b", "a\\b", "a\0b", "/"] {
            assert_eq!(
                Attachment::new("image/png", Some(name), None, vec![1]),
                Err(Error::Invalid),
                "{name:?}"
            );
        }
        assert!(Attachment::new("image/png", Some(""), None, vec![]).is_ok());
        assert!(Attachment::new("image/png", Some("é.png"), Some("alt"), vec![1]).is_ok());
        let mut a = Attachment::new("image/png", None, None, vec![1, 2]).unwrap();
        a.data_size = 3;
        assert_eq!(a.validate(), Err(Error::Invalid));
        a.data_size = 2;
        a.data_hash[0] ^= 1;
        assert_eq!(a.validate(), Err(Error::Invalid));
    }

    // PF-03: an empty body needs an attachment; each limit is checked at, below and above its boundary.
    #[test]
    fn content_limits_are_enforced() {
        let all = vectors();
        let base = content_of(&all.pf02, all.publisher_id, all.message_id);
        let mut empty = base.clone();
        empty.body.clear();
        assert!(empty.validate(&wide()).is_ok());
        empty.attachments.clear();
        assert_eq!(empty.validate(&wide()), Err(Error::Invalid));
        let exact = base.canonical_len().unwrap();
        let mut limits = wide();
        limits.maximum_message_bytes = exact;
        assert!(base.validate(&limits).is_ok());
        limits.maximum_message_bytes = exact - 1;
        assert_eq!(base.validate(&limits), Err(Error::Limit));
        let mut limits = wide();
        limits.maximum_attachments_per_message = 1;
        assert_eq!(base.validate(&limits), Err(Error::Limit));
        limits.maximum_attachments_per_message = 2;
        assert!(base.validate(&limits).is_ok());
        let mut limits = wide();
        limits.maximum_body_bytes = base.body.len() as u64 - 1;
        assert_eq!(base.validate(&limits), Err(Error::Limit));
        let mut limits = wide();
        limits.maximum_attachment_bytes = 2;
        assert_eq!(base.validate(&limits), Err(Error::Limit));
    }
}
