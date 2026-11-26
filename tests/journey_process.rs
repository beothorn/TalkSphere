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

// Wanted terms and redundancy for the journey servers: each contribution earns 200 credits, one replica is the target, and an early
// removal releases half of what the placement was paid.
const SERVER_POLICY: &str = r#"{"version":1,"quota":{"requestsPerMinute":2000},
    "credit":{"releasePercent":50,"wanted":{"creditsPerObject":200,"maximumObjectBytes":4096,"retentionSeconds":600}},
    "redundancy":{"target":1,"checkSeconds":60,"renewBeforeSeconds":60,"maxSpend":1000,"retrySeconds":1},
    "trust":{"contribution":200000,"ceiling":600000}}"#;

// Owned credits of `node` at `issuer`.
fn owned(node: &Node, issuer: &Node) -> u64 {
    number(&balance(node, issuer), "owned")
}

// The whole journey over two servers and three outbound-only clients, each a separate process: clients earn each server's credits
// by holding its data, publish a profile page and a feed post at both servers, read each other's, and exchange an encrypted
// message while the recipient is offline; the sender sees the receipt, removes the unneeded replica for release credits, and each
// server keeps the content it hosts as replica items. Every balance change is checked against the quoted price.
#[test]
fn the_journey_across_two_servers_and_several_clients() {
    let dir = Dir::new("journey-full");
    let mut s1 = Node::init(&dir.0, "s1", Some(SERVER));
    let mut s2 = Node::init(&dir.0, "s2", Some(SERVER));
    let mut alice = Node::init(&dir.0, "alice", Some(CLIENT));
    let mut bob = Node::init(&dir.0, "bob", Some(CLIENT));
    let mut carol = Node::init(&dir.0, "carol", Some(CLIENT));
    let (p1, p2) = (free_port(), free_port());
    for (server, port) in [(&mut s1, p1), (&mut s2, p2)] {
        server.set_policy(SERVER_POLICY);
        server.start(Some(port));
    }
    let (c1, c2) = (s1.contact(p1), s2.contact(p2));
    let via = format!("{},{}", s1.id, s2.id);
    for client in [&mut alice, &mut bob, &mut carol] {
        client.start_args(None, &["--contact", &c1, "--contact", &c2]);
        for server in [&s1.id, &s2.id] {
            client
                .ctl(&["trust", "--peer", server, "--millionths", "1"])
                .unwrap();
        }
    }
    let servers = [&s1, &s2];
    for server in servers {
        eventually(
            "the clients never connected",
            Duration::from_secs(20),
            || number(&server.ctl(&["status"]).unwrap(), "connections") == 3,
        );
    }
    // Every client earns 200 credits at each server by holding one of its objects; nothing is granted.
    for (s, server) in servers.into_iter().enumerate() {
        for (c, client) in [&alice, &bob, &carol].into_iter().enumerate() {
            let object = dir.0.join(format!("object-{s}-{c}"));
            std::fs::write(&object, format!("server {s} data for client {c}")).unwrap();
            server
                .ctl(&["wanted-add", "--file", object.to_str().unwrap()])
                .unwrap();
            client.ctl(&["fulfil", "--contact", &server.id]).unwrap();
            assert_eq!(owned(client, server), 200);
        }
    }
    // Alice publishes her profile page and a post at both servers; each host's charge comes out of her earned credits there.
    let site = dir.0.join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("index.html"), b"<h1>Alice</h1>").unwrap();
    let published = alice
        .ctl(&[
            "page-publish",
            "--dir",
            site.to_str().unwrap(),
            "--via",
            &via,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100",
        ])
        .unwrap();
    let posted = alice
        .ctl(&[
            "feed-post",
            "--body",
            "hello everyone",
            "--via",
            &via,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100",
        ])
        .unwrap();
    for (s, server) in servers.into_iter().enumerate() {
        let spent = number(&published["hosts"][s], "price") + number(&posted["hosts"][s], "price");
        assert_eq!(owned(&alice, server), 200 - spent, "{published} {posted}");
    }
    // Carol reads Alice's page and feed from both servers.
    let carol_page = dir.0.join("carol-page");
    let page = carol
        .ctl(&[
            "page-get",
            "--publisher",
            &alice.id,
            "--via",
            &via,
            "--output",
            carol_page.to_str().unwrap(),
            "--max-spend",
            "100",
        ])
        .unwrap();
    assert_eq!(page["complete"], true, "{page}");
    assert_eq!(
        std::fs::read(carol_page.join("index.html")).unwrap(),
        b"<h1>Alice</h1>"
    );
    carol
        .ctl(&["feed-follow", "--publisher", &alice.id, "--hosts", &via])
        .unwrap();
    let feed = carol.ctl(&["feed-read", "--max-spend", "100"]).unwrap();
    assert_eq!(feed["posts"].as_array().unwrap().len(), 1, "{feed}");
    assert_eq!(feed["posts"][0]["body"], "hello everyone");
    // Bob shares his credential and goes offline; Alice's message waits for him at both servers.
    let credential = dir.0.join("bob.credential");
    std::fs::write(&credential, bob.ctl(&["credential"]).unwrap().to_string()).unwrap();
    bob.stop();
    let note = dir.0.join("note");
    // Large enough that its placement is paid more than a credit or two, so half of it is a positive release.
    let body: Vec<u8> = b"see you tomorrow "
        .iter()
        .cycle()
        .take(8000)
        .copied()
        .collect();
    std::fs::write(&note, &body).unwrap();
    let before: Vec<u64> = servers.iter().map(|s| owned(&alice, s)).collect();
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
            &via,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100",
        ])
        .unwrap();
    let message = text(&sent, "messageId");
    for (s, server) in servers.into_iter().enumerate() {
        assert_eq!(
            owned(&alice, server),
            before[s] - number(&sent["servers"][s], "price"),
            "{sent}"
        );
    }
    // Each server protects what it hosts (the message and Alice's publications) as replica items.
    for server in servers {
        eventually(
            "hosted content was never protected",
            Duration::from_secs(20),
            || {
                let protected = server.ctl(&["replicas"]).unwrap()["protected"].clone();
                let sources: Vec<&str> = protected
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|e| e["source"].as_str())
                    .collect();
                sources.contains(&"messaging") && sources.contains(&"hostedPublications")
            },
        );
    }
    // Bob comes back, discovers both replicas, and reads the message once; the second replica is never paid for.
    bob.start_args(None, &["--contact", &c1, "--contact", &c2]);
    for server in servers {
        eventually("bob never reconnected", Duration::from_secs(20), || {
            server.ctl(&["status"]).unwrap()["connectedPeers"]
                .as_array()
                .is_some_and(|p| p.iter().any(|id| id == bob.id.as_str()))
        });
    }
    let inbox = bob
        .ctl(&["message-inbox", "--via", &via, "--max-spend", "10"])
        .unwrap();
    assert_eq!(inbox["messages"].as_array().unwrap().len(), 2, "{inbox}");
    let read_file = dir.0.join("note.read");
    let read = bob
        .ctl(&[
            "message-read",
            "--message",
            &message,
            "--output",
            read_file.to_str().unwrap(),
            "--max-spend",
            "100",
        ])
        .unwrap();
    assert_eq!(std::fs::read(&read_file).unwrap(), body);
    let reader_server = text(&read, "server");
    let paid: u64 = servers.iter().map(|s| owned(&bob, s)).sum();
    let again = dir.0.join("again");
    assert!(
        bob.ctl(&[
            "message-read",
            "--message",
            &message,
            "--output",
            again.to_str().unwrap(),
            "--max-spend",
            "100"
        ])
        .is_err()
    );
    assert_eq!(servers.iter().map(|s| owned(&bob, s)).sum::<u64>(), paid);
    // Alice sees the receipt where Bob read it and removes the other, unneeded copy for release credits, issued exactly once.
    for (s, server) in servers.into_iter().enumerate() {
        let placement = text(&sent["servers"][s], "placementId");
        let status = alice
            .ctl(&[
                "message-status",
                "--placement",
                &placement,
                "--provider",
                &server.id,
                "--max-spend",
                "10",
            ])
            .unwrap();
        if server.id == reader_server {
            assert_eq!(status["state"], "recovered");
            continue;
        }
        assert_eq!(status["state"], "pending");
        let before = owned(&alice, server);
        let removed = alice
            .ctl(&[
                "message-remove",
                "--placement",
                &placement,
                "--provider",
                &server.id,
                "--max-spend",
                "10",
            ])
            .unwrap();
        assert_eq!(removed["removed"], true);
        let (price, release) = (
            number(&removed, "price"),
            number(&removed, "releaseCredits"),
        );
        assert!(release > 0, "{removed}");
        assert_eq!(owned(&alice, server), before - price + release);
        assert!(
            alice
                .ctl(&[
                    "message-remove",
                    "--placement",
                    &placement,
                    "--provider",
                    &server.id,
                    "--max-spend",
                    "10"
                ])
                .is_err()
        );
        assert_eq!(owned(&alice, server), before - price + release);
    }
    // The servers' protected items (Alice's page and post) reach a contributing client, which earns again; once its result is
    // confirmed, a hosted item meets the target of one with exactly one confirmed copy. The read and removed message is no
    // longer protected.
    for server in servers {
        let earned = owned(&carol, server);
        carol.ctl(&["fulfil", "--contact", &server.id]).unwrap();
        assert_eq!(owned(&carol, server), earned + 200);
        eventually(
            "no hosted item reached its target",
            Duration::from_secs(20),
            || {
                let replicas = server.ctl(&["replicas"]).unwrap();
                replicas["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|i| i["targetMet"] == true && i["confirmed"] == 1)
            },
        );
        let protected = server.ctl(&["replicas"]).unwrap()["protected"].clone();
        assert!(
            protected
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e["source"] == "hostedPublications"),
            "{protected}"
        );
    }
}

