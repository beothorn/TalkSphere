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
