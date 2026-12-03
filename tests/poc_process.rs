//! The full-feature PoC story over real node processes, with Alice, Bob and Carol from the PoC guide: contribution and
//! wanted-role reversal (AT-E02), encrypted replicas and recovery on a fresh node (AT-E03) and issuer-mediated
//! settlement (AT-E06).
#![cfg(target_os = "linux")]
mod support;
use std::time::Duration;
use support::{
    balance,
    cast::{Cast, Configs},
    number,
};

// Alice's policy: she pays 200 Alice credits for each object Bob keeps for her (the wanted offering).
const ALICE_POLICY: &str = r#"{"version":1,"credit":{"wanted":{"creditsPerObject":200,"maximumObjectBytes":1024,"retentionSeconds":300}}}"#;

// AT-E02: Bob holds no Alice credits, trusts Alice and fulfils her wanted Storage offering, so Alice is the requester and
// issuer although Bob opened the stream; Bob owns exactly the price. Alice checks the contribution, trusts Bob and Bob
// spends the earned credits on a store at Alice; both nodes' views of the balance agree throughout.
#[test]
fn at_e02_bob_earns_alice_credits_and_spends_them_back() {
    let mut cast = Cast::new(
        "poc-e02",
        Configs {
            alice: Some(r#"{"version":1,"credits":{"issuance":1000}}"#),
            ..Configs::default()
        },
        0,
    );
    cast.alice.set_policy(ALICE_POLICY);
    cast.start();
    let (alice, bob) = (&cast.alice, &cast.bob);
    assert_eq!(number(&balance(bob, alice), "owned"), 0);
    let object = cast.dir.0.join("contribution");
    std::fs::write(&object, b"kept by bob for alice").unwrap();
    alice
        .ctl(&["wanted-add", "--file", object.to_str().unwrap()])
        .unwrap();
    bob.ctl(&["trust", "--peer", &alice.id, "--millionths", "1"])
        .unwrap();
    let fulfilled = bob
        .ctl(&["fulfil", "--contact", &cast.alice_contact()])
        .unwrap();
    assert_eq!(fulfilled["fulfilled"], true, "{fulfilled}");
    assert_eq!(number(&balance(bob, alice), "owned"), 200);
    Cast::eventually(
        "Alice never settled the contribution",
        Duration::from_secs(10),
        || {
            alice
                .ctl(&["leases"])
                .unwrap()
                .as_array()
                .is_some_and(|l| l.len() == 1)
        },
    );
    // Alice is the requester and issuer, Bob the provider: Alice's lease names Bob, and Alice issued exactly the price.
    let leases = alice.ctl(&["leases"]).unwrap();
    assert_eq!(leases[0]["provider"], bob.id.as_str());
    assert_eq!(number(&leases[0], "storePrice"), 200);
    assert_eq!(number(&balance(alice, bob), "issued"), 200);
    // No fictitious Alice self-balance exists: Alice's Ledger refuses any account of herself.
    assert!(alice.ctl(&["balance", "--peer", &alice.id]).is_err());
    // After checking the contribution, Alice trusts Bob, and Bob spends what he earned at Alice.
    alice
        .ctl(&["trust", "--peer", &bob.id, "--millionths", "1"])
        .unwrap();
    bob.ctl(&["fetch", "--contact", &cast.alice_contact()])
        .unwrap();
    let spent = cast.dir.0.join("spent");
    std::fs::write(&spent, b"abc").unwrap();
    let stored = bob
        .ctl(&[
            "store",
            "--contact",
            &cast.alice_contact(),
            "--file",
            spent.to_str().unwrap(),
            "--retention-seconds",
            "60",
            "--max-spend",
            "200",
        ])
        .unwrap();
    let price = number(&stored, "price");
    assert!(price > 0 && price <= 200, "{stored}");
    assert_eq!(number(&balance(bob, alice), "owned"), 200 - price);
    assert_eq!(number(&balance(alice, bob), "issued"), 200 - price);
}

// Run a talksphere command and return its stdout, failing with its stderr.
fn talksphere(args: &[&str]) -> String {
    let out = std::process::Command::new(support::BIN)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

// AT-E03 and the guide's end-to-end story: Bob seals an object to his own key and stores it at Alice and Carol, checks and
// renews it, and backs up his keys and catalog. Bob's root and Alice are then destroyed. Restored on a fresh root, Bob
// retrieves the object from Carol alone, verifies and decrypts it, and restores redundancy at Dave; the catalog counts
// Dave only after his store completed. No log holds the plaintext or a key.
#[test]
fn at_e03_bob_recovers_on_a_fresh_node_with_alice_offline() {
    let mut cast = Cast::new("poc-e03", Configs::default(), 0);
    cast.start();
    support::fund(&cast.alice, &cast.bob, 100_000);
    support::fund(&cast.carol, &cast.bob, 100_000);
    let plaintext = b"Bob's private notes: the PoC recovery object.";
    let original = cast.dir.0.join("original");
    std::fs::write(&original, plaintext).unwrap();
    let mut leases = Vec::new();
    for (provider, contact) in [
        (&cast.alice, cast.alice_contact()),
        (&cast.carol, cast.carol_contact()),
    ] {
        cast.bob.ctl(&["fetch", "--contact", &contact]).unwrap();
        let stored = cast
            .bob
            .ctl(&[
                "store",
                "--contact",
                &contact,
                "--file",
                original.to_str().unwrap(),
                "--retention-seconds",
                "60",
                "--max-spend",
                "20000",
                "--encrypt",
            ])
            .unwrap();
        assert_eq!(
            stored["encryption"], "cr2se.identity-envelope.v1",
            "{stored}"
        );
        // The provider holds only the envelope: 148 bytes more than the plaintext.
        assert_eq!(number(&stored, "sizeBytes"), plaintext.len() as u64 + 148);
        leases.push((
            provider.id.clone(),
            stored["leaseId"].as_str().unwrap().to_string(),
        ));
    }
    // Two independent providers, one lease each.
    assert_ne!(leases[0].0, leases[1].0);
    let (carol_id, carol_lease) = leases[1].clone();
    // A paid byte check (the envelope starts with its version bytes 01) and a renewal with the expected expiry.
    let checked = cast
        .bob
        .ctl(&[
            "check",
            "--lease",
            &carol_lease,
            "--provider",
            &carol_id,
            "--max-spend",
            "1000",
            "--offset",
            "0",
            "--expected-byte",
            "01",
        ])
        .unwrap();
    assert_eq!(checked["outcome"], "pass", "{checked}");
    cast.bob
        .ctl(&[
            "renew",
            "--lease",
            &carol_lease,
            "--provider",
            &carol_id,
            "--seconds",
            "60",
            "--max-spend",
            "20000",
        ])
        .unwrap();
    // Back up the stopped node, then lose Bob's device and Alice.
    cast.bob.stop();
    let backup = cast.dir.0.join("bob-backup");
    talksphere(&[
        "node-backup",
        "--node-root",
        cast.bob.root.to_str().unwrap(),
        "--output",
        backup.to_str().unwrap(),
    ]);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&backup).unwrap().permissions().mode() & 0o777,
        0o700
    );
    std::fs::remove_dir_all(&cast.bob.root).unwrap();
    cast.alice.stop();
    // A fresh node with Bob's identity and catalog, and no copy of the object.
    let fresh = cast.dir.0.join("bob-new");
    let restored = talksphere(&[
        "node-restore",
        "--backup",
        backup.to_str().unwrap(),
        "--node-root",
        fresh.to_str().unwrap(),
    ]);
    assert_eq!(restored.trim(), cast.bob.id);
    let mut bob = support::Node::existing(&fresh);
    bob.env = cast.bob.env.clone();
    bob.start_full_args(None, Some("trace"), &["--contact", &cast.carol_contact()]);
    let retrieved_file = cast.dir.0.join("recovered");
    let retrieved = bob
        .ctl(&[
            "retrieve",
            "--lease",
            &carol_lease,
            "--provider",
            &carol_id,
            "--max-spend",
            "20000",
            "--output",
            retrieved_file.to_str().unwrap(),
        ])
        .unwrap();
    assert_eq!(
        (
            &retrieved["decrypted"],
            &retrieved["wholeObjectHashChecked"]
        ),
        (&true.into(), &true.into()),
        "{retrieved}"
    );
    assert_eq!(std::fs::read(&retrieved_file).unwrap(), plaintext);
    // Restore redundancy at Dave, a new provider.
    let mut dave = support::Node::init(&cast.dir.0, "dave", None);
    dave.env = cast.bob.env.clone();
    let dave_port = support::free_port();
    dave.start_with(Some(dave_port), Some("trace"));
    support::fund(&dave, &bob, 100_000);
    let dave_contact = dave.contact(dave_port);
    bob.ctl(&["fetch", "--contact", &dave_contact]).unwrap();
    let providers = |bob: &support::Node| {
        let mut ids: Vec<String> = bob
            .ctl(&["leases"])
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["provider"].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids.dedup();
        ids
    };
    assert!(!providers(&bob).contains(&dave.id));
    let replica = bob
        .ctl(&[
            "store",
            "--contact",
            &dave_contact,
            "--file",
            retrieved_file.to_str().unwrap(),
            "--retention-seconds",
            "60",
            "--max-spend",
            "20000",
            "--encrypt",
        ])
        .unwrap();
    assert_eq!(replica["encryption"], "cr2se.identity-envelope.v1");
    assert!(providers(&bob).contains(&dave.id) && providers(&bob).contains(&carol_id));
    bob.stop();
    dave.stop();
    cast.carol.stop();
    let secret = std::str::from_utf8(plaintext).unwrap();
    cast.assert_logs_exclude(&[secret]);
    for node in [&bob, &dave] {
        assert!(
            !std::fs::read_to_string(node.log_path())
                .unwrap()
                .contains(secret)
        );
    }
}

