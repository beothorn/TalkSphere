//! Test-only access to the independently generated vectors in `fixtures/vectors.json` (see `fixtures/README.md`).
//!
//! The values come from PyNaCl and Python's `hashlib`, never from TalkSphere code, so a test that reproduces them is not a round trip.
use crate::modules::messaging::file_io::unhex_vec;
use serde_json::Value;

/// One attachment of a vector, as the generator spelled it.
pub(crate) struct VectorAttachment {
    pub(crate) media_type: String,
    pub(crate) file_name: Option<String>,
    pub(crate) alt_text: Option<String>,
    pub(crate) data: Vec<u8>,
}

/// One vector message: its fields and the independent canonical bytes, hash and signature.
pub(crate) struct Vector {
    pub(crate) published_at: u64,
    pub(crate) body: String,
    pub(crate) attachments: Vec<VectorAttachment>,
    pub(crate) canonical_bytes: Vec<u8>,
    pub(crate) message_hash: [u8; 32],
    pub(crate) signature: [u8; 64],
}

/// All vectors and the publisher they were signed by.
pub(crate) struct Vectors {
    pub(crate) seed: [u8; 32],
    pub(crate) public_key: [u8; 32],
    pub(crate) publisher_id: [u8; 32],
    pub(crate) message_id: [u8; 32],
    pub(crate) pf01: Vector,
    pub(crate) pf02: Vector,
    pub(crate) pf02_reordered: Vector,
    pub(crate) pf02_altered_alt: Vector,
    pub(crate) absent_file_name: Vector,
    pub(crate) empty_file_name: Vector,
    pub(crate) legacy: Vector,
    pub(crate) legacy_id: [u8; 32],
}

impl Vectors {
    /// Every message vector with its name, for table-driven tests.
    pub(crate) fn messages(&self) -> Vec<(&'static str, &Vector)> {
        vec![
            ("pf01", &self.pf01),
            ("pf02", &self.pf02),
            ("pf02Reordered", &self.pf02_reordered),
            ("pf02AlteredAlt", &self.pf02_altered_alt),
            ("absentFileName", &self.absent_file_name),
            ("emptyFileName", &self.empty_file_name),
        ]
    }
}

// Decode a hexadecimal member into exactly N bytes.
fn array<const N: usize>(value: &Value) -> [u8; N] {
    unhex_vec(value.as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap()
}

// Decode one vector message.
fn vector(value: &Value) -> Vector {
    let text = |v: &Value| v.as_str().map(str::to_string);
    Vector {
        published_at: value["publishedAt"].as_u64().unwrap(),
        body: value["body"].as_str().unwrap().to_string(),
        attachments: value["attachments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| VectorAttachment {
                media_type: a["mediaType"].as_str().unwrap().to_string(),
                file_name: text(&a["fileName"]),
                alt_text: text(&a["altText"]),
                data: unhex_vec(a["data"].as_str().unwrap()).unwrap(),
            })
            .collect(),
        canonical_bytes: unhex_vec(value["canonicalBytes"].as_str().unwrap()).unwrap(),
        message_hash: array(&value["messageHash"]),
        signature: array(&value["publisherSignature"]),
    }
}

/// Load the vector file.
pub(crate) fn vectors() -> Vectors {
    let root: Value = serde_json::from_str(include_str!("fixtures/vectors.json")).unwrap();
    Vectors {
        seed: array(&root["publisher"]["seed"]),
        public_key: array(&root["publisher"]["publicKey"]),
        publisher_id: array(&root["publisher"]["id"]),
        message_id: array(&root["messageId"]),
        pf01: vector(&root["pf01"]),
        pf02: vector(&root["pf02"]),
        pf02_reordered: vector(&root["pf02Reordered"]),
        pf02_altered_alt: vector(&root["pf02AlteredAlt"]),
        absent_file_name: vector(&root["absentFileName"]),
        empty_file_name: vector(&root["emptyFileName"]),
        legacy: vector(&root["legacyIdentity"]),
        legacy_id: array(&root["legacyIdentity"]["publisherId"]),
    }
}
