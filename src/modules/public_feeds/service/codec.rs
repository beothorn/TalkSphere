//! Typed `read` requests and outputs of the feed service and their logical values.
//!
//! Callers: the provider adapter, the requester client and the reader. The request is `{operation, selector, fromInclusive?, toExclusive?,
//! beforePublishedAt?, beforeMessageId?, limit}` and the output `{operation, selector, messages, more, price}`; every message carries the calculated `messageHash`
//! next to its signed fields. Fields have exact logical types and lengths, an unknown field is ignored (compatible extension) and duplicates, wrong types and a
//! known field used with the wrong selector are invalid. Wire encoding belongs to Peer Protocol; this module only converts to and from logical values.
use crate::modules::{
    identity::api::IdentityId,
    public_feeds::{
        error::Error,
        message::{Attachment, Content, Message},
        selector::ReadRequest,
    },
    services::value::Value,
};

/// A decoded `read` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOutput {
    /// The selector name echoed from the request.
    pub selector: String,
    /// The complete messages, newest first.
    pub messages: Vec<Message>,
    /// The provider's claim that another matching message followed.
    pub more: bool,
    /// The credits charged.
    pub price: u64,
}

/// Decode a request value.
/// # Errors
/// `Invalid` for a non-object, duplicate names, a missing or wrongly typed field, an operation other than `read` or a selector-field combination that breaks the
/// rules; `Unsupported` for an unknown selector.
pub fn parse_request(value: &Value) -> Result<ReadRequest, Error> {
    tracing::trace!("Decoding a feed read request");
    let fields = Fields::new(value)?;
    if fields.text("operation")? != "read" {
        return Err(Error::Invalid);
    }
    let before_id = fields.optional_bytes("beforeMessageId")?;
    ReadRequest::from_parts(
        fields.text("selector")?,
        fields.optional_u64("fromInclusive")?,
        fields.optional_u64("toExclusive")?,
        fields.optional_u64("beforePublishedAt")?,
        before_id,
        fields.u32("limit")?,
    )
}

/// Encode a request as the logical value a reader sends.
pub fn request_value(request: &ReadRequest) -> Value {
    tracing::trace!("Encoding a feed read request");
    use crate::modules::public_feeds::selector::Selector;
    let mut fields = vec![
        ("operation".to_string(), Value::String("read".into())),
        (
            "selector".to_string(),
            Value::String(request.selector.name().into()),
        ),
    ];
    match request.selector {
        Selector::Latest => {}
        Selector::Since { from_inclusive } => {
            fields.push(("fromInclusive".into(), Value::Uint64(from_inclusive)))
        }
        Selector::Interval {
            from_inclusive,
            to_exclusive,
        } => {
            fields.push(("fromInclusive".into(), Value::Uint64(from_inclusive)));
            fields.push(("toExclusive".into(), Value::Uint64(to_exclusive)));
        }
    }
    if let Some(cursor) = request.cursor {
        fields.push((
            "beforePublishedAt".into(),
            Value::Uint64(cursor.before_published_at),
        ));
        fields.push((
            "beforeMessageId".into(),
            Value::Bytes(cursor.before_message_id.to_vec()),
        ));
    }
    fields.push(("limit".into(), Value::Uint32(request.limit)));
    Value::Object(fields)
}

/// Decode an output value for the reader, checking only types and fixed lengths: signatures, hashes, ordering and limits belong to the check.
/// # Errors
/// `Invalid` for a malformed value, an operation other than `read`, a missing selector or an ID, key, hash or signature of the wrong length.
pub fn parse_output(value: &Value) -> Result<ReadOutput, Error> {
    tracing::trace!("Decoding a feed read output");
    let fields = Fields::new(value)?;
    if fields.text("operation")? != "read" {
        return Err(Error::Invalid);
    }
    let Some(Value::Array(items)) = fields.get("messages") else {
        return Err(Error::Invalid);
    };
    Ok(ReadOutput {
        selector: fields.text("selector")?.to_string(),
        messages: items
            .iter()
            .map(parse_message)
            .collect::<Result<Vec<_>, _>>()?,
        more: fields.bool("more")?,
        price: fields.u64("price")?,
    })
}