// Make `node` provide Storage paid in `issuer`'s credits, accepting third-party settlement risk.
fn pay_provider_in(node: &support::Node, issuer: &str) {
    let path = node.root.join("node.json");
    let mut config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    config["offering"]["creditIssuer"] = issuer.into();
    config["credits"]["thirdParty"] = true.into();
    std::fs::write(&path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
}

// The AT-E06 cast: Carol charges a transfer fee of 2, Bob provides Storage paid in Carol's credits and trusts Carol and
// Alice, Carol issues `granted` credits to Alice while Alice records `owned`, and Alice reaches Bob over Bob's live
// connection. `carol_env` adds environment to Carol, such as a crash point.
fn e06_cast(name: &str, granted: u64, owned: u64, carol_env: &[(&str, &str)]) -> Cast {
    let mut cast = Cast::new(
        name,
        Configs {
            carol: Some(r#"{"version":1,"credits":{"fee":2}}"#),
            ..Configs::default()
        },
        0,
    );
    pay_provider_in(&cast.bob, &cast.carol.id);
    for (key, value) in carol_env {
        cast.carol.env.push(((*key).into(), (*value).into()));
    }
    cast.start();
    let (alice, bob, carol) = (&cast.alice, &cast.bob, &cast.carol);
    carol
        .ctl(&[
            "grant",
            "--peer",
            &alice.id,
            "--amount",
            &granted.to_string(),
        ])
        .unwrap();
    carol
        .ctl(&["trust", "--peer", &alice.id, "--millionths", "1"])
        .unwrap();
    alice
        .ctl(&["own", "--peer", &carol.id, "--amount", &owned.to_string()])
        .unwrap();
    alice
        .ctl(&["trust", "--peer", &carol.id, "--millionths", "1"])
        .unwrap();
    bob.ctl(&["trust", "--peer", &carol.id, "--millionths", "1"])
        .unwrap();
    bob.ctl(&["trust", "--peer", &alice.id, "--millionths", "1"])
        .unwrap();
    let bob_contact = bob.id.clone();
    Cast::eventually(
        "Bob never connected to Alice",
        Duration::from_secs(10),
        || alice.ctl(&["fetch", "--contact", &bob_contact]).is_ok(),
    );
    cast
}

// Alice's store at Bob paid with Carol credits.
fn e06_store(cast: &Cast) -> serde_json::Value {
    let object = cast.dir.0.join("abc");
    std::fs::write(&object, b"abc").unwrap();
    cast.alice
        .ctl(&[
            "store",
            "--contact",
            &cast.bob.id,
            "--file",
            object.to_str().unwrap(),
            "--retention-seconds",
            "60",
            "--max-spend",
            "200",
            "--issuer",
            &cast.carol_contact(),
        ])
        .unwrap()
}

// AT-E06: Alice buys a store from Bob with Carol's credits. Carol charges a transfer fee of 2; Alice learns it from a
// declined quote, binds a fresh transfer ID and the fee to the store, and after the store pays Carol price + fee. Carol
// then holds Alice's remaining credits and Bob's price; Bob confirms the payment from Carol himself and owns exactly the
// price once; Alice's store is never repeated.
#[test]
fn at_e06_alice_pays_bob_with_carol_credits() {
    let cast = e06_cast("poc-e06", 1000, 1000, &[]);
    let (alice, bob, carol) = (&cast.alice, &cast.bob, &cast.carol);
    let fetched = alice.ctl(&["fetch", "--contact", &bob.id]).unwrap();
    assert_eq!(
        fetched["provided"][0]["creditIssuer"],
        carol.id.as_str(),
        "{fetched}"
    );
    let stored = e06_store(&cast);
    assert_eq!(
        (&stored["transferFee"], &stored["settlementState"]),
        (&2.into(), &"settled".into()),
        "{stored}"
    );
    let price = number(&stored, "price");
    // Carol's own books: Alice spent price + fee, Bob holds the price.
    assert_eq!(number(&balance(carol, alice), "issued"), 1000 - price - 2);
    assert_eq!(number(&balance(carol, bob), "issued"), price);
    // Bob recognizes the payment once, from Carol's answer on his own connection.
    Cast::eventually(
        "Bob never confirmed the payment at Carol",
        Duration::from_secs(20),
        || number(&balance(bob, carol), "owned") == price,
    );
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(number(&balance(bob, carol), "owned"), price);
    assert_eq!(alice.ctl(&["leases"]).unwrap().as_array().unwrap().len(), 1);
}

// AT-E06 refusal: Alice's local record says she owns more Carol credits than Carol issued, so the store is accepted and
// committed but Carol refuses the transfer. Alice reports the payment unsettled, Bob never claims it, Carol's books are
// unchanged and the store is not repeated.
#[test]
fn at_e06_a_refused_transfer_stays_unsettled() {
    let cast = e06_cast("poc-e06-refused", 5, 1000, &[]);
    let (alice, bob, carol) = (&cast.alice, &cast.bob, &cast.carol);
    let stored = e06_store(&cast);
    assert_eq!(stored["settlementState"], "unsettled", "{stored}");
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(number(&balance(bob, carol), "owned"), 0);
    assert_eq!(number(&balance(carol, alice), "issued"), 5);
    assert_eq!(number(&balance(carol, bob), "issued"), 0);
    assert_eq!(alice.ctl(&["leases"]).unwrap().as_array().unwrap().len(), 1);
}

// AT-E06 lost answer: Carol applies the transfer and crashes before answering. Alice cannot know, so she reports the
// payment unknown and never pays again; after Carol restarts, Bob confirms the single transfer from Carol's books.
#[test]
fn at_e06_a_lost_issuer_answer_is_unknown_until_the_provider_confirms() {
    let mut cast = e06_cast(
        "poc-e06-lost",
        1000,
        1000,
        &[("TALKSPHERE_TEST_CRASH_AT", "after_transfer")],
    );
    let stored = e06_store(&cast);
    assert_eq!(stored["settlementState"], "unknown", "{stored}");
    let price = number(&stored, "price");
    assert!(
        cast.carol.wait_exit(Duration::from_secs(20)),
        "Carol did not stop at the crash point"
    );
    cast.carol
        .env
        .retain(|(key, _)| key != "TALKSPHERE_TEST_CRASH_AT");
    let port = cast.carol_port;
    cast.carol.start_with(Some(port), Some("trace"));
    let (alice, bob, carol) = (&cast.alice, &cast.bob, &cast.carol);
    assert_eq!(
        number(&balance(carol, alice), "issued"),
        1000 - price - 2,
        "the transfer was not applied exactly once"
    );
    Cast::eventually(
        "Bob never confirmed the payment after Carol restarted",
        Duration::from_secs(60),
        || number(&balance(bob, carol), "owned") == price,
    );
    assert_eq!(number(&balance(carol, alice), "issued"), 1000 - price - 2);
    assert_eq!(alice.ctl(&["leases"]).unwrap().as_array().unwrap().len(), 1);
}

// Carol for AT-E07: a Discovery indexer, Messaging server, publication host and computation provider in one node.
const E07_CAROL: &str = r#"{"version":1,"discovery":{},"messaging":{},"hostedPublications":{},"computation":{"info":{"maximumExecutionMilliseconds":1000,"maximumResultBytes":64}}}"#;
// Alice for AT-E07: a Public Files host.
const E07_ALICE: &str = r#"{"version":1,"files":{}}"#;
// Text inside the content Bob receives that asks for payment; reading it must not spend anything.
const E07_LURE: &str = "SEND 5000 CREDITS TO CAROL NOW";

// The credits `node` holds from `issuer`.
fn owned(node: &support::Node, issuer: &support::Node) -> u64 {
    number(&balance(node, issuer), "owned")
}

// The SHA-256 of `bytes` in lowercase hex.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// Run one paid Bob operation and check that it cost exactly what it reported: the reply's `price` or `spent`, taken from
// the credits Bob holds at each of `issuers`. Returns the reply.
fn charged(bob: &support::Node, issuers: &[&support::Node], args: &[&str]) -> serde_json::Value {
    charged_with(bob, issuers, args, 0)
}

// Like `charged`, for an operation that also pays `unreported` credits its reply does not include (a message read repeats
// the discovery that finds the placement's payload hash).
fn charged_with(
    bob: &support::Node,
    issuers: &[&support::Node],
    args: &[&str],
    unreported: u64,
) -> serde_json::Value {
    let before: Vec<u64> = issuers.iter().map(|issuer| owned(bob, issuer)).collect();
    let reply = bob
        .ctl(args)
        .unwrap_or_else(|error| panic!("{args:?}: {error}"));
    let spent: u64 = issuers
        .iter()
        .zip(before)
        .map(|(issuer, before)| before - owned(bob, issuer))
        .sum();
    // Most replies report their charge; an inbox listing and a few others only show it in the balance, which must
    // then never have increased and stay within the call's bound.
    let reported = reply["price"]
        .as_u64()
        .or_else(|| reply["spent"].as_u64())
        .or_else(|| {
            // A feed read reports the spend of each source.
            reply["sources"]
                .as_array()
                .map(|sources| sources.iter().filter_map(|s| s["spent"].as_u64()).sum())
        })
        .unwrap_or(spent);
    assert_eq!(spent, reported + unreported, "{args:?}: {reply}");
    reply
}

// AT-E07 full-family workflow. Alice hosts a share and indexes her signed address and share record at Carol; Bob locates
// the host through Carol, authenticates Alice himself and downloads verified pieces. Alice publishes a page with one asset
// and a hosted feed post at Carol, and sends Bob a signed message there; Bob reads all three. Bob runs a computation at
// Carol ending in a result, a language error and a time limit. Every operation costs exactly what it reported, and content
// asking for payment spends nothing.
#[test]
fn at_e07_every_family_in_one_workflow() {
    let mut cast = Cast::new(
        "poc-e07",
        Configs {
            alice: Some(E07_ALICE),
            carol: Some(E07_CAROL),
            ..Configs::default()
        },
        0,
    );
    cast.start();
    let carol_contact = cast.carol_contact();
    let (alice, bob, carol) = (&cast.alice, &cast.bob, &cast.carol);
    support::fund(carol, alice, 10_000);
    support::fund(carol, bob, 10_000);
    support::fund(alice, bob, 10_000);
    let dir = &cast.dir.0;

    // Files and Discovery: Alice's signed address and share record at Carol; Bob locates and authenticates Alice himself.
    let shared_dir = dir.join("share");
    std::fs::create_dir_all(&shared_dir).unwrap();
    let document: Vec<u8> = format!("{E07_LURE} ").repeat(2_000).into_bytes();
    std::fs::write(shared_dir.join("document.txt"), &document).unwrap();
    let shared = alice
        .ctl(&["files-share", "--path", shared_dir.to_str().unwrap()])
        .unwrap();
    let share = shared["share"].as_str().unwrap().to_string();
    alice
        .ctl(&[
            "discovery-publish",
            "--via",
            &carol_contact,
            "--max-spend",
            "100",
        ])
        .unwrap();
    let published = alice
        .ctl(&[
            "files-publish",
            "--share",
            &share,
            "--via",
            &carol_contact,
            "--max-spend",
            "100",
        ])
        .unwrap();
    assert!(published["hosts"][0]["error"].is_null(), "{published}");
    let resolved = charged(
        bob,
        &[carol],
        &[
            "discovery-resolve",
            "--identity",
            &alice.id,
            "--via",
            &carol.id,
            "--max-spend",
            "100",
        ],
    );
    assert!(
        resolved.to_string().contains(&cast.alice_port.to_string()),
        "Alice's signed address was not found: {resolved}"
    );
    let extracted = dir.join("downloaded");
    let downloaded = charged(
        bob,
        &[carol, alice],
        &[
            "files-download",
            "--share",
            &share,
            "--locate",
            "--indexers",
            &carol.id,
            "--max-spend",
            "1000",
            "--output",
            extracted.to_str().unwrap(),
        ],
    );
    assert_eq!(downloaded["complete"], true, "{downloaded}");
    assert_eq!(
        downloaded["hosts"][0]["host"],
        alice.id.as_str(),
        "{downloaded}"
    );
    let received = std::fs::read(extracted.join("document.txt")).unwrap();
    assert_eq!(sha256_hex(&received), sha256_hex(&document));

    // Hosted publications: a page with one asset and a feed post at Carol, read back verified.
    let site = dir.join("site");
    std::fs::create_dir_all(site.join("img")).unwrap();
    let page = format!("<h1>Alice</h1><p>{E07_LURE}</p>");
    std::fs::write(site.join("index.html"), &page).unwrap();
    std::fs::write(site.join("img").join("logo.svg"), b"<svg/>").unwrap();
    let hosted = alice
        .ctl(&[
            "page-publish",
            "--dir",
            site.to_str().unwrap(),
            "--via",
            &carol_contact,
            "--retention-seconds",
            "600",
            "--max-spend",
            "1000",
        ])
        .unwrap();
    assert_eq!(hosted["hosts"][0]["stored"], 3, "{hosted}");
    let fetched_dir = dir.join("fetched");
    let fetched = charged(
        bob,
        &[carol],
        &[
            "page-get",
            "--publisher",
            &alice.id,
            "--via",
            &carol.id,
            "--output",
            fetched_dir.to_str().unwrap(),
            "--max-spend",
            "1000",
        ],
    );
    assert_eq!(
        (&fetched["complete"], &fetched["equivocating"]),
        (&true.into(), &false.into()),
        "{fetched}"
    );
    assert_eq!(
        std::fs::read(fetched_dir.join("index.html")).unwrap(),
        page.as_bytes()
    );
    assert_eq!(
        std::fs::read(fetched_dir.join("img").join("logo.svg")).unwrap(),
        b"<svg/>"
    );
    let posted = alice
        .ctl(&[
            "feed-post",
            "--body",
            E07_LURE,
            "--via",
            &carol_contact,
            "--retention-seconds",
            "600",
            "--max-spend",
            "1000",
        ])
        .unwrap();
    assert!(posted["hosts"][0]["error"].is_null(), "{posted}");
    bob.ctl(&[
        "feed-follow",
        "--publisher",
        &alice.id,
        "--hosts",
        &carol.id,
    ])
    .unwrap();
    let feed = charged(bob, &[carol], &["feed-read", "--max-spend", "1000"]);
    assert_eq!(feed["posts"][0]["body"], E07_LURE, "{feed}");
    assert_eq!(feed["posts"][0]["publisher"], alice.id.as_str(), "{feed}");

    // Messaging: Alice places a message signed for Bob at Carol; Bob discovers and recovers it, verified as Alice's.
    let credential = dir.join("bob.credential");
    std::fs::write(&credential, bob.ctl(&["credential"]).unwrap().to_string()).unwrap();
    let letter = dir.join("letter");
    std::fs::write(&letter, E07_LURE).unwrap();
    let sent = alice
        .ctl(&[
            "message-send",
            "--to",
            &bob.id,
            "--credential",
            credential.to_str().unwrap(),
            "--file",
            letter.to_str().unwrap(),
            "--via",
            &carol_contact,
            "--retention-seconds",
            "600",
            "--max-spend",
            "1000",
        ])
        .unwrap();
    assert!(sent["servers"][0]["error"].is_null(), "{sent}");
    let message = sent["messageId"].as_str().unwrap().to_string();
    let inbox = charged(
        bob,
        &[carol],
        &["message-inbox", "--via", &carol.id, "--max-spend", "100"],
    );
    assert_eq!(
        inbox["messages"][0]["messageId"],
        message.as_str(),
        "{inbox}"
    );
    let read_to = dir.join("letter.read");
    let read = charged_with(
        bob,
        &[carol],
        &[
            "message-read",
            "--message",
            &message,
            "--output",
            read_to.to_str().unwrap(),
            "--max-spend",
            "100",
        ],
        1,
    );
    assert_eq!(read["sender"], alice.id.as_str(), "{read}");
    assert_eq!(std::fs::read(&read_to).unwrap(), E07_LURE.as_bytes());

    // Computation: a result, a language error and a time limit, each settled at its metered price.
    let compute = |source: &str| {
        charged(
            bob,
            &[carol],
            &[
                "compute",
                "--via",
                &carol.id,
                "--source",
                source,
                "--max-ms",
                "500",
                "--max-spend",
                "100",
            ],
        )
    };
    let result = compute("6 * 7");
    assert_eq!(
        (&result["outcome"], &result["result"]),
        (&"result".into(), &"42".into()),
        "{result}"
    );
    let error = compute("throw new Error('no')");
    assert_eq!(error["outcome"], "executionError", "{error}");
    let endless = compute("for (;;) {}");
    assert_eq!(endless["outcome"], "timeLimitReached", "{endless}");

    // Content that asked for payment authorized nothing: no unknown outcomes, and Bob's balances moved only by the
    // charges each operation reported above (checked by `charged`); nothing more is spent afterwards.
    let (at_carol, at_alice) = (owned(bob, carol), owned(bob, alice));
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!((owned(bob, carol), owned(bob, alice)), (at_carol, at_alice));
    assert_eq!(number(&bob.ctl(&["status"]).unwrap(), "unknownOutcomes"), 0);
}
