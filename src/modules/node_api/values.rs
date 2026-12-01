//! Translation between the API's JSON values and Services values, exactly (CR2SE Node API "Values and blobs").
//!
//! Callers: the service operations. Arguments are decoded against the selected definition's input schema with the Peer
//! Protocol value encoding: 64-bit integers as decimal strings, floats as bit patterns and bytes as `{"$base64":...}`.
//! A large argument may instead be `{"$blob":handle,"length":n}` for bytes or `{"$textBlob":handle,"length":n}` for text,
//! naming a finished blob of this session whose length must match; each such blob is pinned until the caller releases it.
//! Results need no schema, because Services values keep their logical types. Bytes or text longer than the inline limit
//! become new finished read-only blobs, created only after the whole result was validated; if one cannot be created, the
//! ones already created are closed again, so a failed result exposes nothing.
use super::{
    blobs::Blobs,
    error::{ApiError, Code},
};
use crate::modules::{
    peer_protocol::{inline, scalar},
    services::value::Value,
};
use serde_json::{Map, Value as Json, json};

/// Bytes or text longer than this become blobs in results; the Peer Protocol inline limit.
pub const INLINE_BYTES: usize = inline::INLINE_MAX;

/// An argument decoded against its schema, with the blobs it pinned.
pub struct Decoded {
    /// The Services value.
    pub value: Value,
    /// Every blob pinned while decoding; the caller unpins them at the request's terminal response.
    pub pinned: Vec<String>,
}

/// Decode `json` against the schema descriptor `schema`, pinning the blobs it names.
/// # Errors
/// `invalid_request` for a value that does not match the schema, a malformed number or Base64, a length that differs
/// from its blob or text that is not UTF-8; `invalid_handle` for a blob this session does not own; `unsupported` for a
/// schema type this version does not know. Blobs pinned before the failure are released.
pub fn decode(json: &Json, schema: &Json, blobs: &mut Blobs) -> Result<Decoded, ApiError> {
    let mut pinned = Vec::new();
    match node(json, schema, blobs, &mut pinned, 0) {
        Ok(value) => Ok(Decoded { value, pinned }),
        Err(error) => {
            for handle in &pinned {
                blobs.unpin(handle);
            }
            Err(error)
        }
    }
}

/// Encode a result, turning large bytes and text into new finished blobs.
/// # Errors
/// `resource_limit` when the blobs do not fit the quotas (nothing stays published then); `internal_error` for a value
/// that cannot be represented.
pub fn encode(value: &Value, blobs: &mut Blobs) -> Result<Json, ApiError> {
    let mut published = Vec::new();
    let encoded = encode_node(value, blobs, &mut published);
    if encoded.is_err() {
        for handle in &published {
            let _ = blobs.close(handle);
        }
    }
    encoded
}

// The deepest schema nesting decoded; deeper inputs are refused by message framing anyway.
const MAXIMUM_DEPTH: usize = 31;