/// Encode an output as the logical value a provider returns.
pub fn output_value(output: &ReadOutput) -> Value {
    tracing::trace!("Encoding a feed read output");
    Value::Object(vec![
        ("operation".into(), Value::String("read".into())),
        ("selector".into(), Value::String(output.selector.clone())),
        (
            "messages".into(),
            Value::Array(output.messages.iter().map(message_value).collect()),
        ),
        ("more".into(), Value::Bool(output.more)),
        ("price".into(), Value::Uint64(output.price)),
    ])
}

/// Encode one message with its calculated hash.
pub fn message_value(message: &Message) -> Value {
    tracing::trace!("Encoding a feed message value");
    let c = &message.content;
    Value::Object(vec![
        ("messageId".into(), Value::Bytes(c.message_id.to_vec())),
        (
            "publisherId".into(),
            Value::Bytes(c.publisher_id.0.to_vec()),
        ),
        ("publishedAt".into(), Value::Uint64(c.published_at)),
        ("body".into(), Value::String(c.body.clone())),
        (
            "attachments".into(),
            Value::Array(c.attachments.iter().map(attachment_value).collect()),
        ),
        (
            "messageHash".into(),
            Value::Bytes(message.message_hash.to_vec()),
        ),
        (
            "publisherPublicKey".into(),
            Value::Bytes(message.publisher_public_key.to_vec()),
        ),
        (
            "publisherSignature".into(),
            Value::Bytes(message.publisher_signature.to_vec()),
        ),
    ])
}

// Encode one attachment, omitting absent optional strings.
fn attachment_value(a: &Attachment) -> Value {
    let mut fields = vec![("mediaType".to_string(), Value::String(a.media_type.clone()))];
    if let Some(name) = &a.file_name {
        fields.push(("fileName".into(), Value::String(name.clone())));
    }
    if let Some(alt) = &a.alt_text {
        fields.push(("altText".into(), Value::String(alt.clone())));
    }
    fields.push(("dataSize".into(), Value::Uint64(a.data_size)));
    fields.push(("dataHash".into(), Value::Bytes(a.data_hash.to_vec())));
    fields.push(("data".into(), Value::Bytes(a.data.clone())));
    Value::Object(fields)
}

/// Decode one message value; its signature and hash are *not* verified here.
/// # Errors
/// `Invalid` for a malformed value or a fixed-length field of the wrong length.
pub fn parse_message(value: &Value) -> Result<Message, Error> {
    tracing::trace!("Decoding a feed message value");
    let fields = Fields::new(value)?;
    let Some(Value::Array(items)) = fields.get("attachments") else {
        return Err(Error::Invalid);
    };
    Ok(Message {
        content: Content {
            message_id: fields.array("messageId")?,
            publisher_id: IdentityId(fields.array("publisherId")?),
            published_at: fields.u64("publishedAt")?,
            body: fields.text("body")?.to_string(),
            attachments: items
                .iter()
                .map(parse_attachment)
                .collect::<Result<Vec<_>, _>>()?,
        },
        publisher_public_key: fields.array("publisherPublicKey")?,
        publisher_signature: fields.array("publisherSignature")?,
        message_hash: fields.array("messageHash")?,
    })
}

// Decode one attachment value without judging its rules; the size and hash are checked later against the data.
fn parse_attachment(value: &Value) -> Result<Attachment, Error> {
    let fields = Fields::new(value)?;
    Ok(Attachment {
        media_type: fields.text("mediaType")?.to_string(),
        file_name: fields.optional_text("fileName")?,
        alt_text: fields.optional_text("altText")?,
        data_size: fields.u64("dataSize")?,
        data_hash: fields.array("dataHash")?,
        data: fields.bytes("data")?.to_vec(),
    })
}

// Typed read access to one object's fields, rejecting duplicates up front.
struct Fields<'a>(&'a [(String, Value)]);

impl<'a> Fields<'a> {
    fn new(value: &'a Value) -> Result<Self, Error> {
        let Value::Object(fields) = value else {
            return Err(Error::Invalid);
        };
        for (index, (name, _)) in fields.iter().enumerate() {
            if fields[..index].iter().any(|(other, _)| other == name) {
                return Err(Error::Invalid);
            }
        }
        Ok(Self(fields))
    }

