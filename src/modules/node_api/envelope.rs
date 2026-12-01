//! Request envelopes, field access and the response and progress lines.
//!
//! Callers: the session loop and every operation. A valid request has a non-empty string `id` of at most 128 UTF-8 bytes
//! and a non-empty string `operation`; a message without them cannot be answered by ID, so the session closes, as for a
//! parse failure (plan reading 1). Field accessors apply the version 1 value rules: uint64 values are canonical decimal
//! strings, ports, versions and limits are exact JSON integers, and bytes are padded Base64 strings. Unknown fields are
//! ignored.
use super::{
    error::{ApiError, Code},
    limits::MAXIMUM_ID_BYTES,
};
use crate::modules::peer_protocol::{base64, scalar};
use serde_json::{Map, Value, json};

/// One valid request.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The client's request ID.
    pub id: String,
    /// The operation name.
    pub operation: String,
    /// Every member, including `id` and `operation`.
    pub fields: Map<String, Value>,
}

impl Request {
    /// The request a parsed message is, or `None` when its `id` or `operation` is missing or invalid.
    pub fn parse(fields: Map<String, Value>) -> Option<Self> {
        let id = fields
            .get("id")?
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= MAXIMUM_ID_BYTES)?;
        let operation = fields
            .get("operation")?
            .as_str()
            .filter(|op| !op.is_empty())?;
        Some(Self {
            id: id.to_string(),
            operation: operation.to_string(),
            fields,
        })
    }

    /// A required field.
    /// # Errors
    /// `invalid_request` when absent.
    pub fn field(&self, name: &str) -> Result<&Value, ApiError> {
        self.fields
            .get(name)
            .ok_or(ApiError::invalid("a required field is missing"))
    }

    /// A required non-empty string field.
    /// # Errors
    /// `invalid_request` when absent, empty or not a string.
    pub fn text(&self, name: &str) -> Result<&str, ApiError> {
        self.optional_text(name)?
            .ok_or(ApiError::invalid("a required field is missing"))
    }

    /// An optional non-empty string field.
    /// # Errors
    /// `invalid_request` when present but empty or not a string.
    pub fn optional_text(&self, name: &str) -> Result<Option<&str>, ApiError> {
        match self.fields.get(name) {
            None => Ok(None),
            Some(value) => value
                .as_str()
                .filter(|text| !text.is_empty())
                .map(Some)
                .ok_or(ApiError::invalid("a field must be a non-empty string")),
        }
    }

    /// A required uint64 field: a canonical decimal string.
    /// # Errors
    /// `invalid_request` when absent or not canonical.
    pub fn uint64(&self, name: &str) -> Result<u64, ApiError> {
        scalar::uint64(self.field(name)?)
            .map_err(|_| ApiError::invalid("a uint64 field must be a decimal string"))
    }

    /// A required uint32 field: an exact JSON integer.
    /// # Errors
    /// `invalid_request` when absent or not an exact integer in range.
    pub fn uint32(&self, name: &str) -> Result<u32, ApiError> {
        scalar::uint32(self.field(name)?)
            .map_err(|_| ApiError::invalid("a uint32 field must be an exact integer"))
    }

    /// A required padded Base64 field of at most `maximum` decoded bytes.
    /// # Errors
    /// `invalid_request` when absent, not canonical or too long.
    pub fn base64(&self, name: &str, maximum: usize) -> Result<Vec<u8>, ApiError> {
        let text = self
            .field(name)?
            .as_str()
            .ok_or(ApiError::invalid("a bytes field must be Base64 text"))?;
        base64::decode(text, maximum)
            .map_err(|_| ApiError::invalid("a bytes field is not canonical Base64"))
    }
}

/// The success line of `id`.
pub fn ok(id: &str, result: Value) -> Vec<u8> {
    line(&json!({"id": id, "ok": true, "result": result}))
}

/// The failure line of `id`.
pub fn error(id: &str, error: ApiError) -> Vec<u8> {
    line(
        &json!({"id": id, "ok": false, "error": {"code": error.code.wire(), "message": error.message}}),
    )
}

/// A progress event of `request_id`; it has no `id` or `ok` and is never a terminal response.
pub fn progress(request_id: &str, phase: &str, completed_bytes: u64) -> Vec<u8> {
    line(&json!({
        "event": "progress", "request_id": request_id, "phase": phase,
        "completed_bytes": completed_bytes.to_string(),
    }))
}

/// The refusal sent before closing an unopened session.
pub fn refusal(id: Option<&str>, code: Code) -> Vec<u8> {
    let message = match code {
        Code::UnsupportedVersion => "the API version is not supported",
        _ => "not authorized",
    };
    error(id.unwrap_or(""), ApiError::new(code, message))
}

// A value as one JSON line.
fn line(value: &Value) -> Vec<u8> {
    let mut bytes = value.to_string().into_bytes();
    bytes.push(b'\n');
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::node_api::framing::parse;

    // The request of a message line.
    fn request(text: &str) -> Option<Request> {
        Request::parse(parse(text.as_bytes()).unwrap())
    }

    // IDs of 1 to 128 bytes and a non-empty operation make a request; anything else does not; fields read exactly.
    #[test]
    fn envelopes_and_fields_are_exact() {
        let long = "é".repeat(64);
        assert!(request(&format!("{{\"id\":\"{long}\",\"operation\":\"x\"}}")).is_some());
        for bad in [
            format!("{{\"id\":\"{long}a\",\"operation\":\"x\"}}"),
            "{\"id\":\"\",\"operation\":\"x\"}".into(),
            "{\"id\":1,\"operation\":\"x\"}".into(),
            "{\"id\":\"1\",\"operation\":\"\"}".into(),
            "{\"operation\":\"x\"}".into(),
            "{\"id\":\"1\"}".into(),
        ] {
            assert!(request(&bad).is_none(), "{bad}");
        }
        let r = request(r#"{"id":"1","operation":"x","n":"18446744073709551615","p":7,"b":"YWI=","s":"t","e":""}"#)
            .unwrap();
        assert_eq!(r.uint64("n"), Ok(u64::MAX));
        assert_eq!(r.uint32("p"), Ok(7));
        assert_eq!(r.base64("b", 4), Ok(b"ab".to_vec()));
        assert_eq!(r.text("s"), Ok("t"));
        for result in [r.uint64("p"), r.uint64("absent")] {
            assert_eq!(result.unwrap_err().code, Code::InvalidRequest);
        }
        assert!(r.uint32("n").is_err() && r.base64("b", 1).is_err() && r.text("e").is_err());
        assert_eq!(r.optional_text("absent"), Ok(None));
    }

    // Responses and progress events have exactly their members.
    #[test]
    fn lines_have_their_members() {
        let ok = parse(ok("2", json!({})).trim_ascii_end()).unwrap();
        assert_eq!(
            Value::Object(ok),
            json!({"id": "2", "ok": true, "result": {}})
        );
        let failed =
            parse(error("2", ApiError::new(Code::NotAvailable, "Unavailable")).trim_ascii_end())
                .unwrap();
        assert_eq!(
            failed["error"],
            json!({"code": "not_available", "message": "Unavailable"})
        );
        let event = parse(progress("3", "result", 10).trim_ascii_end()).unwrap();
        assert_eq!(
            Value::Object(event),
            json!({"event": "progress", "request_id": "3", "phase": "result", "completed_bytes": "10"})
        );
        assert!(refusal(None, Code::NotAuthorized).ends_with(b"\n"));
    }
}