// Decode one node of `json` against `schema`.
fn node(
    json: &Json,
    schema: &Json,
    blobs: &mut Blobs,
    pinned: &mut Vec<String>,
    depth: usize,
) -> Result<Value, ApiError> {
    let mismatch = || ApiError::invalid("an argument does not match the service's input schema");
    if depth > MAXIMUM_DEPTH {
        return Err(mismatch());
    }
    let kind = schema["type"]
        .as_str()
        .ok_or(ApiError::new(Code::Unsupported, "the schema has no type"))?;
    match kind {
        "object" => {
            let given = json.as_object().ok_or_else(mismatch)?;
            let fields = schema["fields"].as_object().ok_or_else(mismatch)?;
            let mut out = Vec::new();
            for (name, field) in fields {
                match given.get(name) {
                    Some(value) => {
                        out.push((name.clone(), node(value, field, blobs, pinned, depth + 1)?))
                    }
                    None if field["optional"] == true => {}
                    None => return Err(mismatch()),
                }
            }
            Ok(Value::Object(out))
        }
        "array" => {
            let items = json.as_array().ok_or_else(mismatch)?;
            let item = &schema["items"];
            items
                .iter()
                .map(|value| node(value, item, blobs, pinned, depth + 1))
                .collect::<Result<_, _>>()
                .map(Value::Array)
        }
        "bytes" => match blob_reference(json, "$blob")? {
            Some((handle, length)) => {
                Ok(Value::Bytes(pinned_content(blobs, pinned, handle, length)?))
            }
            None => inline::decode(json)
                .map(Value::Bytes)
                .map_err(|_| mismatch()),
        },
        "string" => match blob_reference(json, "$textBlob")? {
            Some((handle, length)) => {
                let bytes = pinned_content(blobs, pinned, handle, length)?;
                String::from_utf8(bytes)
                    .map(Value::String)
                    .map_err(|_| ApiError::invalid("a text blob is not UTF-8"))
            }
            None => scalar::decode(kind, json, false).map_err(|_| mismatch()),
        },
        "bool" | "int32" | "int64" | "uint32" | "uint64" | "float" | "double" => {
            scalar::decode(kind, json, false).map_err(|_| mismatch())
        }
        _ => Err(ApiError::new(
            Code::Unsupported,
            "the schema uses a type this API version does not know",
        )),
    }
}

// The handle and length of a `{key:handle, "length":n}` reference, or `None` for any other value.
fn blob_reference<'a>(json: &'a Json, key: &str) -> Result<Option<(&'a str, u64)>, ApiError> {
    let Some(map) = json.as_object().filter(|m| m.contains_key(key)) else {
        return Ok(None);
    };
    let malformed =
        || ApiError::invalid("a blob reference needs exactly a handle and a decimal length");
    if map.len() != 2 {
        return Err(malformed());
    }
    let handle = map[key].as_str().ok_or_else(malformed)?;
    let length =
        scalar::uint64(map.get("length").ok_or_else(malformed)?).map_err(|_| malformed())?;
    Ok(Some((handle, length)))
}

// Pin `handle` and return its content, which must have `length` bytes.
fn pinned_content(
    blobs: &mut Blobs,
    pinned: &mut Vec<String>,
    handle: &str,
    length: u64,
) -> Result<Vec<u8>, ApiError> {
    let content = blobs.pin(handle)?;
    pinned.push(handle.to_string());
    if content.len() as u64 != length {
        return Err(ApiError::invalid(
            "a blob reference's length differs from the blob",
        ));
    }
    Ok(content)
}

// Encode one node of a result.
fn encode_node(
    value: &Value,
    blobs: &mut Blobs,
    published: &mut Vec<String>,
) -> Result<Json, ApiError> {
    let unrepresentable = || ApiError::new(Code::InternalError, "the result cannot be represented");
    Ok(match value {
        Value::Object(fields) => {
            let mut map = Map::new();
            for (name, field) in fields {
                map.insert(name.clone(), encode_node(field, blobs, published)?);
            }
            Json::Object(map)
        }
        Value::Array(items) => Json::Array(
            items
                .iter()
                .map(|item| encode_node(item, blobs, published))
                .collect::<Result<_, _>>()?,
        ),
        Value::Bytes(bytes) if bytes.len() > INLINE_BYTES => {
            let handle = blobs.publish(bytes)?;
            published.push(handle.clone());
            json!({"$blob": handle, "length": bytes.len().to_string()})
        }
        Value::Bytes(bytes) => inline::encode(bytes).map_err(|_| unrepresentable())?,
        Value::String(text) if text.len() > INLINE_BYTES => {
            let handle = blobs.publish(text.as_bytes())?;
            published.push(handle.clone());
            json!({"$textBlob": handle, "length": text.len().to_string()})
        }
        scalar => scalar::encode(scalar, true).map_err(|_| unrepresentable())?,
    })
}

#[cfg(test)]
#[path = "values_tests.rs"]
mod tests;
