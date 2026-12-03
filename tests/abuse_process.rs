//! The PoC abuse cases over real processes (plan 22 step 15, CR2SE PoC guide "Crash and abuse cases").
//!
//! - Messaging removal repeated with the original removal ID is never applied or charged twice; a conflicting removal ID,
//!   a stale expected expiry, and another sender's or an unknown placement are refused without charge, the last two
//!   identically, so a refusal never reveals whether a placement exists.
//! - Storage renewal with a stale expected expiry is refused. A wall clock moved ahead across a restart does not expire a
//!   lease (retention is measured in elapsed time); once the retention has really elapsed, retrieve and renewal are
//!   refused. No refusal charges anything.
//! - Two spends that each fit but together exceed the balance: at most one is charged.
//! - The Node API refuses invalid Base64, duplicate JSON members, malformed schemas, uint64 overflow, price overflow and
//!   oversized lengths, before allocating for them, and keeps serving.
#![cfg(target_os = "linux")]
mod support;
use serde_json::{Value, json};
use std::time::Duration;
use support::{
    Dir, Node,
    api::{Api, b64, token},
    balance, free_port, fund, number,
};

/// A Messaging server that also offers Storage.
const SERVER: &str = r#"{"version":1,"messaging":{}}"#;

// A response's error code, or "" for a success.
fn code(response: &Value) -> &str {
    response["error"]["code"].as_str().unwrap_or("")
}

// A client configuration whose Node API listens on `port` for one generous client named `app`.
fn api_client(port: u16) -> String {
    format!(
        r#"{{"version":1,"nodeApi":{{"listen":"127.0.0.1:{port}","clients":{{"app":{{"spending":10000000,"perRequest":5000000}}}}}}}}"#
    )
}

// Write `owner`'s credential where a sender can read it, and return the file path.
fn credential(dir: &Dir, owner: &Node) -> String {
    let path = dir.0.join(format!("{}.credential", &owner.id[6..14]));
    std::fs::write(&path, owner.ctl(&["credential"]).unwrap().to_string()).unwrap();
    path.to_str().unwrap().to_string()
}

// Send a short message from `sender` to `recipient` through `server`, returning the placement entry of the reply.
fn send(dir: &Dir, sender: &Node, recipient: &Node, server: &str) -> Value {
    let message = dir.0.join("message");
    std::fs::write(&message, b"abuse case message").unwrap();
    let sent = sender
        .ctl(&[
            "message-send",
            "--to",
            &recipient.id,
            "--credential",
            &credential(dir, recipient),
            "--file",
            message.to_str().unwrap(),
            "--via",
            server,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100000",
        ])
        .unwrap();
    assert!(sent["servers"][0]["error"].is_null(), "{sent}");
    sent["servers"][0].clone()
}

// A Node API bytes value from hex text.
fn bytes(hex: &str) -> Value {
    let raw: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    json!({"$base64": b64(&raw)})
}

// A Messaging invocation through the Node API with exact `arguments`.
fn messaging(connection: &str, server: &str, arguments: Value) -> Value {
    json!({"operation":"service.invoke","connection_id":connection,"offering_id":"messaging-standard",
        "service":"cr2se.messaging","service_version":1,"credit_issuer":server,"maximum_price":"100000",
        "arguments":arguments})
}

