// Session and operation tests against fake ports, over real socket pairs (CR2SE API-01 to API-15).
use crate::modules::{
    identity::text,
    node_api::{
        limits::Limits,
        test_support::{Client, Harness, PEER},
    },
    peer_protocol::base64,
    services::value::Value,
};
use serde_json::{Value as Json, json};

// The provider's ID text.
fn peer() -> String {
    text::format(PEER)
}

// Open a connection to the fake provider and return its handle.
fn connect(client: &mut Client) -> String {
    let opened = client.call(
        &json!({"id":"c","operation":"connection.open","address":"127.0.0.1","port":7000,
        "expected_peer_id":peer()}),
    );
    assert_eq!(opened["result"]["peer_id"], peer().as_str(), "{opened}");
    opened["result"]["connection_id"]
        .as_str()
        .unwrap()
        .to_string()
}

// An invocation of the fake's echo service.
fn invoke(id: &str, connection: &str, maximum: &str, arguments: Json) -> Json {
    json!({"id":id,"operation":"service.invoke","connection_id":connection,"offering_id":"echo",
        "service":"org.example.echo","service_version":1,"credit_issuer":peer(),"maximum_price":maximum,
        "arguments":arguments})
}

// A response's error code.
fn code(response: &Json) -> &str {
    response["error"]["code"].as_str().unwrap_or("")
}

// API-01: a session opens with version 1 and the right token and reports the limits; a wrong or malformed token, an
// operation before opening and another version are refused and close the session, without node details.
#[test]
fn sessions_open_only_with_version_1_and_a_token() {
    let h = Harness::new("open", Limits::default());
    let mut client = h.connect();
    let opened =
        client.call(&json!({"id":"1","operation":"session.open","version":1,"token":h.token}));
    assert_eq!(
        opened["result"],
        json!({"version":1,"maximum_message_bytes":1_048_576,"maximum_chunk_bytes":65_536,
            "maximum_blob_bytes":"67108864"})
    );
    client.hang_up();
    let wrong = base64::encode(&[0u8; 32]);
    for (message, expected) in [
        (
            json!({"id":"1","operation":"session.open","version":1,"token":wrong}),
            "not_authorized",
        ),
        (
            json!({"id":"1","operation":"session.open","version":1,"token":"not base64"}),
            "not_authorized",
        ),
        (
            json!({"id":"1","operation":"connections.list"}),
            "not_authorized",
        ),
        (
            json!({"id":"1","operation":"session.open","version":2,"token":h.token}),
            "unsupported_version",
        ),
    ] {
        let mut client = h.connect();
        let refused = client.call(&message);
        assert_eq!(
            (code(&refused), &refused["error"]["message"]),
            (expected, &refused["error"]["message"])
        );
        assert!(!refused.to_string().contains(&h.token));
        assert!(client.closed(), "{message}");
    }
}

// API-02: a request split at every byte and several requests in one write are each answered once; a slow request
// finishes after a fast one with each ID on its own result.
#[test]
fn responses_correlate_out_of_order() {
    let h = Harness::new("order", Limits::default());
    let mut client = h.open();
    let request = "{\"id\":\"é\",\"operation\":\"connections.list\"}\n".as_bytes();
    for split in [1, 5, 9, 12, request.len() - 1] {
        client.send_raw(&request[..split]);
        std::thread::sleep(std::time::Duration::from_millis(2));
        client.send_raw(&request[split..]);
        assert_eq!(client.next().unwrap()["id"], "é");
    }
    let connection = connect(&mut client);
    let slow = invoke("slow", &connection, "2", json!({"text":"slow","delay":300}));
    let fast = invoke("fast", &connection, "2", json!({"text":"fast"}));
    let mut both = slow.to_string().into_bytes();
    both.push(b'\n');
    both.extend(fast.to_string().into_bytes());
    both.push(b'\n');
    client.send_raw(&both);
    let first = client.next().unwrap();
    let second = client.next().unwrap();
    assert_eq!(
        (first["id"].as_str(), second["id"].as_str()),
        (Some("fast"), Some("slow"))
    );
    assert_eq!(first["result"]["service_result"]["text"], "fast", "{first}");
    assert_eq!(second["result"]["service_result"]["text"], "slow");
}

