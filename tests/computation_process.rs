//! Computation over real `serve --node-root` processes: a provider with a computation section and two requesters driven
//! through `node-ctl`. A trusted requester runs a value, a thrown error, an endless loop and an oversized result at metered
//! prices and checks a result locally; an untrusted requester is refused without charge; a provider crash during a
//! computation never runs it twice; and no log holds the source or the result text.
#![cfg(target_os = "linux")]
mod support;
use std::time::{Duration, Instant};
use support::{Dir, Node, balance, free_port, fund, number, text};

// Up to two seconds per computation and 32-byte results, so the endless loop and the oversized result stay quick.
const PROVIDER: &str = r#"{"version":1,"computation":{"info":{"maximumExecutionMilliseconds":5000,"maximumResultBytes":32}}}"#;
const CLIENT: &str = r#"{"version":1}"#;
// A marker inside every source and result, which no log may contain.
const MARKER: &str = "UNMISTAKABLE-COMPUTED-TEXT";

// Run `source` at `provider` with a limit of `limit_ms` and a spending bound of `spend`.
fn compute(
    client: &Node,
    provider: &str,
    source: &str,
    limit_ms: u64,
    spend: u64,
) -> Result<serde_json::Value, String> {
    client.ctl(&[
        "compute",
        "--via",
        provider,
        "--source",
        source,
        "--max-ms",
        &limit_ms.to_string(),
        "--max-spend",
        &spend.to_string(),
    ])
}

// The credits `client` still owns at `provider`.
fn owned(client: &Node, provider: &Node) -> u64 {
    number(&balance(client, provider), "owned")
}