    fn get(&self, name: &str) -> Option<&'a Value> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    fn text(&self, name: &str) -> Result<&'a str, Error> {
        match self.get(name) {
            Some(Value::String(s)) => Ok(s),
            _ => Err(Error::Invalid),
        }
    }

    fn optional_text(&self, name: &str) -> Result<Option<String>, Error> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(Error::Invalid),
        }
    }

    fn bytes(&self, name: &str) -> Result<&'a [u8], Error> {
        match self.get(name) {
            Some(Value::Bytes(b)) => Ok(b),
            _ => Err(Error::Invalid),
        }
    }

    fn optional_bytes(&self, name: &str) -> Result<Option<&'a [u8]>, Error> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Bytes(b)) => Ok(Some(b)),
            Some(_) => Err(Error::Invalid),
        }
    }

    fn array<const N: usize>(&self, name: &str) -> Result<[u8; N], Error> {
        self.bytes(name)?.try_into().map_err(|_| Error::Invalid)
    }

    fn u64(&self, name: &str) -> Result<u64, Error> {
        match self.get(name) {
            Some(Value::Uint64(n)) => Ok(*n),
            _ => Err(Error::Invalid),
        }
    }

    fn optional_u64(&self, name: &str) -> Result<Option<u64>, Error> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Uint64(n)) => Ok(Some(*n)),
            Some(_) => Err(Error::Invalid),
        }
    }

    fn u32(&self, name: &str) -> Result<u32, Error> {
        match self.get(name) {
            Some(Value::Uint32(n)) => Ok(*n),
            _ => Err(Error::Invalid),
        }
    }

    fn bool(&self, name: &str) -> Result<bool, Error> {
        match self.get(name) {
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(Error::Invalid),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The ordered members of one logical object, as an edit target.
    type Fields = Vec<(String, Value)>;
    use crate::modules::public_feeds::{
        selector::{Cursor, Selector},
        store::tests::message,
    };

    /// An output of the acceptance messages `[m3, m2]`.
    pub(crate) fn output() -> ReadOutput {
        ReadOutput {
            selector: "latest".into(),
            messages: vec![message(3, 101, "m3"), message(2, 100, "m2")],
            more: true,
            price: 3,
        }
    }

    // Requests and outputs survive encoding and decoding unchanged for every selector and cursor shape, and an unknown field is ignored.
    #[test]
    fn values_round_trip() {
        let requests = [
            ReadRequest::latest(2),
            ReadRequest {
                selector: Selector::Since {
                    from_inclusive: 101,
                },
                cursor: None,
                limit: 5,
            },
            ReadRequest {
                selector: Selector::Interval {
                    from_inclusive: 100,
                    to_exclusive: 101,
                },
                cursor: Some(Cursor {
                    before_published_at: 100,
                    before_message_id: [2; 32],
                }),
                limit: 1,
            },
        ];
        for request in requests {
            assert_eq!(parse_request(&request_value(&request)), Ok(request));
        }
        assert_eq!(parse_output(&output_value(&output())), Ok(output()));
        let Value::Object(mut fields) = request_value(&ReadRequest::latest(2)) else {
            unreachable!()
        };
        fields.push(("future".into(), Value::Bool(true)));
        assert_eq!(
            parse_request(&Value::Object(fields)),
            Ok(ReadRequest::latest(2))
        );
    }

    // PF-02: attachments keep their order and absent versus present-empty optional strings through the value form.
    #[test]
    fn attachments_round_trip_with_optional_presence() {
        let mut m = message(1, 1, "x");
        m.content.attachments = vec![
            Attachment::new("image/png", None, None, vec![1, 2]).unwrap(),
            Attachment::new("text/plain", Some(""), Some("alt"), vec![]).unwrap(),
        ];
        let back = parse_message(&message_value(&m)).unwrap();
        assert_eq!(back.content.attachments, m.content.attachments);
        assert_eq!(back.content.attachments[0].file_name, None);
        assert_eq!(back.content.attachments[1].file_name.as_deref(), Some(""));
    }

    // PF-07: a request with a missing or mistyped member, an unknown selector, a bound with the wrong selector, a lone cursor field, a short cursor ID, a signed or
    // 64-bit limit, another operation and duplicate names is rejected.
    #[test]
    fn malformed_requests_are_rejected() {
        let base = |edit: &dyn Fn(&mut Fields)| {
            let Value::Object(mut fields) = request_value(&ReadRequest::latest(2)) else {
                unreachable!()
            };
            edit(&mut fields);
            parse_request(&Value::Object(fields))
        };
        let set = |fields: &mut Vec<(String, Value)>, name: &str, value: Value| {
            fields.retain(|(n, _)| n != name);
            fields.push((name.to_string(), value));
        };
        assert_eq!(
            base(&|f| f.retain(|(n, _)| n != "limit")),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| f.retain(|(n, _)| n != "selector")),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| f.retain(|(n, _)| n != "operation")),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| set(f, "operation", Value::String("write".into()))),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| set(f, "selector", Value::String("oldest".into()))),
            Err(Error::Unsupported)
        );
        assert_eq!(
            base(&|f| set(f, "limit", Value::Uint64(2))),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| set(f, "limit", Value::Int32(2))),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| set(f, "fromInclusive", Value::Uint64(1))),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| set(f, "toExclusive", Value::Uint64(1))),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| set(f, "beforePublishedAt", Value::Uint64(1))),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| set(f, "beforeMessageId", Value::Bytes(vec![1; 32]))),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| {
                set(f, "beforePublishedAt", Value::Uint64(1));
                set(f, "beforeMessageId", Value::Bytes(vec![1; 31]));
            }),
            Err(Error::Invalid)
        );
        assert_eq!(
            base(&|f| set(f, "beforePublishedAt", Value::String("1".into()))),
            Err(Error::Invalid)
        );
        assert_eq!(base(&|f| f.push(f[0].clone())), Err(Error::Invalid));
        assert_eq!(parse_request(&Value::Bool(true)), Err(Error::Invalid));
    }

    // A malformed output (missing member, wrong type, short fixed-length field, non-array messages, duplicate names) is invalid; the selector is required.
    #[test]
    fn malformed_outputs_are_rejected() {
        let Value::Object(good) = output_value(&output()) else {
            unreachable!()
        };
        for name in ["operation", "selector", "messages", "more", "price"] {
            let without: Vec<_> = good.iter().filter(|(n, _)| n != name).cloned().collect();
            assert_eq!(
                parse_output(&Value::Object(without)),
                Err(Error::Invalid),
                "{name}"
            );
        }
        let edit = |name: &str, value: Value| {
            Value::Object(
                good.iter()
                    .map(|(n, v)| {
                        if n == name {
                            (n.clone(), value.clone())
                        } else {
                            (n.clone(), v.clone())
                        }
                    })
                    .collect(),
            )
        };
        assert_eq!(
            parse_output(&edit("messages", Value::Bool(true))),
            Err(Error::Invalid)
        );
        assert_eq!(
            parse_output(&edit("more", Value::Uint64(1))),
            Err(Error::Invalid)
        );
        assert_eq!(
            parse_output(&edit("price", Value::Bool(true))),
            Err(Error::Invalid)
        );
        assert_eq!(
            parse_output(&edit("operation", Value::String("write".into()))),
            Err(Error::Invalid)
        );
        let Value::Object(mut one) = message_value(&message(1, 1, "x")) else {
            unreachable!()
        };
        for name in [
            "messageId",
            "publisherId",
            "messageHash",
            "publisherPublicKey",
            "publisherSignature",
        ] {
            let mut short = one.clone();
            for (n, v) in short.iter_mut() {
                if n == name {
                    *v = Value::Bytes(vec![1; 5]);
                }
            }
            assert_eq!(
                parse_message(&Value::Object(short)),
                Err(Error::Invalid),
                "{name}"
            );
        }
        one.push(one[0].clone());
        assert_eq!(parse_message(&Value::Object(one)), Err(Error::Invalid));
        assert_eq!(parse_message(&Value::Bool(false)), Err(Error::Invalid));
    }
}