// Messaging placement and removal IDs over real nodes, driven with exact arguments through the Node API.
#[test]
fn messaging_ids_are_original_or_refused_without_disclosure() {
    let dir = Dir::new("abuse-messaging");
    let api_port = free_port();
    let mut s = Node::init(&dir.0, "s", Some(SERVER));
    let mut k = Node::init(&dir.0, "k", Some(&api_client(api_port)));
    let mut c = Node::init(&dir.0, "c", None);
    assert!(token(
        &k.root,
        "app",
        &["--create", dir.0.join("app.token").to_str().unwrap()]
    ));
    let app = std::fs::read_to_string(dir.0.join("app.token")).unwrap();
    let sp = free_port();
    s.start(Some(sp));
    let contact = s.contact(sp);
    k.start_args(None, &["--contact", &contact]);
    c.start_args(None, &["--contact", &contact]);
    fund(&s, &k, 100_000);
    fund(&s, &c, 100_000);
    let mine = send(&dir, &k, &c, &contact);
    let theirs = send(&dir, &c, &k, &contact);

    let mut api = Api::open(api_port, app.trim());
    let opened = api.call(
        json!({"operation":"connection.open","address":"127.0.0.1","port":sp,
        "expected_peer_id":s.id}),
    );
    let connection = opened["result"]["connection_id"]
        .as_str()
        .unwrap()
        .to_string();
    let placement = bytes(mine["placementId"].as_str().unwrap());
    let foreign = bytes(theirs["placementId"].as_str().unwrap());
    let unknown = json!({"$base64": b64(&[0x5a; 32])});
    let expires = number(&mine, "expiresAt");
    // The server's view of what k holds; a refused or repeated request must leave it unchanged.
    let issued = |s: &Node| number(&balance(s, &k), "issued");
    let mut call = |arguments: Value| api.call(messaging(&connection, &s.id, arguments));
    let remove = |placement: &Value, removal: u8, expected: u64| {
        json!({"operation":"remove","placementId":placement,"removalId":{"$base64": b64(&[removal; 32])},
            "expectedExpiresAt":expected.to_string(),"minimumReleaseCredits":"0"})
    };

    // A renewal whose expected expiry is stale is refused and charges nothing.
    let before = issued(&s);
    let stale = call(json!({"operation":"renew","placementId":placement,
        "expectedExpiresAt":(expires - 1).to_string(),"additionalSeconds":"60"}));
    assert_eq!(code(&stale), "conflict", "{stale}");
    assert_eq!(issued(&s), before, "{stale}");

    // The first removal commits. Sending it again as a fresh invocation with the original removal ID is answered by the
    // server as a replay of recorded work: nothing is applied or charged again, and the requester, which cannot tell the
    // refusal from a lost result, reports it as unknown. (The no-quote retransmission that returns the recorded output is
    // MS-08 and MS-12 at library and endpoint level; the node exposes no retry command yet.)
    let first = call(remove(&placement, 1, expires));
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(first["result"]["service_result"]["removed"], true);
    let after_first = issued(&s);
    for _ in 0..2 {
        let again = call(remove(&placement, 1, expires));
        assert_eq!(code(&again), "outcome_unknown", "{again}");
        assert_eq!(issued(&s), after_first, "{again}");
    }
    // A conflicting removal ID for the removed placement is refused without charge.
    let conflicting = call(remove(&placement, 2, expires));
    assert_eq!(code(&conflicting), "not_authorized", "{conflicting}");
    assert_eq!(issued(&s), after_first, "{conflicting}");

    // Another sender's placement and a placement that never existed are refused the same way, without charge.
    let other = call(remove(&foreign, 3, expires));
    let absent = call(remove(&unknown, 3, expires));
    assert_eq!(code(&other), "not_authorized", "{other}");
    assert_eq!(other["error"], absent["error"], "{other} {absent}");
    let other = call(json!({"operation":"status","placementId":foreign}));
    let absent = call(json!({"operation":"status","placementId":unknown}));
    assert_eq!(code(&other), "not_authorized", "{other}");
    assert_eq!(other["error"], absent["error"], "{other} {absent}");
    assert_eq!(issued(&s), after_first);
    eprintln!(
        "abuse messaging | stale {} | conflicting {} | foreign {}",
        code(&stale),
        code(&conflicting),
        code(&other)
    );
    drop(api);
    k.stop();
    c.stop();
    s.stop();
}

// Store `data` at `contact` from `node` for 60 seconds within `spend`.
fn store(
    dir: &Dir,
    node: &Node,
    contact: &str,
    name: &str,
    data: &[u8],
    spend: u64,
) -> Result<Value, String> {
    let file = dir.0.join(name);
    std::fs::write(&file, data).unwrap();
    node.ctl(&[
        "store",
        "--contact",
        contact,
        "--file",
        file.to_str().unwrap(),
        "--retention-seconds",
        "60",
        "--max-spend",
        &spend.to_string(),
    ])
}