// A trusted client buys each outcome at its metered price and checks a result locally; an untrusted one is refused before
// anything is reserved; a crash during a computation leaves it uncharged and unrepeated; logs never hold source or results.
#[test]
fn computations_run_at_metered_prices_only_for_trusted_requesters() {
    let dir = Dir::new("computation-journey");
    let mut p = Node::init(&dir.0, "p", Some(PROVIDER));
    let mut k = Node::init(&dir.0, "k", Some(CLIENT));
    let mut u = Node::init(&dir.0, "u", Some(CLIENT));
    let pp = free_port();
    p.start_with(Some(pp), Some("trace"));
    k.start_full_args(None, Some("trace"), &["--contact", &p.contact(pp)]);
    u.start_full_args(None, Some("trace"), &["--contact", &p.contact(pp)]);
    fund(&p, &k, 100);
    fund(&p, &u, 100);
    // The provider does not trust u at all, although u holds its credits.
    p.ctl(&["trust", "--peer", &u.id, "--millionths", "0"])
        .unwrap();
    let via = p.contact(pp);

    // Worker startup is inside the billed interval: a trivial source measures it.
    let started = Instant::now();
    let trivial = compute(&k, &via, &format!("'{MARKER}'.length"), 5000, 5).unwrap();
    eprintln!(
        "computation_process: a trivial computation billed {} ms (round trip {} ms)",
        number(&trivial, "billedMilliseconds"),
        started.elapsed().as_millis()
    );
    assert_eq!(trivial["outcome"], "result", "{trivial}");
    assert_eq!(number(&trivial, "maximumPrice"), 5, "{trivial}");
    let mut spent = number(&trivial, "price");

    // A value: the result text is the String conversion, billed from the measured time.
    let value = compute(
        &k,
        &via,
        &format!("'{MARKER}'.slice(0, 4) + (1+1)"),
        2000,
        2,
    )
    .unwrap();
    assert_eq!(
        (&value["outcome"], &value["result"]),
        (&"result".into(), &"UNMI2".into()),
        "{value}"
    );
    let billed = number(&value, "billedMilliseconds");
    assert!(
        (1..=2000).contains(&billed) && number(&value, "price") == billed.div_ceil(1000),
        "{value}"
    );
    spent += number(&value, "price");
    // A thrown error is a billed execution error with a diagnostic.
    let error = compute(&k, &via, "throw new Error('boom')", 2000, 2).unwrap();
    assert_eq!(error["outcome"], "executionError", "{error}");
    assert!(text(&error, "diagnostic").contains("boom"), "{error}");
    spent += number(&error, "price");
    // An endless loop reaches the limit: 1500 ms bills the whole limit at the maximum price.
    let endless = compute(&k, &via, "for (;;) {}", 1500, 2).unwrap();
    assert_eq!(
        (
            &endless["outcome"],
            number(&endless, "billedMilliseconds"),
            number(&endless, "price")
        ),
        (&"timeLimitReached".into(), 1500, 2),
        "{endless}"
    );
    spent += 2;
    // A result above the provider's 32 bytes is a billed execution error, never returned.
    let large = compute(&k, &via, &format!("'{MARKER}'.repeat(2)"), 2000, 2).unwrap();
    assert_eq!(
        (&large["outcome"], &large["diagnostic"]),
        (
            &"executionError".into(),
            &"result text exceeds maximumResultBytes".into()
        ),
        "{large}"
    );
    assert!(large.get("result").is_none());
    spent += number(&large, "price");
    // A spending bound below the maximum price is refused before anything is sent.
    assert!(
        compute(&k, &via, "1", 5000, 4)
            .unwrap_err()
            .contains("insufficient")
    );
    assert_eq!(owned(&k, &p), 100 - spent);

    // The local check runs the kept value again on k's own worker: equal result texts pass.
    let checked = k
        .ctl(&[
            "compute-check",
            "--operation",
            &text(&value, "operation"),
            "--deterministic",
        ])
        .unwrap();
    assert_eq!(
        (&checked["outcome"], &checked["checkedResult"]),
        (&"pass".into(), &"UNMI2".into()),
        "{checked}"
    );
    let unrepeatable = k
        .ctl(&["compute-check", "--operation", &text(&endless, "operation")])
        .unwrap();
    assert_eq!(unrepeatable["outcome"], "inconclusive", "{unrepeatable}");
    assert_eq!(owned(&k, &p), 100 - spent, "a check costs nothing");

    // u is not trusted: refused before acceptance (by the provider's peer policy or its Computation admission), nothing
    // charged, nothing run.
    let refused = compute(&u, &via, "1", 1000, 5).unwrap_err();
    assert!(
        ["denied", "refused", "limit"]
            .iter()
            .any(|code| refused.contains(code)),
        "{refused}"
    );
    assert_eq!(owned(&u, &p), 100);

    // The provider crashes during a computation. After its restart the attempt is failed without a charge and never run
    // again; the requester sees an error, not a result.
    let before = owned(&k, &p);
    let pending = std::thread::scope(|scope| {
        let running = scope.spawn(|| compute(&k, &via, "for (;;) {}", 5000, 5));
        std::thread::sleep(Duration::from_millis(1500));
        p.crash();
        running.join().unwrap()
    });
    assert!(pending.is_err(), "{pending:?}");
    p.start_with(Some(pp), Some("trace"));
    let log = std::fs::read_to_string(p.log_path()).unwrap();
    assert!(
        log.contains("interrupted by a restart"),
        "the interrupted computation was not failed"
    );
    assert!(
        std::fs::read_dir(p.root.join("computation").join("journal"))
            .unwrap()
            .filter_map(Result::ok)
            .all(|entry| !std::fs::read_to_string(entry.path())
                .unwrap()
                .contains("started")),
        "an attempt is still marked started"
    );
    assert_eq!(owned(&k, &p), before, "the crashed computation was charged");
    // The restarted provider still serves: a new invocation is a separate computation.
    let again = compute(&k, &via, "6*7", 2000, 2).unwrap();
    assert_eq!(again["result"], "42", "{again}");

    for node in [&mut p, &mut k, &mut u] {
        node.stop();
    }
    for node in [&p, &k, &u] {
        let log = std::fs::read_to_string(node.log_path()).unwrap();
        assert!(!log.contains(MARKER), "a log holds computed text");
        assert!(!log.contains("UNMI2"), "a log holds a result");
    }
}