// A server that restarts keeps what it hosts; a server that loses its own copy of a hosted message and of its local sealed part
// rebuilds the message from the copy a client holds; a stopped second server only makes its own copies unavailable. Nothing
// committed is charged twice across the restart.
#[test]
fn hosted_content_survives_restart_loss_and_a_stopped_server() {
    let dir = Dir::new("journey-repair");
    let mut s1 = Node::init(&dir.0, "s1", Some(SERVER));
    let mut s2 = Node::init(&dir.0, "s2", Some(SERVER));
    s1.set_policy(SERVER_POLICY);
    let mut alice = Node::init(&dir.0, "alice", Some(CLIENT));
    let mut bob = Node::init(&dir.0, "bob", Some(CLIENT));
    let (p1, p2) = (free_port(), free_port());
    s1.start(Some(p1));
    s2.start(Some(p2));
    let (c1, c2) = (s1.contact(p1), s2.contact(p2));
    let via = format!("{},{}", s1.id, s2.id);
    for client in [&mut alice, &mut bob] {
        client.start_args(None, &["--contact", &c1, "--contact", &c2]);
    }
    for server in [&s1, &s2] {
        fund(server, &alice, 10_000);
        fund(server, &bob, 10_000);
    }
    let credential = dir.0.join("bob.credential");
    std::fs::write(&credential, bob.ctl(&["credential"]).unwrap().to_string()).unwrap();
    let note = dir.0.join("note");
    std::fs::write(&note, b"kept across loss").unwrap();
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
            &via,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100",
        ])
        .unwrap();
    let message = text(&sent, "messageId");
    // s1 protects the message; Bob holds its part, and funds s1 so it can retrieve the part later.
    let part = std::cell::RefCell::new(String::new());
    eventually(
        "the message was never protected",
        Duration::from_secs(20),
        || {
            let protected = s1.ctl(&["replicas"]).unwrap()["protected"].clone();
            let found = protected
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["source"] == "messaging")
                .cloned();
            found
                .map(|e| *part.borrow_mut() = e["parts"][0].as_str().unwrap().to_string())
                .is_some()
        },
    );
    let part = part.into_inner();
    bob.ctl(&["trust", "--peer", &s1.id, "--millionths", "1"])
        .unwrap();
    bob.ctl(&["fulfil", "--contact", &s1.id]).unwrap();
    eventually(
        "bob's copy was never confirmed",
        Duration::from_secs(20),
        || {
            s1.ctl(&["replicas"]).unwrap()["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["id"] == part.as_str() && i["confirmed"] == 1)
        },
    );
    fund(&bob, &s1, 1000);
    let alice_before = owned(&alice, &s1);
    // s1 restarts having lost its Messaging placements and the local sealed part: it rebuilds the message from Bob's copy.
    s1.stop();
    std::fs::remove_dir_all(s1.root.join("messaging").join("placements")).unwrap();
    std::fs::remove_file(s1.root.join("replicas").join(format!("{part}.sealed"))).unwrap();
    s1.start(Some(p1));
    eventually("bob never reconnected", Duration::from_secs(30), || {
        s1.ctl(&["status"]).unwrap()["connectedPeers"]
            .as_array()
            .is_some_and(|p| p.iter().any(|id| id == bob.id.as_str()))
    });
    eventually(
        "the lost message was never restored",
        Duration::from_secs(40),
        || {
            bob.ctl(&["message-inbox", "--via", &s1.id, "--max-spend", "10"])
                .is_ok_and(|inbox| {
                    inbox["messages"]
                        .as_array()
                        .is_some_and(|m| m.iter().any(|e| e["messageId"] == message.as_str()))
                })
        },
    );
    // The local sealed part was gone, so s1 paid Bob for retrieving his copy.
    assert!(owned(&s1, &bob) < 1000);
    // Nothing Alice committed was charged again by the restart or the restore.
    assert_eq!(owned(&alice, &s1), alice_before);
    // s2 stops entirely; Bob still reads the message from s1, and Alice's copy at s2 is simply unavailable.
    s2.stop();
    let read_file = dir.0.join("read");
    let read = bob
        .ctl(&[
            "message-read",
            "--message",
            &message,
            "--output",
            read_file.to_str().unwrap(),
            "--max-spend",
            "100",
        ])
        .unwrap();
    assert_eq!(std::fs::read(&read_file).unwrap(), b"kept across loss");
    assert_eq!(read["server"], s1.id.as_str());
    let s2_placement = text(&sent["servers"][1], "placementId");
    assert!(
        alice
            .ctl(&[
                "message-status",
                "--placement",
                &s2_placement,
                "--provider",
                &s2.id,
                "--max-spend",
                "10"
            ])
            .is_err()
    );
}