// A stale expected expiry is refused. A wall clock moved two minutes ahead across a restart does not expire a 60-second
// lease, because Storage measures retention in elapsed time and an unverified reboot interval cannot expire data. Once 60
// real seconds have passed, retrieve and renewal are refused. No refusal charges anything.
#[test]
fn stale_and_expired_storage_requests_are_refused_without_charge() {
    let dir = Dir::new("abuse-expiry");
    let mut p = Node::init(&dir.0, "p", None);
    let mut r = Node::init(&dir.0, "r", None);
    let pp = free_port();
    p.start(Some(pp));
    r.start(None);
    fund(&p, &r, 100_000);
    let contact = p.contact(pp);
    r.ctl(&["fetch", "--contact", &contact]).unwrap();
    let stored_at = std::time::Instant::now();
    let stored = store(&dir, &r, &contact, "object", b"expiring object", 100_000).unwrap();
    let lease = stored["leaseId"].as_str().unwrap().to_string();
    let expires = number(&stored, "expiresAt");
    let retention = Duration::from_secs(expires - number(&stored, "acceptedAt"));
    let issued = |p: &Node, r: &Node| number(&balance(p, r), "issued");
    let renew = |r: &Node, expected: u64| {
        r.ctl(&[
            "renew",
            "--lease",
            &lease,
            "--seconds",
            "60",
            "--max-spend",
            "100000",
            "--expected-expiry",
            &expected.to_string(),
        ])
    };
    let retrieve = |r: &Node| r.ctl(&["retrieve", "--lease", &lease, "--max-spend", "100000"]);
    let before = issued(&p, &r);
    let stale = renew(&r, expires - 1).unwrap_err();
    assert_eq!(issued(&p, &r), before, "{stale}");

    // Both nodes restart two minutes ahead; the lease is still active and served at its normal price.
    p.stop();
    r.stop();
    for node in [&mut p, &mut r] {
        node.env
            .push(("TALKSPHERE_TEST_CLOCK_OFFSET_SECONDS".into(), "120".into()));
    }
    p.start(Some(pp));
    r.start(None);
    r.ctl(&["fetch", "--contact", &contact]).unwrap();
    let still = retrieve(&r).unwrap();
    assert_eq!(still["wholeObjectHashChecked"], true, "{still}");

    // After the retention has really elapsed, retrieve and renewal are refused without charge.
    let wait = (retention + Duration::from_secs(3)).saturating_sub(stored_at.elapsed());
    std::thread::sleep(wait);
    let before = issued(&p, &r);
    let retrieved = retrieve(&r).unwrap_err();
    let renewed = renew(&r, expires).unwrap_err();
    assert_eq!(issued(&p, &r), before, "{retrieved} {renewed}");
    eprintln!("abuse expiry | stale {stale} | retrieve {retrieved} | renew {renewed}");
    p.stop();
    r.stop();
}

// Two stores that each fit the requester's credits but together exceed them run at the same time: at most one is
// charged, and neither balance underflows.
#[test]
fn two_spends_that_together_exceed_the_balance_charge_at_most_one() {
    let dir = Dir::new("abuse-spends");
    let mut p = Node::init(&dir.0, "p", None);
    let mut r = Node::init(&dir.0, "r", None);
    let pp = free_port();
    p.start(Some(pp));
    r.start(None);
    let contact = p.contact(pp);
    // Learn one store's price with ample credits, then fund another requester with one and a half of it.
    fund(&p, &r, 100_000);
    r.ctl(&["fetch", "--contact", &contact]).unwrap();
    let price = number(
        &store(&dir, &r, &contact, "probe", b"spend probe 1", 100_000).unwrap(),
        "price",
    );
    let mut q = Node::init(&dir.0, "q", None);
    q.start(None);
    let funding = price + price / 2;
    fund(&p, &q, funding);
    q.ctl(&["fetch", "--contact", &contact]).unwrap();
    let results: Vec<Result<Value, String>> = std::thread::scope(|scope| {
        let first = scope.spawn(|| store(&dir, &q, &contact, "one", b"spend probe 2", funding));
        let second = scope.spawn(|| store(&dir, &q, &contact, "two", b"spend probe 3", funding));
        vec![first.join().unwrap(), second.join().unwrap()]
    });
    let succeeded = results.iter().filter(|r| r.is_ok()).count();
    assert!(succeeded <= 1, "{results:?}");
    let issued = number(&balance(&p, &q), "issued");
    let owned = number(&balance(&q, &p), "owned");
    assert_eq!(funding - issued, price * succeeded as u64, "{results:?}");
    assert!(owned <= funding);
    eprintln!("abuse spends | price {price} | funding {funding} | results {results:?}");
    p.stop();
    q.stop();
    r.stop();
}

