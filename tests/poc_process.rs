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