// API-03: a malformed message, an ID of 129 bytes and a duplicate active ID close the session; an ID of 128 bytes is
// fine; an unknown operation is answered `unknown_operation` without dispatch.
#[test]
fn parse_failures_and_duplicates_close_the_session() {
    let h = Harness::new("parse", Limits::default());
    let mut client = h.open();
    let id = "x".repeat(128);
    assert_eq!(
        client.call(&json!({"id":id,"operation":"connections.list"}))["id"],
        id.as_str()
    );
    assert_eq!(
        code(&client.call(&json!({"id":"u","operation":"teleport"}))),
        "unknown_operation"
    );
    assert_eq!(
        code(&client.call(&json!({"id":"o","operation":"session.open"}))),
        "invalid_request"
    );
    for bad in [
        &b"{\"id\":\"1\",\"id\":\"2\",\"operation\":\"x\"}\n"[..],
        b"{\xff}\n",
        b"[1]\n",
    ] {
        let mut client = h.open();
        client.send_raw(bad);
        assert!(client.closed());
    }
    let mut client = h.open();
    client.send(&json!({"id":"y".repeat(129),"operation":"connections.list"}));
    assert!(client.closed());
    let mut client = h.open();
    let connection = connect(&mut client);
    client.send(&invoke(
        "same",
        &connection,
        "6",
        json!({"text":"a","delay":500}),
    ));
    client.send(&invoke("same", &connection, "6", json!({"text":"b"})));
    assert!(client.closed());
}

// API-04 and API-05 through the wire: the blob lifecycle, refusals with codes, and the in-flight bound.
#[test]
fn blobs_over_the_wire() {
    let h = Harness::new(
        "blobs",
        Limits {
            in_flight: 1,
            ..Limits::default()
        },
    );
    let mut client = h.open();
    let created = client.call(&json!({"id":"1","operation":"blob.create","length":"3"}));
    let blob = created["result"]["blob_id"].as_str().unwrap().to_string();
    let write = |offset: &str, data: &[u8]| json!({"id":"w","operation":"blob.write","blob_id":blob,"offset":offset,"data":base64::encode(data)});
    assert_eq!(client.call(&write("0", b"ab"))["result"]["written"], 2);
    assert_eq!(code(&client.call(&write("3", b"c"))), "invalid_request");
    assert_eq!(
        code(&client.call(
            &json!({"id":"w","operation":"blob.write","blob_id":blob,"offset":"2","data":"Yw"})
        )),
        "invalid_request"
    );
    assert_eq!(client.call(&write("2", b"c"))["result"]["written"], 1);
    assert_eq!(
        client.call(&json!({"id":"f","operation":"blob.finish","blob_id":blob}))["result"]["length"],
        "3"
    );
    let read = client
        .call(&json!({"id":"r","operation":"blob.read","blob_id":blob,"offset":"1","length":10}));
    assert_eq!(read["result"], json!({"data":"YmM=","eof":true}));
    assert_eq!(
        code(&client.call(
            &json!({"id":"r","operation":"blob.read","blob_id":blob,"offset":"1","length":0})
        )),
        "invalid_request"
    );
    assert_eq!(
        code(&client.call(&json!({"id":"c","operation":"blob.create","length":"67108865"}))),
        "resource_limit"
    );
    assert_eq!(
        client.call(&json!({"id":"x","operation":"blob.close","blob_id":blob}))["result"],
        json!({})
    );
    assert_eq!(
        code(&client.call(&json!({"id":"x","operation":"blob.close","blob_id":blob}))),
        "invalid_handle"
    );
    // With one request in flight, a second concurrent request is refused at once.
    let connection = connect(&mut client);
    client.send(&invoke(
        "slow",
        &connection,
        "6",
        json!({"text":"a","delay":300}),
    ));
    let busy = client.call(&json!({"id":"busy","operation":"connections.list"}));
    assert_eq!(
        (busy["id"].as_str(), code(&busy)),
        (Some("busy"), "resource_limit")
    );
    assert_eq!(client.next().unwrap()["id"], "slow");
}

