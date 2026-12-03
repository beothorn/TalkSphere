//! Golden byte fixtures of Peer Protocol records and typed values (PoC plan 22, step 19).
//!
//! `fixtures/poc/values.json` holds the records TalkSphere encodes for typed values, exact framing and a body crossing
//! frame boundaries. Each entry carries its logical meaning and the exact bytes in hex, so a second codec can reproduce
//! them rather than only compare formatting. Run with `UPDATE_POC_FIXTURES=1` to rewrite it; otherwise the committed
//! file must equal what the library produces now, so any encoding change is a visible diff.
//!
//! `fixtures/poc/exchange_*.json` are records two real node processes exchanged (see `poc_process`); they contain
//! per-run quotes, signatures and times, so they are checked here only for well-formed framing.
#![cfg(target_os = "linux")]
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use talksphere::modules::{
    peer_protocol::{contract::Limits, record::Record, value},
    services::value::Value,
};

// The fixture directory.
fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/poc")
}

// Lowercase hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// The control record carrying the JSON body `body`, hex of its exact framing.
fn control(body: &Json) -> (Vec<u8>, String) {
    let bytes = serde_json::to_vec(body).unwrap();
    let framed = Record::Control(bytes.clone()).encode().unwrap();
    (bytes, hex(&framed))
}

// One typed-value fixture: the logical value, the exact metadata JSON TalkSphere encodes and its control record.
fn typed(name: &str, meaning: &str, value: Value, expected_meta: Json) -> Json {
    let encoded = value::encode(&value, Limits::default(), true).unwrap();
    let metadata: Json = encoded.metadata;
    assert_eq!(metadata, expected_meta, "{name}");
    assert!(encoded.bodies.is_empty(), "{name} detached a body");
    let (body, framed) = control(&metadata);
    json!({"id": name, "meaning": meaning, "metadataJson": metadata, "controlBodyUtf8Hex": hex(&body),
        "controlRecordHex": framed})
}

// Build every fixture of `values.json` from the library.
fn values() -> Json {
    let wrap = |entry: Json| json!({"v": entry});
    let cases = vec![
        typed(
            "uint64-maximum",
            "uint64 18446744073709551615",
            Value::Object(vec![("v".into(), Value::Uint64(u64::MAX))]),
            wrap(json!("18446744073709551615")),
        ),
        typed(
            "int64-minimum",
            "int64 -9223372036854775808",
            Value::Object(vec![("v".into(), Value::Int64(i64::MIN))]),
            wrap(json!("-9223372036854775808")),
        ),
        typed(
            "uint32-maximum",
            "uint32 4294967295",
            Value::Object(vec![("v".into(), Value::Uint32(u32::MAX))]),
            wrap(json!(4_294_967_295u64)),
        ),
        typed(
            "bytes-abc",
            "bytes 61 62 63",
            Value::Object(vec![("v".into(), Value::Bytes(b"abc".to_vec()))]),
            wrap(json!({"$base64": "YWJj"})),
        ),
        typed(
            "bytes-empty",
            "empty bytes",
            Value::Object(vec![("v".into(), Value::Bytes(vec![]))]),
            wrap(json!({"$base64": ""})),
        ),
        typed(
            "text-multibyte",
            "UTF-8 text with a two-byte, three-byte and four-byte character",
            Value::Object(vec![("v".into(), Value::String("é€😀".into()))]),
            wrap(json!("é€😀")),
        ),
        typed(
            "float-negative-zero",
            "binary32 negative zero",
            Value::Object(vec![("v".into(), Value::Float(0x8000_0000))]),
            wrap(json!({"$float": "80000000"})),
        ),
        typed(
            "double-one",
            "binary64 one",
            Value::Object(vec![("v".into(), Value::Double(0x3ff0_0000_0000_0000))]),
            wrap(json!({"$double": "3ff0000000000000"})),
        ),
    ];
    // The exact records of the specification's own framing vectors.
    let board_get = Record::Control(br#"{"type":"board.get"}"#.to_vec())
        .encode()
        .unwrap();
    let body_record = Record::Body {
        id: 0,
        offset: 0,
        data: b"abc".to_vec(),
    }
    .encode()
    .unwrap();
    // A detached 5000-byte value: its metadata announces body 0 and the body record follows. The stream is cut at every
    // length listed in `splits`, and a decoder must give the same two records however DATA arrives.
    let payload: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
    let encoded = value::encode(
        &Value::Object(vec![("data".into(), Value::Bytes(payload.clone()))]),
        Limits::default(),
        true,
    )
    .unwrap();
    assert_eq!(encoded.bodies.len(), 1);
    let (_, meta_record) = control(&encoded.metadata);
    let body = Record::Body {
        id: 0,
        offset: 0,
        data: payload.clone(),
    }
    .encode()
    .unwrap();
    let stream = format!("{meta_record}{}", hex(&body));
    json!({
        "version": 1,
        "meaning": "Peer Protocol records TalkSphere encodes; each entry is exact bytes plus its logical value",
        "typedValues": cases,
        "framing": {
            "controlBoardGet": {"recordHex": hex(&board_get)},
            "bodyAbc": {"recordHex": hex(&body_record), "bodyId": 0, "offset": 0, "dataHex": hex(b"abc")},
            "detachedBytes": {
                "meaning": "a 5000-byte bytes value: control record announcing body 0, then its body record",
                "value": {"pattern": "byte i = i mod 251", "length": 5000},
                "streamHex": stream,
                "metadataJson": encoded.metadata,
                "splits": [1, 4, 5, 6, 40, 100, 4096, 5000],
            }
        }
    })
}

// The committed values fixture equals what the library encodes now (or is rewritten on request).
#[test]
fn the_committed_value_fixtures_match_the_library() {
    let built = serde_json::to_string_pretty(&values()).unwrap() + "\n";
    let path = directory().join("values.json");
    if std::env::var_os("UPDATE_POC_FIXTURES").is_some() {
        std::fs::create_dir_all(directory()).unwrap();
        std::fs::write(&path, &built).unwrap();
    }
    let committed = std::fs::read_to_string(&path).expect("run with UPDATE_POC_FIXTURES=1 once");
    assert_eq!(committed, built, "fixtures/poc/values.json is stale");
}

// Every record of every captured exchange fixture is well-framed: its length prefix matches, control bodies are JSON and
// the decoded JSON matches the fixture's own `decoded` field.
#[test]
fn captured_exchange_fixtures_are_well_formed() {
    let mut checked = 0;
    for entry in std::fs::read_dir(directory()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("exchange_") {
            continue;
        }
        let fixture: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for record in fixture["records"].as_array().unwrap() {
            let bytes: Vec<u8> = record["hex"]
                .as_str()
                .unwrap()
                .as_bytes()
                .chunks(2)
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect();
            let length = u32::from_be_bytes(bytes[1..5].try_into().unwrap()) as usize;
            assert_eq!(bytes.len(), 5 + length, "{name}: bad length prefix");
            match bytes[0] {
                1 => {
                    let decoded: Json = serde_json::from_slice(&bytes[5..]).unwrap();
                    assert_eq!(decoded, record["decoded"], "{name}");
                }
                2 => assert!(record["decoded"].is_null() && length > 12, "{name}"),
                other => panic!("{name}: unknown record kind {other}"),
            }
            checked += 1;
        }
    }
    eprintln!("checked {checked} captured records");
}
