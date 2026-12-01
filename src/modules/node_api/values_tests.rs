// Value translation tests (API-08): exact numbers, inline and blob bytes and text, schema mismatches and pinning.
use super::*;
use crate::modules::node_api::{blobs::tests::store, limits::Limits};

// An input schema with every scalar, bytes, text and a list.
fn schema() -> Json {
    json!({"type":"object","fields":{
        "u":{"type":"uint64"},"i":{"type":"int64"},"f":{"type":"double"},"n":{"type":"uint32"},"b":{"type":"bool"},
        "bytes":{"type":"bytes"},"text":{"type":"string"},"list":{"type":"array","items":{"type":"int32"}},
        "maybe":{"type":"string","optional":true}
    }})
}

// U64_MAX, int64 minimum, negative zero, inline bytes, a byte blob and a text blob decode exactly and pin their blobs;
// unknown members are ignored.
#[test]
fn arguments_decode_exactly() {
    let (mut blobs, _, _) = store("values-decode", Limits::default());
    let bytes = blobs.publish(&[7; 5000]).unwrap();
    let text = blobs.publish("é".repeat(10).as_bytes()).unwrap();
    let input = json!({
        "u":"18446744073709551615","i":"-9223372036854775808","f":{"$double":"8000000000000000"},"n":4,"b":true,
        "bytes":{"$blob":bytes,"length":"5000"},"text":{"$textBlob":text,"length":"20"},"list":[-1,2],"extra":1
    });
    let decoded = decode(&input, &schema(), &mut blobs).unwrap();
    let Value::Object(fields) = &decoded.value else {
        panic!()
    };
    let get = |name: &str| fields.iter().find(|(n, _)| n == name).unwrap().1.clone();
    assert_eq!(get("u"), Value::Uint64(u64::MAX));
    assert_eq!(get("i"), Value::Int64(i64::MIN));
    assert_eq!(get("f"), Value::Double(0x8000_0000_0000_0000));
    assert_eq!(get("bytes"), Value::Bytes(vec![7; 5000]));
    assert_eq!(get("text"), Value::String("é".repeat(10)));
    assert_eq!(
        get("list"),
        Value::Array(vec![Value::Int32(-1), Value::Int32(2)])
    );
    assert!(fields.iter().all(|(n, _)| n != "maybe" && n != "extra"));
    assert_eq!(decoded.pinned.len(), 2);
    assert_eq!(blobs.close(&bytes).unwrap_err().code, Code::Conflict);
    let inline = decode(
        &json!({"$base64":"YWI="}),
        &json!({"type":"bytes"}),
        &mut blobs,
    )
    .unwrap();
    assert_eq!(inline.value, Value::Bytes(b"ab".to_vec()));
}

// Wrong types, a missing field, a non-canonical number, a wrong blob length, another session's handle, a malformed
// reference, text that is not UTF-8 and an unknown schema type are refused, and nothing stays pinned.
#[test]
fn mismatches_are_refused_and_release_pins() {
    let (mut blobs, _, _) = store("values-refuse", Limits::default());
    let h = blobs.publish(b"abc").unwrap();
    let bad_text = blobs.publish(&[0xff]).unwrap();
    let cases = [
        (
            json!({"$blob":h,"length":"4"}),
            json!({"type":"bytes"}),
            Code::InvalidRequest,
        ),
        (
            json!({"$blob":"0".repeat(32),"length":"3"}),
            json!({"type":"bytes"}),
            Code::InvalidHandle,
        ),
        (
            json!({"$blob":h}),
            json!({"type":"bytes"}),
            Code::InvalidRequest,
        ),
        (
            json!({"$textBlob":bad_text,"length":"1"}),
            json!({"type":"string"}),
            Code::InvalidRequest,
        ),
        (json!("1"), json!({"type":"uint32"}), Code::InvalidRequest),
        (json!("01"), json!({"type":"uint64"}), Code::InvalidRequest),
        (
            json!({}),
            json!({"type":"object","fields":{"a":{"type":"bool"}}}),
            Code::InvalidRequest,
        ),
        (json!([1]), json!({"type":"map"}), Code::Unsupported),
        (
            json!({"a":{"$blob":h,"length":"3"},"b":"x"}),
            json!({"type":"object","fields":{"a":{"type":"bytes"},"b":{"type":"bool"}}}),
            Code::InvalidRequest,
        ),
    ];
    for (input, schema, code) in cases {
        assert_eq!(
            decode(&input, &schema, &mut blobs).err().map(|e| e.code),
            Some(code),
            "{input}"
        );
    }
    blobs.close(&h).unwrap();
}

// Results keep exact scalars inline, small bytes and text inline, and large bytes and text as finished blobs; a result
// whose blobs do not fit leaves no blob behind.
#[test]
fn results_encode_with_blobs() {
    let (mut blobs, _, _) = store("values-encode", Limits::default());
    let result = Value::Object(vec![
        ("u".into(), Value::Uint64(u64::MAX)),
        ("small".into(), Value::Bytes(b"ab".to_vec())),
        ("big".into(), Value::Bytes(vec![1; INLINE_BYTES + 1])),
        ("long".into(), Value::String("x".repeat(INLINE_BYTES + 1))),
    ]);
    let json = encode(&result, &mut blobs).unwrap();
    assert_eq!(json["u"], "18446744073709551615");
    assert_eq!(json["small"], json!({"$base64":"YWI="}));
    let big = json["big"]["$blob"].as_str().unwrap();
    assert_eq!(blobs.read(big, 0, 10).unwrap().0, vec![1; 10]);
    assert_eq!(json["long"]["length"], (INLINE_BYTES + 1).to_string());
    let tight = Limits {
        maximum_blob_bytes: 65_536,
        session_blob_bytes: 65_536,
        node_blob_bytes: 65_536,
        ..Limits::default()
    };
    let (mut small, _, _) = store("values-tight", tight);
    let too_big = Value::Array(vec![
        Value::Bytes(vec![0; 40_000]),
        Value::Bytes(vec![0; 40_000]),
    ]);
    assert_eq!(
        encode(&too_big, &mut small).unwrap_err().code,
        Code::ResourceLimit
    );
    assert_eq!(small.reserved(), 0);
}
