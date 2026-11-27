//! Discovery over real `serve --node-root` processes: three indexing servers and outbound-only clients driven through
//! `node-ctl`. A client configured with one server finds and reaches servers it was never told about; equivocation and
//! withdrawal stay visible; a retention check passes after the indexer restarts and fails when the indexer loses the bytes;
//! refusals cost nothing; and trace logs hold no key bytes.
#![cfg(target_os = "linux")]
mod support;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use support::{Dir, Node, balance, free_port, fund, number, text};
use talksphere::modules::{
    cryptography::credential,
    discovery::codec::{Body, Claim, Record, ShareId},
    identity::api::IdentityId,
    messaging::{Error, ids::Signature, ports::Signer},
};

// An indexing server: the default Storage offering and a Discovery indexer with the profile defaults.
const INDEXER: &str = r#"{"version":1,"discovery":{}}"#;
// An outbound-only client: no family provider beside the default Storage offering.
const CLIENT: &str = r#"{"version":1}"#;

// Poll until `check` holds or fail with `message`.
fn eventually(message: &str, mut check: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !check() {
        assert!(std::time::Instant::now() < deadline, "{message}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

// The current Unix time.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

// A test identity that signs records outside any node, to craft equivocations and withdrawals.
struct Key(ed25519_dalek::SigningKey);
impl Signer for Key {
    // The identity derived from the public key.
    fn identity(&self) -> IdentityId {
        IdentityId(credential::identity_id(&self.public_key()).unwrap())
    }
    // The Ed25519 public key.
    fn public_key(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }
    // A real Ed25519 signature.
    fn sign(&self, message: &[u8]) -> Result<Signature, Error> {
        use ed25519_dalek::Signer as _;
        Ok(Signature(self.0.sign(message).to_bytes()))
    }
}

// Sign a claim and write the encoded record to a file in `dir`, returning its path.
fn record_file(dir: &Dir, name: &str, key: &Key, claim: Claim) -> String {
    let record = Record::sign(key, claim).unwrap();
    let path = dir.0.join(name);
    std::fs::write(&path, record.bytes()).unwrap();
    path.to_str().unwrap().to_string()
}

// Three indexers in a chain: B dials A and C dials B. B publishes its address record at A and C at B, and A learns from B's
// Board that B indexes. A client configured with A alone resolves B at A (learning B as a referral), looks C up through B, and
// then reaches and authenticates C at its signed endpoint. Every query is paid exactly, and a refused query costs nothing.
#[test]
fn a_client_finds_and_reaches_servers_it_was_not_configured_with() {
    let dir = Dir::new("discovery-chain");
    let (mut a, mut b, mut c) = (
        Node::init(&dir.0, "a", Some(INDEXER)),
        Node::init(&dir.0, "b", Some(INDEXER)),
        Node::init(&dir.0, "c", Some(INDEXER)),
    );
    let (pa, pb, pc) = (free_port(), free_port(), free_port());
    a.start(Some(pa));
    b.start_args(Some(pb), &["--contact", &a.contact(pa)]);
    c.start_args(Some(pc), &["--contact", &b.contact(pb)]);
    fund(&a, &b, 100);
    fund(&b, &c, 100);
    eventually("the servers never connected", || {
        number(&b.ctl(&["status"]).unwrap(), "connections") == 2
    });
    let published = b
        .ctl(&["discovery-publish", "--via", &a.id, "--max-spend", "10"])
        .unwrap();
    assert!(published["hosts"][0]["error"].is_null(), "{published}");
    assert_eq!(number(&published["hosts"][0], "price"), 2);
    let endpoints = &published["record"]["statement"]["endpoints"];
    assert_eq!(endpoints[0], format!("127.0.0.1:{pb}").as_str());
    let published = c
        .ctl(&["discovery-publish", "--via", &b.id, "--max-spend", "10"])
        .unwrap();
    assert!(published["hosts"][0]["error"].is_null(), "{published}");
    // A reads B's Board, which offers Discovery, so A may refer requesters to B.
    a.ctl(&["fetch", "--contact", &b.id]).unwrap();

    let mut k = Node::init(&dir.0, "k", Some(CLIENT));
    k.start_args(None, &["--contact", &a.contact(pa)]);
    fund(&a, &k, 100);
    fund(&b, &k, 100);
    eventually("the client never connected", || {
        number(&a.ctl(&["status"]).unwrap(), "connections") == 2
    });
    let resolved = k
        .ctl(&[
            "discovery-resolve",
            "--identity",
            &b.id,
            "--via",
            &a.id,
            "--max-spend",
            "5",
        ])
        .unwrap();
    assert_eq!(number(&resolved, "price"), 1);
    assert_eq!(resolved["records"][0]["signer"], b.id.as_str());
    assert_eq!(
        resolved["records"][0]["statement"]["endpoints"][0],
        format!("127.0.0.1:{pb}").as_str()
    );
    assert_eq!(number(&balance(&k, &a), "owned"), 99);

    let found = k
        .ctl(&[
            "discovery-lookup",
            "--identity",
            &c.id,
            "--via",
            &a.id,
            "--max-spend",
            "10",
        ])
        .unwrap();
    assert_eq!(text(&found, "stop"), "enough", "{found}");
    assert_eq!(found["records"][0]["signer"], c.id.as_str());
    // The lookup bootstraps from A and from B, which the client remembered from A's referral, nearest to C's key first; B
    // answers with C's record, and each query was paid exactly once.
    let visits = found["visits"].as_array().unwrap();
    let last = visits.last().unwrap();
    assert_eq!(
        (last["indexer"].as_str(), last["result"].as_str()),
        (Some(b.id.as_str()), Some("answered")),
        "{found}"
    );
    assert_eq!(number(&found, "spent"), visits.len() as u64, "{found}");
    let endpoint = found["records"][0]["statement"]["endpoints"][0]
        .as_str()
        .unwrap()
        .to_string();
    let (host, port) = endpoint.rsplit_once(':').unwrap();
    let fetched = k
        .ctl(&[
            "fetch",
            "--contact",
            &format!("{}?address={host}&port={port}", c.id),
        ])
        .unwrap();
    assert_eq!(fetched["publisher"], c.id.as_str());

    // A query above the spending bound is refused before anything is reserved.
    let owned = number(&balance(&k, &a), "owned");
    let refused = k
        .ctl(&[
            "discovery-resolve",
            "--identity",
            &b.id,
            "--via",
            &a.id,
            "--max-spend",
            "0",
        ])
        .unwrap_err();
    assert!(refused.contains("insufficient"), "{refused}");
    assert_eq!(number(&balance(&k, &a), "owned"), owned);
    let shown = k.ctl(&["discovery"]).unwrap();
    assert!(
        shown["indexers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i == b.id.as_str()),
        "{shown}"
    );
    for node in [&mut k, &mut c, &mut b, &mut a] {
        node.stop();
    }
}

// A requester indexes records signed by another identity: two tied address records are both returned, a newer withdrawal
// hides a share claim, and identities and trust records page through listings. Its retention check passes after the indexer
// restarts, a second check is refused, and a placement whose bytes the indexer lost fails. No log holds key bytes.
#[test]
fn equivocation_withdrawal_and_retention_are_observable() {
    let dir = Dir::new("discovery-evidence");
    let mut a = Node::init(&dir.0, "a", Some(INDEXER));
    let mut b = Node::init(&dir.0, "b", Some(CLIENT));
    let pa = free_port();
    a.start_with(Some(pa), Some("trace"));
    b.start_full_args(None, Some("trace"), &["--contact", &a.contact(pa)]);
    fund(&a, &b, 100);
    eventually("the client never connected", || {
        number(&a.ctl(&["status"]).unwrap(), "connections") == 1
    });
    let x = Key(ed25519_dalek::SigningKey::from_bytes(&[7; 32]));
    let issued = now();
    let address = |expires: u64| Claim {
        sequence: 1,
        issued_at: issued,
        expires_at: expires,
        body: Body::Address(vec![
            talksphere::modules::discovery::codec::Endpoint::from_socket(
                "192.0.2.1:8042".parse().unwrap(),
            )
            .unwrap(),
        ]),
    };
    let first = record_file(&dir, "x1", &x, address(issued + 3600));
    let second = record_file(&dir, "x2", &x, address(issued + 3599));
    for file in [&first, &second] {
        let indexed = b
            .ctl(&[
                "discovery-index",
                "--file",
                file,
                "--via",
                &a.id,
                "--max-spend",
                "2",
            ])
            .unwrap();
        assert!(indexed["hosts"][0]["error"].is_null(), "{indexed}");
    }
    let x_id = talksphere::modules::identity::text::format(x.identity());
    let tied = b
        .ctl(&[
            "discovery-resolve",
            "--identity",
            &x_id,
            "--via",
            &a.id,
            "--max-spend",
            "1",
        ])
        .unwrap();
    assert_eq!(tied["records"].as_array().unwrap().len(), 2, "{tied}");
    let narrow = b
        .ctl(&[
            "discovery-resolve",
            "--identity",
            &x_id,
            "--via",
            &a.id,
            "--max-spend",
            "1",
            "--limit",
            "1",
        ])
        .unwrap_err();
    assert!(narrow.contains("limit"), "{narrow}");

    let share = ShareId([5; 32]);
    let claim = |sequence: u64, available: bool| Claim {
        sequence,
        issued_at: issued,
        expires_at: issued + 3600,
        body: Body::Share {
            share_id: share,
            available,
        },
    };
    let share_hex = "05".repeat(32);
    let locate = |b: &Node| {
        b.ctl(&[
            "discovery-locate",
            "--share",
            &share_hex,
            "--via",
            &a.id,
            "--max-spend",
            "1",
        ])
        .unwrap()["records"]
            .as_array()
            .unwrap()
            .len()
    };
    let positive = record_file(&dir, "s1", &x, claim(1, true));
    b.ctl(&[
        "discovery-index",
        "--file",
        &positive,
        "--via",
        &a.id,
        "--max-spend",
        "2",
    ])
    .unwrap();
    assert_eq!(locate(&b), 1);
    let withdrawn = record_file(&dir, "s2", &x, claim(2, false));
    b.ctl(&[
        "discovery-index",
        "--file",
        &withdrawn,
        "--via",
        &a.id,
        "--max-spend",
        "2",
    ])
    .unwrap();
    assert_eq!(locate(&b), 0);

    b.ctl(&["trust", "--peer", &a.id, "--millionths", "250000"])
        .unwrap();
    let trusted = b
        .ctl(&[
            "discovery-trust-publish",
            "--subject",
            &a.id,
            "--via",
            &a.id,
            "--max-spend",
            "2",
        ])
        .unwrap();
    assert_eq!(
        number(&trusted["record"]["statement"], "score"),
        250_000_000
    );
    let listed = b
        .ctl(&[
            "discovery-trust-list",
            "--via",
            &a.id,
            "--max-spend",
            "2",
            "--limit",
            "10",
        ])
        .unwrap();
    assert_eq!(
        listed["records"][0]["statement"]["subject"],
        a.id.as_str(),
        "{listed}"
    );
    let identities = b
        .ctl(&["discovery-identities", "--via", &a.id, "--max-spend", "2"])
        .unwrap();
    let ids = identities["identities"].as_array().unwrap();
    assert!(
        ids.iter().any(|i| i == x_id.as_str()) && ids.iter().any(|i| i == b.id.as_str()),
        "{identities}"
    );

    // The retention check of the first placement passes after the indexer restarts, and only once.
    let placements = b.ctl(&["discovery"]).unwrap()["placements"]
        .as_array()
        .unwrap()
        .clone();
    let first_placement = text(&placements[0], "indexId");
    a.stop();
    a.start_with(Some(pa), Some("trace"));
    eventually("the client never reconnected", || {
        number(&a.ctl(&["status"]).unwrap(), "connections") == 1
    });
    let before = number(&balance(&b, &a), "owned");
    let checked = b
        .ctl(&[
            "discovery-check",
            "--placement",
            &first_placement,
            "--via",
            &a.id,
        ])
        .unwrap();
    assert_eq!(text(&checked, "outcome"), "pass", "{checked}");
    assert_eq!(
        number(&balance(&b, &a), "owned"),
        before,
        "the included check is free"
    );
    assert!(
        b.ctl(&[
            "discovery-check",
            "--placement",
            &first_placement,
            "--via",
            &a.id
        ])
        .is_err()
    );

    // The indexer loses the bytes of the second placement: its check is reported unavailable and fails.
    let second_placement = text(&placements[1], "indexId");
    let lost = a
        .root
        .join("discovery")
        .join("placements")
        .join(format!("{second_placement}.json"));
    std::fs::remove_file(&lost).unwrap();
    let failed = b
        .ctl(&[
            "discovery-check",
            "--placement",
            &second_placement,
            "--via",
            &a.id,
        ])
        .unwrap();
    assert_eq!(text(&failed, "outcome"), "fail", "{failed}");

    let mut secrets: Vec<Vec<u8>> = vec![x.0.to_bytes().to_vec()];
    for node in [&a, &b] {
        for entry in std::fs::read_dir(node.root.join("identity")).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            if bytes.len() >= 32 {
                secrets.push(bytes[..32].to_vec());
            }
        }
    }
    let paths = [a.log_path(), b.log_path()];
    for node in [&mut b, &mut a] {
        node.stop();
    }
    for path in paths {
        let log = std::fs::read(&path).unwrap();
        assert!(log.len() > 10_000, "no trace output");
        for secret in &secrets {
            assert!(
                !log.windows(secret.len()).any(|w| w == secret.as_slice()),
                "a log held key bytes"
            );
        }
    }
}