// Malformed and extreme Node API input over a real session: each is refused, nothing is charged, and the node keeps
// serving new sessions afterwards.
#[test]
fn the_node_api_refuses_malformed_and_extreme_input() {
    let dir = Dir::new("abuse-api");
    let api_port = free_port();
    let mut p = Node::init(&dir.0, "p", None);
    let mut k = Node::init(&dir.0, "k", Some(&api_client(api_port)));
    assert!(token(
        &k.root,
        "app",
        &["--create", dir.0.join("app.token").to_str().unwrap()]
    ));
    let app = std::fs::read_to_string(dir.0.join("app.token")).unwrap();
    let app = app.trim();
    let pp = free_port();
    p.start(Some(pp));
    k.start_args(None, &["--contact", &p.contact(pp)]);
    fund(&p, &k, 100_000);
    let mut api = Api::open(api_port, app);
    let opened = api.call(
        json!({"operation":"connection.open","address":"127.0.0.1","port":pp,
        "expected_peer_id":p.id}),
    );
    let connection = opened["result"]["connection_id"]
        .as_str()
        .unwrap()
        .to_string();
    let invoke = |maximum: &str, arguments: Value| {
        json!({"operation":"service.invoke","connection_id":connection,"offering_id":"storage-standard",
            "service":"cr2se.storage","service_version":1,"credit_issuer":p.id,"maximum_price":maximum,
            "arguments":arguments})
    };
    let data = b"abc";
    let hash = {
        use sha2::{Digest, Sha256};
        json!({"$base64": b64(&Sha256::digest(data))})
    };
    let good = |size: &str, retention: &str, hash: Value| {
        json!({"operation":"store","sizeBytes":size,"retentionSeconds":retention,"contentHash":hash,
            "data":{"$base64": b64(data)}})
    };
    let issued = || number(&balance(&p, &k), "issued");
    let before = issued();
    let mut seen = Vec::new();
    let mut expect = |name: &str, response: Value, codes: &[&str]| {
        assert!(codes.contains(&code(&response)), "{name}: {response}");
        seen.push(format!("{name}={}", code(&response)));
    };

    // Invalid Base64, a malformed argument schema, uint64 overflow, the uint64 maximum and a price overflow.
    expect(
        "invalid base64",
        api.call(invoke("1000", good("3", "60", json!({"$base64":"!!!="})))),
        &["invalid_request"],
    );
    expect(
        "schema",
        api.call(invoke("1000", json!("not an object"))),
        &["invalid_request"],
    );
    expect(
        "uint64 overflow",
        api.call(invoke(
            "18446744073709551616",
            good("3", "60", hash.clone()),
        )),
        &["invalid_request"],
    );
    expect(
        "uint64 maximum",
        api.call(invoke(
            "18446744073709551615",
            good("3", "60", hash.clone()),
        )),
        &["resource_limit"],
    );
    expect(
        "price overflow",
        api.call(invoke(
            "1000",
            good("3", "18446744073709551615", hash.clone()),
        )),
        &["resource_limit"],
    );
    expect(
        "size mismatch",
        api.call(invoke("1000", good("18446744073709551615", "60", hash))),
        &["resource_limit"],
    );
    // A blob of the largest declared length is refused before anything is allocated for it.
    expect(
        "large blob",
        api.call(json!({"operation":"blob.create","length":"18446744073709551615"})),
        &["resource_limit"],
    );
    assert_eq!(issued(), before);
    eprintln!("abuse api | {}", seen.join(" | "));

    // A duplicate member closes the session; so does a line longer than the 1 MiB limit.
    api.send_raw(
        "{\"id\":\"d\",\"operation\":\"connections.list\",\"operation\":\"connections.list\"}\n",
    );
    assert!(
        api.line().is_none(),
        "a duplicate member did not close the session"
    );
    let mut long = Api::open(api_port, app);
    long.send_raw(&format!("{{\"id\":\"{}\"}}\n", "x".repeat(1_048_577)));
    assert!(
        long.line().is_none(),
        "an oversized line did not close the session"
    );

    // The node still serves a fresh session and charged nothing.
    let mut fresh = Api::open(api_port, app);
    assert_eq!(
        fresh.call(json!({"operation":"connections.list"}))["ok"],
        true
    );
    assert_eq!(issued(), before);
    drop((fresh, long, api));
    k.stop();
    p.stop();
}
