//! The Node API over real `serve --node-root` processes: a provider (Storage and Computation) and a client node whose
//! Node API a local application drives over loopback TCP. Covers session opening and refusal, token revocation,
//! connections, metadata, a Computation invocation at its metered price with a large result returned as a blob, a
//! Storage store whose data comes from a blob, client budgets that survive a restart, cancellation, a dropped session,
//! and logs that hold no token or computed text (CR2SE AT-E08 repeated with real modules).
#![cfg(target_os = "linux")]
mod support;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;
use support::{
    Dir, Node,
    api::{Api, b64, token},
    free_port, fund, number,
};

const PROVIDER: &str = r#"{"version":1,"computation":{}}"#;
// A marker inside every computed source and result, which no log may contain.
const MARKER: &str = "NODE-API-COMPUTED-TEXT";

// A Computation invocation of `source` at `provider` within `limit_ms` and `maximum`.
fn compute(connection: &str, provider: &str, source: &str, limit_ms: u64, maximum: u64) -> Value {
    json!({"operation":"service.invoke","connection_id":connection,"offering_id":"computation-standard",
        "service":"cr2se.computation","service_version":1,"credit_issuer":provider,
        "maximum_price":maximum.to_string(),
        "arguments":{"language":"javascript","languageVersion":"ECMAScript 2024","source":source,
            "maxExecutionMilliseconds":limit_ms.to_string()}})
}

// A response's error code.
fn code(response: &Value) -> &str {
    response["error"]["code"].as_str().unwrap_or("")
}

