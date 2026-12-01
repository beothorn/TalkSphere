//! JSON-line framing: complete messages out of arbitrary reads, parsed strictly.
//!
//! Callers: the session loop. A message is one UTF-8 JSON object followed by LF, at most 1048576 bytes before the LF and
//! at most 32 levels deep (CR2SE Node API "Framing and responses"). The decoder refuses an oversized line as soon as it
//! is known to be oversized, so a client cannot make the node buffer without bound. Duplicate object members, invalid
//! UTF-8, invalid JSON and a top-level value that is not an object are framing failures: the session closes, and no
//! request ID is guessed from the bad message.
use super::limits::{MAXIMUM_DEPTH, MAXIMUM_MESSAGE_BYTES};
use serde::de::{DeserializeSeed, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

/// Why a message stream must close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    /// A line exceeded the message limit.
    TooLarge,
    /// A line is not a valid message.
    Malformed,
}

/// Splits arbitrary reads into complete lines without unbounded buffering.
#[derive(Default)]
pub struct LineDecoder {
    pending: Vec<u8>,
}

impl LineDecoder {
    /// A decoder with nothing buffered.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `bytes` and return every line they complete, without the LF.
    /// # Errors
    /// `TooLarge` when a line exceeds the message limit; the stream must close.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, Framing> {
        let mut lines = Vec::new();
        for chunk in bytes.split_inclusive(|b| *b == b'\n') {
            let (body, complete) = match chunk.strip_suffix(b"\n") {
                Some(body) => (body, true),
                None => (chunk, false),
            };
            if self.pending.len() + body.len() > MAXIMUM_MESSAGE_BYTES {
                return Err(Framing::TooLarge);
            }
            self.pending.extend_from_slice(body);
            if complete {
                lines.push(std::mem::take(&mut self.pending));
            }
        }
        Ok(lines)
    }
}

/// Parse one line as a message object.
/// # Errors
/// `Malformed` for invalid UTF-8 or JSON, duplicate members at any depth, nesting deeper than 32 or a non-object.
pub fn parse(line: &[u8]) -> Result<Map<String, Value>, Framing> {
    let text = std::str::from_utf8(line).map_err(|_| Framing::Malformed)?;
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let value = Strict { depth: 1 }
        .deserialize(&mut deserializer)
        .map_err(|_| Framing::Malformed)?;
    deserializer.end().map_err(|_| Framing::Malformed)?;
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(Framing::Malformed),
    }
}

// A JSON value refusing duplicate members and counting depth; `depth` is the depth of the value being read.
struct Strict {
    depth: usize,
}

impl<'de> DeserializeSeed<'de> for Strict {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Strict {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Value, E> {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("number"))
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }

    fn visit_string<E>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    // With exact numbers enabled, serde_json hands every number over as a one-member map; keep it as a number.
    // Depth counts containers only, so a number (a map to serde) is checked as the leaf it is.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut out = Map::new();
        let mut first = true;
        while let Some(key) = map.next_key::<String>()? {
            if first && key == NUMBER_TOKEN {
                let text: String = map.next_value()?;
                let number: serde_json::Number =
                    text.parse().map_err(|_| A::Error::custom("number"))?;
                return Ok(Value::Number(number));
            }
            if first && self.depth > MAXIMUM_DEPTH {
                return Err(A::Error::custom("too deep"));
            }
            first = false;
            let value = map.next_value_seed(Strict {
                depth: self.depth + 1,
            })?;
            if out.insert(key, value).is_some() {
                return Err(A::Error::custom("duplicate member"));
            }
        }
        if first && self.depth > MAXIMUM_DEPTH {
            return Err(A::Error::custom("too deep"));
        }
        Ok(Value::Object(out))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        if self.depth > MAXIMUM_DEPTH {
            return Err(A::Error::custom("too deep"));
        }
        let mut out = Vec::new();
        while let Some(value) = seq.next_element_seed(Strict {
            depth: self.depth + 1,
        })? {
            out.push(value);
        }
        Ok(Value::Array(out))
    }
}

// The private member name serde_json uses for exact numbers (feature `arbitrary_precision`).
const NUMBER_TOKEN: &str = "$serde_json::private::Number";

#[cfg(test)]
mod tests {
    use super::*;

    // A message split at every byte, including inside a multi-byte character, comes out once and whole; several messages
    // in one read come out in order.
    #[test]
    fn lines_are_reassembled_from_any_split() {
        let message = "{\"id\":\"é1\",\"operation\":\"x\"}\n".as_bytes();
        for split in 0..=message.len() {
            let mut decoder = LineDecoder::new();
            let mut lines = decoder.push(&message[..split]).unwrap();
            lines.extend(decoder.push(&message[split..]).unwrap());
            assert_eq!(
                lines,
                vec![message[..message.len() - 1].to_vec()],
                "{split}"
            );
            assert_eq!(parse(&lines[0]).unwrap()["id"], "é1");
        }
        let mut decoder = LineDecoder::new();
        assert_eq!(decoder.push(b"{}\n{\"a\":1}\n{").unwrap().len(), 2);
    }

    // A line of exactly the limit is accepted and one byte more refused, even across reads; numbers stay exact.
    #[test]
    fn the_message_limit_is_exact() {
        let padding = MAXIMUM_MESSAGE_BYTES - "{\"p\":\"\"}".len();
        let exact = format!("{{\"p\":\"{}\"}}", "x".repeat(padding));
        assert_eq!(exact.len(), MAXIMUM_MESSAGE_BYTES);
        let mut decoder = LineDecoder::new();
        assert_eq!(decoder.push(exact.as_bytes()).unwrap().len(), 0);
        assert_eq!(decoder.push(b"\n").unwrap().len(), 1);
        let mut decoder = LineDecoder::new();
        decoder.push(exact.as_bytes()).unwrap();
        assert_eq!(decoder.push(b"x"), Err(Framing::TooLarge));
        let number = parse(b"{\"n\":18446744073709551615,\"f\":1.50}").unwrap();
        assert_eq!(number["n"].to_string(), "18446744073709551615");
        assert_eq!(number["f"].to_string(), "1.50");
    }

    // Invalid UTF-8, invalid JSON, trailing data, duplicate members at any depth, depth 33 and non-objects are malformed;
    // depth 32 is accepted.
    #[test]
    fn malformed_messages_are_refused() {
        let nest = |depth: usize| format!("{}{}", "[".repeat(depth - 1), "]".repeat(depth - 1));
        let at = |depth: usize| format!("{{\"a\":{}}}", nest(depth));
        assert!(parse(at(32).as_bytes()).is_ok());
        assert_eq!(parse(at(33).as_bytes()), Err(Framing::Malformed));
        for bad in [
            &b"{\"a\":\xff}"[..],
            b"{\"a\":",
            b"{} {}",
            b"{\"a\":1,\"a\":2}",
            b"{\"b\":{\"a\":1,\"a\":1}}",
            b"[1]",
            b"\"x\"",
        ] {
            assert_eq!(
                parse(bad),
                Err(Framing::Malformed),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
    }
}