// A store whose reply never arrives is reported and journaled as an unknown outcome and is never retried or replaced, although
// the server committed it once it ran again; a per-sender quota refuses the next store before any charge; a client without credits
// or with a spending bound below the price is refused without charge; a removal's release credits apply once.
#[test]
fn unknown_outcomes_quota_refusals_and_insufficient_credits() {
    let dir = Dir::new("journey-failures");
    let mut server = Node::init(
        &dir.0,
        "server",
        Some(r#"{"version":1,"messaging":{"capacity":{"perSender":2}}}"#),
    );
    // Alice gives up on a silent server after three seconds.
    let mut alice = Node::init(
        &dir.0,
        "alice",
        Some(r#"{"version":1,"control":{"requestSeconds":3}}"#),
    );
    let mut bob = Node::init(&dir.0, "bob", Some(CLIENT));
    let mut carol = Node::init(&dir.0, "carol", Some(CLIENT));
    let port = free_port();
    server.start(Some(port));
    let contact = server.contact(port);
    for client in [&mut alice, &mut bob, &mut carol] {
        client.start_args(None, &["--contact", &contact]);
    }
    fund(&server, &alice, 1000);
    fund(&server, &bob, 1000);
    let credential = dir.0.join("bob.credential");
    std::fs::write(&credential, bob.ctl(&["credential"]).unwrap().to_string()).unwrap();
    let note = dir.0.join("note");
    std::fs::write(&note, b"hello").unwrap();
    let send = |node: &Node, maximum: &str| {
        node.ctl(&[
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
            maximum,
        ])
        .unwrap()
    };
    // A first message warms the session; then the server is frozen and the second store gets no reply.
    let first = send(&alice, "100");
    assert!(first["servers"][0]["error"].is_null(), "{first}");
    server.signal(rustix::process::Signal::STOP);
    let lost = send(&alice, "100");
    assert_eq!(lost["servers"][0]["error"], "unknown_outcome", "{lost}");
    server.signal(rustix::process::Signal::CONT);
    let unknown = alice.ctl(&["outcomes", "--unknown"]).unwrap();
    assert!(
        unknown
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["op"] == "message-send"),
        "{unknown}"
    );
    // The server ran the frozen store when it resumed: Bob discovers two messages, but Alice cataloged only the one she saw.
    eventually(
        "the late store never committed",
        Duration::from_secs(20),
        || {
            bob.ctl(&["message-inbox", "--via", &server.id, "--max-spend", "10"])
                .is_ok_and(|i| i["messages"].as_array().is_some_and(|m| m.len() == 2))
        },
    );
    let sent: Vec<_> = alice.ctl(&["messages"]).unwrap()["placements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["role"] == "sent")
        .cloned()
        .collect();
    assert_eq!(sent.len(), 1);
    // The per-sender quota (two pending) now refuses a third store, and nothing is charged for the refusal.
    let before = owned(&alice, &server);
    let refused = send(&alice, "100");
    assert!(!refused["servers"][0]["error"].is_null(), "{refused}");
    assert_eq!(owned(&alice, &server), before);
    // An untrusted client is refused paid work outright; once trusted but holding no credits, it is refused as insufficient. Bob's
    // bound below the price is refused too. None of these is charged.
    let untrusted = send(&carol, "100");
    assert_eq!(untrusted["servers"][0]["error"], "denied", "{untrusted}");
    server
        .ctl(&["trust", "--peer", &carol.id, "--millionths", "1"])
        .unwrap();
    carol
        .ctl(&["trust", "--peer", &server.id, "--millionths", "1"])
        .unwrap();
    let broke = send(&carol, "100");
    assert_eq!(broke["servers"][0]["error"], "insufficient", "{broke}");
    let bob_before = owned(&bob, &server);
    let bounded = send(&bob, "0");
    assert_eq!(bounded["servers"][0]["error"], "insufficient", "{bounded}");
    assert_eq!(owned(&bob, &server), bob_before);
}

// At trace level on every node, logs and control replies never contain private keys, the replica data key, message plaintext,
// restricted page or post content, or another identity's placement IDs; a reader outside the audience cannot open restricted
// content. Content reaches only the files the operators named.
#[test]
fn logs_and_replies_exclude_secrets_plaintext_and_content() {
    let dir = Dir::new("journey-privacy");
    let mut server = Node::init(&dir.0, "server", Some(SERVER));
    server.set_policy(SERVER_POLICY);
    let mut alice = Node::init(&dir.0, "alice", Some(CLIENT));
    let mut bob = Node::init(&dir.0, "bob", Some(CLIENT));
    let mut carol = Node::init(&dir.0, "carol", Some(CLIENT));
    let port = free_port();
    server.start_with(Some(port), Some("trace"));
    let contact = server.contact(port);
    for client in [&mut alice, &mut bob, &mut carol] {
        client.start_full_args(None, Some("trace"), &["--contact", &contact]);
    }
    for client in [&alice, &bob, &carol] {
        fund(&server, client, 10_000);
    }
    let credential = dir.0.join("bob.credential");
    std::fs::write(&credential, bob.ctl(&["credential"]).unwrap().to_string()).unwrap();
    let message = b"MESSAGE-PLAINTEXT-QWERTY-1234567";
    let page = b"<p>RESTRICTED-PAGE-CONTENT-ZXCVB</p>";
    let post = "RESTRICTED-POST-CONTENT-ASDFGH";
    std::fs::write(dir.0.join("message"), message).unwrap();
    let site = dir.0.join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("index.html"), page).unwrap();
    let mut replies = Vec::new();
    let mut run = |node: &Node, args: &[&str]| -> Result<serde_json::Value, String> {
        let reply = node.ctl(args);
        replies.push(format!("{reply:?}"));
        reply
    };
    let sent = run(
        &alice,
        &[
            "message-send",
            "--to",
            &bob.id,
            "--credential",
            credential.to_str().unwrap(),
            "--file",
            dir.0.join("message").to_str().unwrap(),
            "--via",
            &server.id,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100",
        ],
    )
    .unwrap();
    let placement = text(&sent["servers"][0], "placementId");
    run(
        &alice,
        &[
            "page-publish",
            "--dir",
            site.to_str().unwrap(),
            "--via",
            &server.id,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100",
            "--readers",
            credential.to_str().unwrap(),
        ],
    )
    .unwrap();
    run(
        &alice,
        &[
            "feed-post",
            "--body",
            post,
            "--via",
            &server.id,
            "--retention-seconds",
            "600",
            "--max-spend",
            "100",
            "--readers",
            credential.to_str().unwrap(),
        ],
    )
    .unwrap();
    // Bob, in the audience, reads everything into files.
    run(
        &bob,
        &["message-inbox", "--via", &server.id, "--max-spend", "10"],
    )
    .unwrap();
    run(
        &bob,
        &[
            "message-read",
            "--message",
            &text(&sent, "messageId"),
            "--output",
            dir.0.join("read").to_str().unwrap(),
            "--max-spend",
            "100",
        ],
    )
    .unwrap();
    assert_eq!(std::fs::read(dir.0.join("read")).unwrap(), message);
    run(
        &bob,
        &[
            "page-get",
            "--publisher",
            &alice.id,
            "--via",
            &server.id,
            "--output",
            dir.0.join("bob-page").to_str().unwrap(),
            "--max-spend",
            "100",
        ],
    )
    .unwrap();
    assert_eq!(
        std::fs::read(dir.0.join("bob-page").join("index.html")).unwrap(),
        page
    );
    run(
        &bob,
        &[
            "feed-follow",
            "--publisher",
            &alice.id,
            "--hosts",
            &server.id,
        ],
    )
    .unwrap();
    let bob_feed = bob.ctl(&["feed-read", "--max-spend", "100"]).unwrap();
    assert_eq!(bob_feed["posts"][0]["body"], post, "{bob_feed}");
    // Carol is outside the audience: she cannot open the page or the post.
    assert!(
        run(
            &carol,
            &[
                "page-get",
                "--publisher",
                &alice.id,
                "--via",
                &server.id,
                "--output",
                dir.0.join("carol-page").to_str().unwrap(),
                "--max-spend",
                "100"
            ]
        )
        .is_err()
    );
    run(
        &carol,
        &[
            "feed-follow",
            "--publisher",
            &alice.id,
            "--hosts",
            &server.id,
        ],
    )
    .unwrap();
    let carol_feed = run(&carol, &["feed-read", "--max-spend", "100"]).unwrap();
    assert!(
        carol_feed["posts"].as_array().unwrap().is_empty(),
        "{carol_feed}"
    );
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let forbidden = [
        String::from_utf8(message.to_vec()).unwrap(),
        hex(message),
        String::from_utf8(page.to_vec()).unwrap(),
        hex(page),
        post.to_string(),
        hex(post.as_bytes()),
    ];
    for reply in &replies {
        for needle in &forbidden {
            assert!(
                !reply.contains(needle.as_str()),
                "a control reply contained content: {reply}"
            );
        }
    }
    let mut secrets: Vec<Vec<u8>> = Vec::new();
    for node in [&server, &alice, &bob, &carol] {
        for entry in std::fs::read_dir(node.root.join("identity")).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            if bytes.len() >= 32 {
                secrets.push(bytes[..32].to_vec());
            }
        }
        if let Ok(key) = std::fs::read(node.root.join("replica.key")) {
            secrets.push(key[key.len().saturating_sub(32)..].to_vec());
        }
    }
    let paths = [
        ("server", server.log_path()),
        ("alice", alice.log_path()),
        ("bob", bob.log_path()),
        ("carol", carol.log_path()),
    ];
    for node in [&mut server, &mut alice, &mut bob, &mut carol] {
        node.stop();
    }
    for (name, path) in paths {
        let log = std::fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&log);
        assert!(log.len() > 10_000, "{name} produced no trace output");
        for needle in &forbidden {
            assert!(!text.contains(needle.as_str()), "{name} logged content");
        }
        for secret in &secrets {
            assert!(
                !log.windows(secret.len()).any(|w| w == secret.as_slice()),
                "{name} logged key bytes"
            );
        }
        if name == "carol" {
            assert!(
                !text.contains(&placement),
                "carol logged another identity's placement ID"
            );
        }
    }
}