// API-06: another session cannot see a session's blobs or connections; a blob used by a running invocation cannot be
// closed until the invocation ends; ending a session deletes its blobs and closes its connections.
#[test]
fn sessions_own_their_handles() {
    let h = Harness::new("own", Limits::default());
    let mut one = h.open();
    let mut two = h.open();
    let blob =
        one.call(&json!({"id":"1","operation":"blob.create","length":"0"}))["result"]["blob_id"]
            .as_str()
            .unwrap()
            .to_string();
    one.call(&json!({"id":"2","operation":"blob.finish","blob_id":blob}));
    let connection = connect(&mut one);
    assert_eq!(
        code(&two.call(
            &json!({"id":"1","operation":"blob.read","blob_id":blob,"offset":"0","length":1})
        )),
        "invalid_handle"
    );
    assert_eq!(
        code(
            &two.call(&json!({"id":"1","operation":"connection.ping","connection_id":connection}))
        ),
        "invalid_handle"
    );
    assert_eq!(
        two.call(&json!({"id":"1","operation":"connections.list"}))["result"]["connections"],
        json!([])
    );
    one.send(&invoke(
        "long",
        &connection,
        "6",
        json!({"text":"x","data":{"$blob":blob,"length":"0"},"delay":400}),
    ));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(
        code(&one.call(&json!({"id":"close","operation":"blob.close","blob_id":blob}))),
        "conflict"
    );
    assert_eq!(one.next().unwrap()["id"], "long");
    assert_eq!(
        one.call(&json!({"id":"close2","operation":"blob.close","blob_id":blob}))["result"],
        json!({})
    );
    let kept = one.call(&json!({"id":"3","operation":"blob.create","length":"5"}));
    assert_eq!(kept["ok"], true);
    one.hang_up();
    assert_eq!(h.server.quota.used(), 0);
    assert!(h.fake.record.lock().unwrap().closed.contains(&1));
}

// API-07: open with the expected ID, list, ping and close; a bad port, another identity and a refused destination fail
// without a handle.
#[test]
fn connections_are_scoped() {
    let h = Harness::new("connections", Limits::default());
    let mut client = h.open();
    let connection = connect(&mut client);
    let listed = client.call(&json!({"id":"l","operation":"connections.list"}));
    assert_eq!(
        listed["result"]["connections"],
        json!([{"connection_id":connection,"peer_id":peer(),"address":"127.0.0.1","port":7000,"state":"connected"}])
    );
    let ping = json!({"id":"p","operation":"connection.ping","connection_id":connection});
    assert_eq!(client.call(&ping)["result"]["reachable"], true);
    assert_eq!(
        client.call(&json!({"id":"x","operation":"connection.close","connection_id":connection}))["result"],
        json!({})
    );
    assert_eq!(code(&client.call(&ping)), "invalid_handle");
    let other = text::format(crate::modules::identity::api::IdentityId([9; 32]));
    for (address, port, expected, wanted) in [
        ("127.0.0.1", json!(0), None, "invalid_request"),
        ("127.0.0.1", json!(65536), None, "invalid_request"),
        ("Bad_Host", json!(1), None, "invalid_request"),
        ("127.0.0.1", json!(1), Some(other), "not_authorized"),
        ("10.9.9.9", json!(1), None, "not_authorized"),
    ] {
        let mut open =
            json!({"id":"o","operation":"connection.open","address":address,"port":port});
        if let Some(id) = expected {
            open["expected_peer_id"] = id.into();
        }
        assert_eq!(code(&client.call(&open)), wanted, "{address} {port}");
    }
    assert!(client.call(&json!({"id":"d","operation":"connection.open","address":"node.example.org","port":7})).get("result").is_some());
}

