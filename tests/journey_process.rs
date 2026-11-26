//! The full client journey over real `serve --node-root` processes: servers that accept connections and provide Messaging and
//! hosted publications, and clients that only connect outward and drive everything through `node-ctl`.
#![cfg(target_os = "linux")]
mod support;
use std::time::Duration;
use support::{Dir, Node, balance, free_port, fund, number, text};

// A server node configuration that provides Messaging and hosted publications beside the default Storage offering.
const SERVER: &str = r#"{"version":1,"messaging":{},"hostedPublications":{}}"#;
// A client node configuration: it never accepts connections (it is started without a listener contact for others) and
// provides only the Storage the servers want, over the connections it opens itself.
const CLIENT: &str = r#"{"version":1}"#;

// Poll until `check` holds or fail with `message`.
fn eventually(message: &str, timeout: Duration, mut check: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + timeout;
    while !check() {
        assert!(std::time::Instant::now() < deadline, "{message}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

// A server and two outbound-only clients: the sender encrypts to the recipient's out-of-band credential and stores the message
// at the server; the recipient, which never accepts connections, discovers and reads it once, paying exactly; the sender sees
// the receipt. Plaintext only ever appears in the files the operators named.
#[test]
fn a_message_reaches_an_outbound_only_recipient_through_a_server() {
    let dir = Dir::new("journey-message");
    let mut server = Node::init(&dir.0, "server", Some(SERVER));
    let mut alice = Node::init(&dir.0, "alice", Some(CLIENT));
    let mut bob = Node::init(&dir.0, "bob", Some(CLIENT));
    let port = free_port();
    server.start(Some(port));
    let contact = server.contact(port);
    alice.start_args(None, &["--contact", &contact]);
    bob.start_args(None, &["--contact", &contact]);
    fund(&server, &alice, 1000);
    fund(&server, &bob, 1000);
    eventually(
        "the clients never connected",
        Duration::from_secs(20),
        || number(&server.ctl(&["status"]).unwrap(), "connections") == 2,
    );
    // Bob shares his credential out of band; Alice sends to it.
    let credential = dir.0.join("bob.credential");
    std::fs::write(&credential, bob.ctl(&["credential"]).unwrap().to_string()).unwrap();
    let secret = dir.0.join("secret.txt");
    std::fs::write(&secret, b"meet at noon").unwrap();
    let sent = alice
        .ctl(&[
            "message-send",
            "--to",
            &bob.id,
            "--credential",
            credential.to_str().unwrap(),
            "--file",
            secret.to_str().unwrap(),
            "--via",
            &server.id,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100000",
        ])
        .unwrap();
    let stored = &sent["servers"][0];
    assert!(stored["error"].is_null(), "{sent}");
    let message = text(&sent, "messageId");
    let store_price = number(stored, "price");
    assert_eq!(
        number(&balance(&alice, &server), "owned"),
        1000 - store_price
    );
    assert!(!sent.to_string().contains("meet at noon"));
    // Bob discovers it over his own connection and reads it into a new file.
    let inbox = bob
        .ctl(&["message-inbox", "--via", &server.id, "--max-spend", "100"])
        .unwrap();
    assert_eq!(
        inbox["messages"][0]["messageId"],
        message.as_str(),
        "{inbox}"
    );
    assert_eq!(inbox["messages"][0]["sender"], alice.id.as_str());
    let output = dir.0.join("read.txt");
    let read = bob
        .ctl(&[
            "message-read",
            "--message",
            &message,
            "--output",
            output.to_str().unwrap(),
            "--max-spend",
            "100",
        ])
        .unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), b"meet at noon");
    assert_eq!(read["sender"], alice.id.as_str());
    assert!(!read.to_string().contains("meet at noon"));
    // A second read is a duplicate and is not paid for again.
    let owned = number(&balance(&bob, &server), "owned");
    let again = bob
        .ctl(&[
            "message-read",
            "--message",
            &message,
            "--output",
            dir.0.join("again").to_str().unwrap(),
            "--max-spend",
            "100",
        ])
        .unwrap_err();
    assert!(
        again.contains("no discovered copy") || again.contains("duplicate"),
        "{again}"
    );
    assert_eq!(number(&balance(&bob, &server), "owned"), owned);
    // Alice sees the recovery receipt.
    let status = alice
        .ctl(&[
            "message-status",
            "--placement",
            &text(stored, "placementId"),
            "--provider",
            &server.id,
            "--max-spend",
            "10",
        ])
        .unwrap();
    assert_eq!(status["state"], "recovered");
}

// Two servers host a profile page and feed posts for a publisher that never accepts connections; a reader fetches the best
// verified page into a new directory and follows the hosted feed and one server's direct feed, merging both into one view.
#[test]
fn pages_and_feeds_reach_readers_from_two_servers() {
    let dir = Dir::new("journey-publish");
    let direct_server = r#"{"version":1,"messaging":{},"hostedPublications":{},"feeds":{}}"#;
    let mut s1 = Node::init(&dir.0, "s1", Some(direct_server));
    let mut s2 = Node::init(&dir.0, "s2", Some(SERVER));
    let mut publisher = Node::init(&dir.0, "publisher", Some(CLIENT));
    let mut reader = Node::init(&dir.0, "reader", Some(CLIENT));
    let (p1, p2) = (free_port(), free_port());
    s1.start(Some(p1));
    s2.start(Some(p2));
    let (c1, c2) = (s1.contact(p1), s2.contact(p2));
    let both = format!("{c1},{c2}");
    for client in [&mut publisher, &mut reader] {
        client.start_args(None, &["--contact", &c1, "--contact", &c2]);
    }
    for server in [&s1, &s2] {
        fund(server, &publisher, 10_000);
        fund(server, &reader, 10_000);
    }
    // The publisher signs a two-file site once and stores it at both servers.
    let site = dir.0.join("site");
    std::fs::create_dir_all(site.join("img")).unwrap();
    std::fs::write(site.join("index.html"), b"<h1>Profile</h1>").unwrap();
    std::fs::write(site.join("img").join("me.svg"), b"<svg/>").unwrap();
    let published = publisher
        .ctl(&[
            "page-publish",
            "--dir",
            site.to_str().unwrap(),
            "--via",
            &both,
            "--retention-seconds",
            "600",
            "--max-spend",
            "1000",
        ])
        .unwrap();
    for host in published["hosts"].as_array().unwrap() {
        assert_eq!(host["stored"], 3, "{published}");
    }
    let page_dir = dir.0.join("fetched");
    let fetched = reader
        .ctl(&[
            "page-get",
            "--publisher",
            &publisher.id,
            "--via",
            &both,
            "--output",
            page_dir.to_str().unwrap(),
            "--max-spend",
            "1000",
        ])
        .unwrap();
    assert_eq!(fetched["complete"], true, "{fetched}");
    assert_eq!(fetched["equivocating"], false);
    assert_eq!(
        std::fs::read(page_dir.join("index.html")).unwrap(),
        b"<h1>Profile</h1>"
    );
    assert_eq!(
        std::fs::read(page_dir.join("img").join("me.svg")).unwrap(),
        b"<svg/>"
    );
    // A hosted post at both servers and a post on s1's own direct feed, merged for the reader.
    let posted = publisher
        .ctl(&[
            "feed-post",
            "--body",
            "hello from a phone",
            "--via",
            &both,
            "--retention-seconds",
            "600",
            "--max-spend",
            "1000",
        ])
        .unwrap();
    assert!(
        posted["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["error"].is_null()),
        "{posted}"
    );
    s1.ctl(&["feed-post", "--body", "server news", "--own-feed"])
        .unwrap();
    reader
        .ctl(&[
            "feed-follow",
            "--publisher",
            &publisher.id,
            "--hosts",
            &both,
        ])
        .unwrap();
    reader
        .ctl(&["feed-follow", "--publisher", &s1.id, "--direct", &c1])
        .unwrap();
    let read = reader.ctl(&["feed-read", "--max-spend", "1000"]).unwrap();
    let bodies: Vec<&str> = read["posts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["body"].as_str().unwrap())
        .collect();
    assert!(
        bodies.contains(&"hello from a phone") && bodies.contains(&"server news"),
        "{read}"
    );
    // The hosted post is one post although both servers hold it.
    assert_eq!(
        bodies
            .iter()
            .filter(|b| **b == "hello from a phone")
            .count(),
        1
    );
    assert!(read["conflicts"].as_array().unwrap().is_empty());
    // The merged view survives without contacting anyone.
    let shown = reader.ctl(&["feed-show"]).unwrap();
    assert_eq!(shown["posts"].as_array().unwrap().len(), 2);
}

// Clients with no granted credits earn the server's credits by holding its wanted objects over their own connections, then spend
// them on Messaging at that server; the server then protects the stored message as a replica item at a contributing client.
#[test]
fn earned_credits_buy_messaging_and_hosted_content_is_protected() {
    let dir = Dir::new("journey-earn");
    let mut server = Node::init(&dir.0, "server", Some(SERVER));
    server.set_policy(
        r#"{"version":1,"quota":{"requestsPerMinute":600},
            "credit":{"wanted":{"creditsPerObject":50,"maximumObjectBytes":4096,"retentionSeconds":600}},
            "redundancy":{"target":1,"checkSeconds":30,"renewBeforeSeconds":60,"maxSpend":1000,"retrySeconds":1},
            "trust":{"contribution":200000,"ceiling":600000}}"#,
    );
    let mut alice = Node::init(&dir.0, "alice", Some(CLIENT));
    let mut bob = Node::init(&dir.0, "bob", Some(CLIENT));
    let port = free_port();
    server.start(Some(port));
    let contact = server.contact(port);
    for client in [&mut alice, &mut bob] {
        client.start_args(None, &["--contact", &contact]);
        client
            .ctl(&["trust", "--peer", &server.id, "--millionths", "1"])
            .unwrap();
    }
    eventually(
        "the clients never connected",
        Duration::from_secs(20),
        || number(&server.ctl(&["status"]).unwrap(), "connections") == 2,
    );
    // Each client earns exactly the published credits by holding one queued object; nothing was granted.
    for (client, name) in [(&alice, "a"), (&bob, "b")] {
        let object = dir.0.join(name);
        std::fs::write(&object, b"server data to hold").unwrap();
        server
            .ctl(&["wanted-add", "--file", object.to_str().unwrap()])
            .unwrap();
        client.ctl(&["fulfil", "--contact", &server.id]).unwrap();
        assert_eq!(number(&balance(client, &server), "owned"), 50);
    }
    // Alice spends earned credits on Messaging at that server.
    let credential = dir.0.join("bob.credential");
    std::fs::write(&credential, bob.ctl(&["credential"]).unwrap().to_string()).unwrap();
    let note = dir.0.join("note");
    std::fs::write(&note, b"paid with earned credits").unwrap();
    let sent = alice
        .ctl(&[
            "message-send",
            "--to",
            &bob.id,
            "--credential",
            credential.to_str().unwrap(),
            "--file",
            note.to_str().unwrap(),
            "--via",
            &server.id,
            "--retention-seconds",
            "600",
            "--max-spend",
            "50",
        ])
        .unwrap();
    let price = number(&sent["servers"][0], "price");
    assert!(price > 0 && price <= 50, "{sent}");
    assert_eq!(number(&balance(&alice, &server), "owned"), 50 - price);
    // The server protects the pending message as a sealed replica item.
    eventually(
        "the message was never protected",
        Duration::from_secs(20),
        || {
            server.ctl(&["replicas"]).unwrap()["protected"]
                .as_array()
                .is_some_and(|p| p.iter().any(|e| e["source"] == "messaging"))
        },
    );
    // A contributing client receives that item and earns again.
    bob.ctl(&["fulfil", "--contact", &server.id]).unwrap();
    assert_eq!(number(&balance(&bob, &server), "owned"), 100);
}