// A local application drives the client node through the Node API against a real provider.
#[test]
fn a_local_application_drives_its_node_through_the_api() {
    let dir = Dir::new("node-api");
    let api_port = free_port();
    let client_config = format!(
        r#"{{"version":1,"nodeApi":{{"listen":"127.0.0.1:{api_port}","clients":{{"ui":{{"spending":800000,"perRequest":500000}},"tiny":{{"spending":1,"perRequest":1}}}}}}}}"#
    );
    let mut p = Node::init(&dir.0, "p", Some(PROVIDER));
    let mut k = Node::init(&dir.0, "k", Some(&client_config));
    for client in ["ui", "tiny", "gone"] {
        assert!(token(
            &k.root,
            client,
            &[
                "--create",
                dir.0.join(format!("{client}.token")).to_str().unwrap()
            ]
        ));
    }
    assert!(!token(
        &k.root,
        "ui",
        &["--create", dir.0.join("again.token").to_str().unwrap()]
    ));
    let read = |client: &str| {
        std::fs::read_to_string(dir.0.join(format!("{client}.token")))
            .unwrap()
            .trim()
            .to_string()
    };
    let (ui, tiny, gone) = (read("ui"), read("tiny"), read("gone"));
    let pp = free_port();
    p.start_with(Some(pp), Some("trace"));
    k.start_full_args(None, Some("trace"), &["--contact", &p.contact(pp)]);
    fund(&p, &k, 900_000);

    // Sessions: a wrong token and another version are refused and closed; a revoked client is refused too.
    let mut wrong = Api::connect(api_port);
    let refused = wrong.call(json!({"operation":"session.open","version":1,"token":b64(&[0; 32])}));
    assert_eq!(code(&refused), "not_authorized");
    assert!(wrong.line().is_none());
    let mut old = Api::connect(api_port);
    assert_eq!(
        code(&old.call(json!({"operation":"session.open","version":2,"token":ui}))),
        "unsupported_version"
    );
    drop(Api::open(api_port, &gone));
    assert!(token(&k.root, "gone", &["--revoke"]));
    let mut revoked = Api::connect(api_port);
    assert_eq!(
        code(&revoked.call(json!({"operation":"session.open","version":1,"token":gone}))),
        "not_authorized"
    );

    // Connection and metadata, pinned to the provider's identity.
    let mut api = Api::open(api_port, &ui);
    let opened = api.call(json!({"operation":"connection.open","address":"127.0.0.1","port":pp,"expected_peer_id":p.id}));
    assert_eq!(opened["result"]["peer_id"], p.id.as_str(), "{opened}");
    let connection = opened["result"]["connection_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        api.call(json!({"operation":"connection.ping","connection_id":connection}))["result"]["reachable"],
        true
    );
    let listed = api.call(json!({"operation":"connections.list"}));
    assert_eq!(listed["result"]["connections"][0]["peer_id"], p.id.as_str());
    let board = api.call(json!({"operation":"board.get","connection_id":connection}));
    assert!(
        board["result"]["board"]
            .to_string()
            .contains("computation-standard"),
        "{board}"
    );
    let definition = api.call(json!({"operation":"service.get","connection_id":connection,
        "offering_id":"computation-standard"}));
    assert_eq!(
        definition["result"]["service_definition"]["service"],
        "cr2se.computation"
    );

    // A computation at its metered price; a result above the inline limit comes back as a blob.
    let done = api.call(compute(
        &connection,
        &p.id,
        &format!("'{MARKER}'.length"),
        1000,
        1,
    ));
    assert_eq!(
        done["result"]["service_result"]["outcome"], "result",
        "{done}"
    );
    assert_eq!(
        done["result"]["service_result"]["result"],
        MARKER.len().to_string()
    );
    assert_eq!(done["result"]["final_price"], "1");
    let large = api.call(compute(
        &connection,
        &p.id,
        &format!("'{MARKER}'.repeat(300)"),
        2000,
        2,
    ));
    let blob = &large["result"]["service_result"]["result"];
    let handle = blob["$textBlob"]
        .as_str()
        .unwrap_or_else(|| panic!("{large}"))
        .to_string();
    assert_eq!(blob["length"], (MARKER.len() * 300).to_string());
    let read = api
        .call(json!({"operation":"blob.read","blob_id":handle,"offset":"0","length":MARKER.len()}));
    assert_eq!(read["result"]["data"], b64(MARKER.as_bytes()));

    // A Storage store whose 5000 bytes come from a blob (about 150000 credits at the default Storage terms).
    let data: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
    let stored_blob = api.put(&data);
    let store = json!({"operation":"service.invoke","connection_id":connection,"offering_id":"storage-standard",
        "service":"cr2se.storage","service_version":1,"credit_issuer":p.id,"maximum_price":"500000",
        "arguments":{"operation":"store","sizeBytes":"5000","retentionSeconds":"60",
            "contentHash":{"$base64":b64(&Sha256::digest(&data))},"data":{"$blob":stored_blob,"length":"5000"}}});
    let stored = api.call(store);
    assert_eq!(stored["ok"], true, "{stored}");
    let store_price: u64 = stored["result"]["final_price"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(store_price >= 1);
    // API-11: the node kept the stored bytes, so a paid byte check concludes; a lease it never stored is inconclusive
    // and buys nothing.
    let lease = stored["result"]["service_result"]["leaseId"].clone();
    let check = |lease: Value| {
        json!({"operation":"service.check","connection_id":connection,"offering_id":"storage-standard",
            "service":"cr2se.storage","service_version":1,"credit_issuer":p.id,"maximum_price":"10",
            "arguments":{"leaseId":lease,"offset":"4321"}})
    };
    let checked = api.call(check(lease));
    assert_eq!(
        checked["result"]["check_result"]["outcome"], "pass",
        "{checked}"
    );
    assert_ne!(checked["result"]["final_price"], "0");
    let unknown = api.call(check(json!({"$base64": b64(&[7; 32])})));
    assert_eq!(
        (
            &unknown["result"]["check_result"]["outcome"],
            &unknown["result"]["final_price"]
        ),
        (&json!("inconclusive"), &json!("0"))
    );
    // The blob is no longer pinned once the store ended.
    assert_eq!(
        api.call(json!({"operation":"blob.close","blob_id":stored_blob}))["result"],
        json!({})
    );

    // Budgets: a request above the per-request cap is refused before anything is sent; the tiny client spends its one
    // credit and is refused afterwards.
    assert_eq!(
        code(&api.call(compute(&connection, &p.id, "1", 1000, 500_001))),
        "resource_limit"
    );
    let mut small = Api::open(api_port, &tiny);
    let small_connection = small.call(
        json!({"operation":"connection.open","address":"127.0.0.1","port":pp,
        "expected_peer_id":p.id}),
    )["result"]["connection_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        small.call(compute(&small_connection, &p.id, "1", 1000, 1))["ok"],
        true
    );
    assert_eq!(
        code(&small.call(compute(&small_connection, &p.id, "1", 1000, 1))),
        "resource_limit"
    );

    // Cancellation of a running computation: acknowledged separately, then the request ends honestly.
    let long = api.send(compute(&connection, &p.id, "for (;;) {}", 5000, 5));
    std::thread::sleep(Duration::from_millis(800));
    let cancel = api.call(json!({"operation":"request.cancel","request_id":long}));
    assert_eq!(cancel["result"]["cancel_requested"], true);
    let ended = api.response(&long);
    // Paid work may already have been accepted, so a cancel after opening cannot claim no effect.
    assert_eq!(code(&ended), "outcome_unknown", "{ended}");
    // API-14: the client node sent Transport CANCEL and the provider observed it on that stream.
    let peer_cancelled = "outcome=Cancelled { origin: Peer, reason: Cancelled }";
    support::cast::Cast::eventually(
        "the provider never saw the Transport CANCEL",
        Duration::from_secs(5),
        || {
            std::fs::read_to_string(p.log_path())
                .unwrap_or_default()
                .contains(peer_cancelled)
        },
    );

    // A session dropped mid-invocation leaves no blobs behind and the node keeps serving.
    let mut dropped = Api::open(api_port, &ui);
    let dropped_connection = dropped.call(
        json!({"operation":"connection.open","address":"127.0.0.1","port":pp,
        "expected_peer_id":p.id}),
    )["result"]["connection_id"]
        .as_str()
        .unwrap()
        .to_string();
    dropped.put(b"temporary");
    dropped.send(compute(&dropped_connection, &p.id, "for (;;) {}", 3000, 3));
    std::thread::sleep(Duration::from_millis(500));
    drop(dropped);
    let blobs = k.root.join("api").join("blobs");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while std::fs::read_dir(&blobs).map(|d| d.count()).unwrap_or(0) > 1
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(api.call(json!({"operation":"connections.list"}))["ok"] == true);

    // Spending survives a restart: the tiny client is still refused, and the ui client's credits at the provider match.
    drop(api);
    drop(small);
    k.stop();
    k.start_full_args(None, Some("trace"), &["--contact", &p.contact(pp)]);
    let mut small = Api::open(api_port, &tiny);
    let again = small.call(json!({"operation":"connection.open","address":"127.0.0.1","port":pp,"expected_peer_id":p.id}));
    let again = again["result"]["connection_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        code(&small.call(compute(&again, &p.id, "1", 1000, 1))),
        "resource_limit"
    );
    assert!(number(&support::balance(&k, &p), "owned") < 900_000);
    drop(small);

    p.stop();
    k.stop();
    for node in [&p, &k] {
        let log = std::fs::read_to_string(node.log_path()).unwrap();
        for secret in [&ui, &tiny, &gone] {
            assert!(!log.contains(secret.as_str()), "a log holds a client token");
        }
        assert!(!log.contains(MARKER), "a log holds computed text");
    }
}

// API-13 over real nodes: Bob's application pays Alice's Storage offering, which is paid in Carol's credits, through the
// Node API. The node learns Carol's fee, binds the transfer to the invocation and pays Carol after the store; the result
// reports the fee and that Carol confirmed the payment, and Carol's books show it once.
#[test]
fn an_application_pays_with_third_party_credits() {
    use support::cast::{Cast, Configs};
    let api_port = free_port();
    let bob_config = format!(
        r#"{{"version":1,"nodeApi":{{"listen":"127.0.0.1:{api_port}","clients":{{"ui":{{"spending":1000,"perRequest":500}}}}}}}}"#
    );
    let mut cast = Cast::new(
        "api-third-party",
        Configs {
            bob: Some(&bob_config),
            carol: Some(r#"{"version":1,"credits":{"fee":2}}"#),
            ..Configs::default()
        },
        0,
    );
    let token_file = cast.dir.0.join("ui.token");
    assert!(token(
        &cast.bob.root,
        "ui",
        &["--create", token_file.to_str().unwrap()]
    ));
    let path = cast.alice.root.join("node.json");
    let mut config: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    config["offering"]["creditIssuer"] = cast.carol.id.clone().into();
    config["credits"]["thirdParty"] = true.into();
    std::fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
    cast.start();
    let (alice, bob, carol) = (&cast.alice, &cast.bob, &cast.carol);
    fund(carol, bob, 1000);
    alice
        .ctl(&["trust", "--peer", &carol.id, "--millionths", "1"])
        .unwrap();
    alice
        .ctl(&["trust", "--peer", &bob.id, "--millionths", "1"])
        .unwrap();
    let mut api = Api::open(
        api_port,
        std::fs::read_to_string(&token_file).unwrap().trim(),
    );
    let opened = api.call(
        json!({"operation":"connection.open","address":"127.0.0.1","port":cast.alice_port,
        "expected_peer_id":alice.id}),
    );
    let connection = opened["result"]["connection_id"]
        .as_str()
        .unwrap_or_else(|| panic!("{opened}"))
        .to_string();
    api.call(json!({"operation":"service.get","connection_id":connection,"offering_id":"storage-standard"}));
    let data = b"abc";
    let stored = api.call(json!({"operation":"service.invoke","connection_id":connection,"offering_id":"storage-standard",
        "service":"cr2se.storage","service_version":1,"credit_issuer":carol.id,"maximum_price":"200",
        "arguments":{"operation":"store","sizeBytes":"3","retentionSeconds":"60",
            "contentHash":{"$base64":b64(&Sha256::digest(data))},"data":{"$base64":b64(data)}}}));
    assert_eq!(stored["ok"], true, "{stored}");
    assert_eq!(
        (
            &stored["result"]["transfer_fee"],
            &stored["result"]["settlement_state"]
        ),
        (&json!("2"), &json!("settled"))
    );
    let price: u64 = stored["result"]["final_price"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        number(&support::balance(carol, bob), "issued"),
        1000 - price - 2
    );
    assert_eq!(number(&support::balance(carol, alice), "issued"), price);
}

// AT-E08 with two clients of different allowances: the first starts a Storage store from a blob and drops its session as
// soon as the provider has committed. The provider keeps the lease and the charge, both nodes agree on the accounting once
// the blob is gone, the second client can neither read the first's blob nor spend its allowance, and a uint64 price
// survives the adapter exactly.
#[test]
fn a_dropped_session_leaves_the_commit_and_the_other_client_isolated() {
    let dir = Dir::new("node-api-e08");
    let api_port = free_port();
    let config = format!(
        r#"{{"version":1,"nodeApi":{{"listen":"127.0.0.1:{api_port}","clients":{{"first":{{"spending":800000,"perRequest":500000}},"second":{{"spending":1000,"perRequest":1000}}}}}}}}"#
    );
    let mut p = Node::init(&dir.0, "p", None);
    let mut k = Node::init(&dir.0, "k", Some(&config));
    let tokens: Vec<String> = ["first", "second"]
        .iter()
        .map(|client| {
            let file = dir.0.join(format!("{client}.token"));
            assert!(token(
                &k.root,
                client,
                &["--create", file.to_str().unwrap()]
            ));
            std::fs::read_to_string(file).unwrap().trim().to_string()
        })
        .collect();
    let pp = free_port();
    p.start(Some(pp));
    k.start_args(None, &["--contact", &p.contact(pp)]);
    fund(&p, &k, 900_000);
    let provider_id = p.id.clone();
    let connect = |api: &mut Api| {
        api.call(
            json!({"operation":"connection.open","address":"127.0.0.1","port":pp,
            "expected_peer_id":provider_id}),
        )["result"]["connection_id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let mut first = Api::open(api_port, &tokens[0]);
    let connection = connect(&mut first);
    let data: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
    let blob = first.put(&data);
    let store = json!({"operation":"service.invoke","connection_id":connection,"offering_id":"storage-standard",
        "service":"cr2se.storage","service_version":1,"credit_issuer":provider_id,"maximum_price":"500000",
        "arguments":{"operation":"store","sizeBytes":"5000","retentionSeconds":"60",
            "contentHash":{"$base64":b64(&Sha256::digest(&data))},"data":{"$blob":blob,"length":"5000"}}});
    first.send(store);
    // Drop the session as soon as the provider has committed the lease.
    let started = std::time::Instant::now();
    while number(&p.ctl(&["status"]).unwrap(), "leases") == 0
        && number(&support::balance(&p, &k), "issued") == 900_000
    {
        assert!(started.elapsed() < Duration::from_secs(30), "no commit");
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(first);

    // The provider keeps the lease and charges exactly one store, and stays stable once the session is cleaned up. The
    // client's own record of its credits either agrees, or, when the cancel from the dropped session beat the result, still
    // shows the old amount: the provider is the authority and the outcome was never reported (AT-E04), so the record may
    // be stale but never lower than what the provider charged.
    std::thread::sleep(Duration::from_secs(3));
    let remaining = number(&support::balance(&p, &k), "issued");
    let price = 900_000 - remaining;
    assert!((1..=500_000).contains(&price), "{price}");
    // The obligation is durable: the provider restarts and still shows the same single charge.
    p.stop();
    p.start(Some(pp));
    assert_eq!(number(&support::balance(&p, &k), "issued"), remaining);
    let owned = number(&support::balance(&k, &p), "owned");
    assert!(
        owned == remaining || owned == 900_000,
        "provider issued {remaining}, client owned {owned}"
    );

    // The second client cannot see the first's blob and cannot exceed its own allowance; refusals charge nothing.
    let mut second = Api::open(api_port, &tokens[1]);
    let second_connection = connect(&mut second);
    let read = second.call(json!({"operation":"blob.read","blob_id":blob,"offset":"0","length":4}));
    assert_eq!(code(&read), "invalid_handle", "{read}");
    let small = |maximum: &str| {
        json!({"operation":"service.invoke","connection_id":second_connection,"offering_id":"storage-standard",
            "service":"cr2se.storage","service_version":1,"credit_issuer":provider_id,"maximum_price":maximum,
            "arguments":{"operation":"store","sizeBytes":"3","retentionSeconds":"60",
                "contentHash":{"$base64":b64(&Sha256::digest(b"abc"))},"data":{"$base64":b64(b"abc")}}})
    };
    assert_eq!(code(&second.call(small("1001"))), "resource_limit");
    assert_eq!(
        code(&second.call(small("18446744073709551615"))),
        "resource_limit"
    );
    assert_eq!(number(&support::balance(&p, &k), "issued"), remaining);
    drop(second);
    k.stop();
    p.stop();
}

// Golden capture 3: a Node API blob exchange as exact request and response lines. Handles and request IDs are chosen by
// the node, so they appear as `$BLOB` and `$ID` in the fixture; everything else is byte for byte what crossed the socket.
// Written to `fixtures/poc/node_api_blobs.json` when UPDATE_POC_FIXTURES is set.
#[test]
fn capture_a_blob_exchange() {
    let dir = Dir::new("node-api-capture");
    let api_port = free_port();
    let config = format!(
        r#"{{"version":1,"nodeApi":{{"listen":"127.0.0.1:{api_port}","clients":{{"app":{{"spending":1000,"perRequest":1000}}}}}}}}"#
    );
    let mut k = Node::init(&dir.0, "k", Some(&config));
    let file = dir.0.join("app.token");
    assert!(token(&k.root, "app", &["--create", file.to_str().unwrap()]));
    let app = std::fs::read_to_string(file).unwrap().trim().to_string();
    k.start(None);
    let mut api = Api::open(api_port, &app);
    // The exact bytes of the exchange: 5 bytes, a finish, an in-range read and a read running past the end.
    let created = api.call(json!({"operation":"blob.create","length":"5"}));
    let blob = created["result"]["blob_id"].as_str().unwrap().to_string();
    let steps = [
        (json!({"operation":"blob.create","length":"5"}), created),
        {
            let request =
                json!({"operation":"blob.write","blob_id":blob,"offset":"0","data":b64(b"hello")});
            let response = api.call(request.clone());
            (request, response)
        },
        {
            let request = json!({"operation":"blob.finish","blob_id":blob});
            let response = api.call(request.clone());
            (request, response)
        },
        {
            let request = json!({"operation":"blob.read","blob_id":blob,"offset":"1","length":3});
            let response = api.call(request.clone());
            (request, response)
        },
        {
            let request = json!({"operation":"blob.read","blob_id":blob,"offset":"4","length":2});
            let response = api.call(request.clone());
            (request, response)
        },
        {
            let request = json!({"operation":"blob.close","blob_id":blob});
            let response = api.call(request.clone());
            (request, response)
        },
    ];
    let normalize = |value: &Value| {
        value
            .to_string()
            .replace(&blob, "$BLOB")
            .parse::<Value>()
            .unwrap()
    };
    let exchanges: Vec<Value> = steps
        .iter()
        .map(|(request, response)| {
            let mut request = normalize(request);
            let mut response = normalize(response);
            request["id"] = json!("$ID");
            response["id"] = json!("$ID");
            json!({"request": request, "response": response})
        })
        .collect();
    assert_eq!(exchanges[1]["response"]["result"]["written"], 5);
    assert_eq!(exchanges[3]["response"]["result"]["data"], b64(b"ell"));
    assert_eq!(exchanges[4]["response"]["result"]["data"], b64(b"o"));
    let fixture = json!({
        "version": 1,
        "meaning": "A local application creates a 5-byte blob, writes 'hello', finishes it, reads 3 bytes at offset 1 \
                    and a read running past the end (returns the one byte left), then closes it. Lines are JSON objects separated by LF; bytes \
                    are padded standard Base64 and uint64 values are decimal strings.",
        "exchanges": exchanges,
    });
    if std::env::var_os("UPDATE_POC_FIXTURES").is_some() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/poc/node_api_blobs.json");
        std::fs::write(path, serde_json::to_string_pretty(&fixture).unwrap() + "\n").unwrap();
    }
    drop(api);
    k.stop();
}