// API-08: the Board keeps exact uint64 numbers, the definition is returned as is, and arguments reach the port exactly,
// including inline and blob bytes; a large result text comes back as a finished blob, announced by a progress event
// before the terminal response.
#[test]
fn metadata_and_values_are_exact() {
    let h = Harness::new("values", Limits::default());
    let mut client = h.open();
    let connection = connect(&mut client);
    let board = client.call(&json!({"id":"b","operation":"board.get","connection_id":connection}));
    assert!(board.to_string().contains("18446744073709551615"));
    let definition = client.call(&json!({"id":"d","operation":"service.get","connection_id":connection,"offering_id":"echo"}));
    assert_eq!(
        definition["result"]["service_definition"]["service"],
        "org.example.echo"
    );
    assert_eq!(code(&client.call(&json!({"id":"d","operation":"service.get","connection_id":connection,"offering_id":"x"}))), "not_available");
    let long = "é".repeat(3000);
    client.send(&invoke(
        "i",
        &connection,
        "6",
        json!({"text":long,"data":{"$base64":"AAE="},"price":"6"}),
    ));
    let event = client.next().unwrap();
    assert_eq!(
        event,
        json!({"event":"progress","request_id":"i","phase":"result","completed_bytes":"6000"})
    );
    let done = client.next().unwrap();
    let blob = done["result"]["service_result"]["text"]["$textBlob"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(done["result"]["final_price"], "6");
    let read = client
        .call(&json!({"id":"r","operation":"blob.read","blob_id":blob,"offset":"0","length":4}));
    assert_eq!(
        base64::decode(read["result"]["data"].as_str().unwrap(), 4).unwrap(),
        "éé".as_bytes()
    );
    let invoked = &h.fake.record.lock().unwrap().invoked[0];
    let Value::Object(fields) = &invoked.1 else {
        panic!()
    };
    assert!(fields.contains(&("data".into(), Value::Bytes(vec![0, 1]))));
    assert!(fields.contains(&("price".into(), Value::Uint64(6))));
    assert_eq!(invoked.2, 6);
}

// API-09 and API-13: the issuer and bound are required, a changed service is refused, a quote above the bound is refused
// and the budget is unchanged, the client's cap and total bound requests, an invalid blob is refused before spending,
// third-party results carry the fee and settlement state, and an unknown outcome consumes its whole maximum.
#[test]
fn invocations_respect_issuer_bound_and_budget() {
    let h = Harness::new("spend", Limits::default());
    let mut client = h.open();
    let connection = connect(&mut client);
    let mut missing = invoke("m", &connection, "6", json!({"text":"a"}));
    missing.as_object_mut().unwrap().remove("credit_issuer");
    assert_eq!(code(&client.call(&missing)), "invalid_request");
    let mut no_bound = invoke("m", &connection, "6", json!({"text":"a"}));
    no_bound.as_object_mut().unwrap().remove("maximum_price");
    assert_eq!(code(&client.call(&no_bound)), "invalid_request");
    let mut changed = invoke("m", &connection, "6", json!({"text":"a"}));
    changed["service"] = "org.example.other".into();
    assert_eq!(code(&client.call(&changed)), "terms_changed");
    assert_eq!(
        code(&client.call(&invoke(
            "q",
            &connection,
            "5",
            json!({"text":"a","price":"6"})
        ))),
        "price_rejected"
    );
    assert_eq!(
        code(&client.call(&invoke("cap", &connection, "7", json!({"text":"a"})))),
        "resource_limit"
    );
    let bad_blob = json!({"text":"a","data":{"$blob":"0".repeat(32),"length":"1"}});
    assert_eq!(
        code(&client.call(&invoke("h", &connection, "6", bad_blob))),
        "invalid_handle"
    );
    assert_eq!(h.server.budgets.spent("ui"), 0);
    let unsettled = client.call(&invoke(
        "t",
        &connection,
        "6",
        json!({"text":"a","price":"2","outcome":"unsettled"}),
    ));
    assert_eq!(
        (
            &unsettled["result"]["final_price"],
            &unsettled["result"]["transfer_fee"],
            &unsettled["result"]["settlement_state"]
        ),
        (&json!("2"), &json!("2"), &json!("unsettled"))
    );
    let settled = client.call(&invoke(
        "s",
        &connection,
        "3",
        json!({"text":"a","price":"1","outcome":"settled"}),
    ));
    assert_eq!(settled["result"]["settlement_state"], "settled");
    assert_eq!(h.server.budgets.spent("ui"), 4 + 3);
    assert_eq!(
        code(&client.call(&invoke(
            "u",
            &connection,
            "3",
            json!({"text":"a","outcome":"unknown"})
        ))),
        "outcome_unknown"
    );
    assert_eq!(h.server.budgets.spent("ui"), 10);
    assert_eq!(
        code(&client.call(&invoke("over", &connection, "1", json!({"text":"a"})))),
        "resource_limit"
    );
}

// API-10 and API-11: an offer reaches an installed provider and is unsupported otherwise; a check returns the locally
// computed result and its price, a zero bound is allowed, and a service without a remote check is refused.
#[test]
fn offers_and_checks() {
    let h = Harness::new("offer", Limits::default());
    let mut client = h.open();
    let connection = connect(&mut client);
    let offer = |service: &str| {
        json!({"id":"o","operation":"service.offer","connection_id":connection,"offering_id":"echo","service":service,
            "service_version":1,"credit_issuer":peer(),"maximum_resource_price":"4"})
    };
    assert_eq!(
        client.call(&offer("org.example.echo"))["result"]["final_price"],
        "4"
    );
    assert_eq!(
        code(&client.call(&offer("org.example.none"))),
        "unsupported"
    );
    let check = json!({"id":"c","operation":"service.check","connection_id":connection,"offering_id":"echo",
        "service":"org.example.echo","service_version":1,"credit_issuer":peer(),"maximum_price":"0",
        "arguments":{"text":"a"}});
    let checked = client.call(&check);
    assert_eq!(
        checked["result"],
        json!({"check_result":{"outcome":"pass"},"final_price":"0"})
    );
    assert_eq!(h.fake.record.lock().unwrap().checked[0].1, 0);
}

// API-12: the four Ledger operations pass exact values and return exact results; malformed lengths are refused.
#[test]
fn ledger_operations_are_exact() {
    let h = Harness::new("ledger", Limits::default());
    let mut client = h.open();
    let connection = connect(&mut client);
    let balance =
        client.call(&json!({"id":"b","operation":"ledger.balance","connection_id":connection}));
    assert_eq!(balance["result"]["balance"], "18446744073709551615");
    let transfer = |order: usize, key: usize| {
        json!({"id":"t","operation":"ledger.transfer","connection_id":connection,"order":base64::encode(&vec![1; order]),
            "owner_public_key":base64::encode(&vec![2; key]),"signature":base64::encode(&[3; 64]),"maximum_fee":"1"})
    };
    assert_eq!(client.call(&transfer(121, 32))["result"]["fee"], "1");
    assert_eq!(
        h.fake.record.lock().unwrap().transfers[0].order,
        vec![1; 121]
    );
    for (order, key) in [(120, 32), (121, 31)] {
        assert_eq!(code(&client.call(&transfer(order, key))), "invalid_request");
    }
    let get = json!({"id":"g","operation":"ledger.transfer.get","connection_id":connection,"owner_id":peer(),
        "transfer_id":base64::encode(&[0; 16])});
    assert_eq!(client.call(&get)["result"]["state"], "completed");
    let envelope = base64::encode(&vec![4; super::ENVELOPE_BYTES]);
    let redeem = json!({"id":"r","operation":"ledger.claim.redeem","connection_id":connection,"envelope":envelope});
    assert_eq!(
        client.call(&redeem)["result"],
        json!({"claim_id":base64::encode(&[5; 32]),"amount":"9"})
    );
    let mut bound = redeem.clone();
    bound["claim_id"] = base64::encode(&[6; 32]).into();
    assert_eq!(
        client.call(&bound)["result"]["claim_id"],
        base64::encode(&[6; 32])
    );
    let mut short = redeem;
    short["envelope"] = base64::encode(&[4; 10]).into();
    assert_eq!(code(&client.call(&short)), "invalid_request");
}

// API-14: cancelling a running request is acknowledged separately and the request still ends with its own response
// (`cancelled`); cancelling an unknown ID is false; a dropped session cancels its work and deletes its blobs.
#[test]
fn cancellation_and_session_loss() {
    let h = Harness::new("cancel", Limits::default());
    let mut client = h.open();
    let connection = connect(&mut client);
    client.send(&invoke(
        "long",
        &connection,
        "6",
        json!({"text":"a","delay":5000}),
    ));
    std::thread::sleep(std::time::Duration::from_millis(100));
    let cancel = client.call(&json!({"id":"k","operation":"request.cancel","request_id":"long"}));
    assert_eq!(cancel["result"]["cancel_requested"], true);
    let ended = client.next().unwrap();
    assert_eq!(
        (ended["id"].as_str(), code(&ended)),
        (Some("long"), "cancelled")
    );
    assert_eq!(
        client.call(&json!({"id":"k2","operation":"request.cancel","request_id":"long"}))["result"]
            ["cancel_requested"],
        false
    );
    assert_eq!(h.server.budgets.spent("ui"), 0);
    client.call(&json!({"id":"b","operation":"blob.create","length":"10"}));
    client.send(&invoke(
        "dropped",
        &connection,
        "6",
        json!({"text":"a","delay":5000}),
    ));
    let started = std::time::Instant::now();
    client.hang_up();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "the dropped session's work was not cancelled"
    );
    assert_eq!(h.server.quota.used(), 0);
}
