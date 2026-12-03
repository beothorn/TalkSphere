//! The PoC crash matrix over real processes (plan 22 step 14, extending AT-E04 to one family per price model).
//!
//! For a Storage store (fixed quote), a Messaging placement (quote with release credits) and a Computation (metered),
//! the provider, and separately the requester, is started with `TALKSPHERE_TEST_CRASH_AT` set to each crash point. The
//! request runs once; a node that aborted is restarted without the hook. Then:
//!
//! - balances never underflow, and the provider charged at most once;
//! - a maintenance pass after restart applies nothing again;
//! - a lease the requester recorded is still retrievable after restart;
//! - a request whose result is uncertain reports `unknown_outcome`, is recorded, and is never silently retried;
//! - the restarted pair serves a fresh request, charged exactly once on top.
//!
//! A point the crashing side never passes (for example `during_result` on the requester) leaves that node running; the
//! request then succeeds normally, which the test also checks.
#![cfg(target_os = "linux")]
mod support;
use serde_json::Value;
use std::time::Duration;
use support::{Dir, Node, balance, free_port, fund, number};

/// The crash points of `src/test_hooks.rs` that a service exchange passes.
const POINTS: [&str; 5] = [
    "before_acceptance",
    "during_input",
    "before_commit",
    "after_commit",
    "during_result",
];
/// Credits the provider issues to the requester before the request.
const FUNDING: u64 = 100_000;
/// The spending bound of each request; a single charge of every family fits below it.
const MAX_SPEND: u64 = 5_000;
/// A computation provider with a short limit, so the matrix stays quick.
const COMPUTATION: &str = r#"{"version":1,"computation":{"info":{"maximumExecutionMilliseconds":2000,"maximumResultBytes":32}}}"#;
/// A Messaging server.
const MESSAGING: &str = r#"{"version":1,"messaging":{}}"#;

/// One service family, standing for one CR2SE price model.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Family {
    /// Storage store: a fixed quoted price.
    Storage,
    /// Messaging placement: a quoted price with release credits.
    Messaging,
    /// Computation: a metered price up to the reserved maximum.
    Computation,
}

/// Which process carries the crash point.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Provider,
    Requester,
}

/// A provider and requester pair in one temporary directory.
struct Pair {
    dir: Dir,
    provider: Node,
    requester: Node,
    port: u16,
}

impl Pair {
    // Initialize both nodes for `family`, start them with the crash point on `side`, and fund the requester.
    fn start(family: Family, side: Side, point: &str) -> Self {
        let dir = Dir::new(&format!("crash-{family:?}-{side:?}-{point}"));
        let config = match family {
            Family::Storage => None,
            Family::Messaging => Some(MESSAGING),
            Family::Computation => Some(COMPUTATION),
        };
        let mut provider = Node::init(&dir.0, "p", config);
        let mut requester = Node::init(&dir.0, "r", None);
        let crash = ("TALKSPHERE_TEST_CRASH_AT".to_string(), point.to_string());
        match side {
            Side::Provider => provider.env.push(crash),
            Side::Requester => requester.env.push(crash),
        }
        let port = free_port();
        provider.start(Some(port));
        let contact = provider.contact(port);
        requester.start_args(None, &["--contact", &contact]);
        fund(&provider, &requester, FUNDING);
        requester.ctl(&["fetch", "--contact", &contact]).unwrap();
        Self {
            dir,
            provider,
            requester,
            port,
        }
    }

    // Run one request of `family` and return its reply or error text. Messaging answers per server, so a placement whose
    // only server failed is returned as that server's `code: message` error.
    fn request(&self, family: Family) -> Result<Value, String> {
        let reply = self.send(family)?;
        match reply["servers"][0]["error"].as_str() {
            Some(code) => Err(format!(
                "{code}: {}",
                reply["servers"][0]["message"].as_str().unwrap_or_default()
            )),
            None => Ok(reply),
        }
    }

    // Send the raw request of `family` through node-ctl.
    fn send(&self, family: Family) -> Result<Value, String> {
        let contact = self.provider.contact(self.port);
        let spend = MAX_SPEND.to_string();
        match family {
            Family::Storage => {
                let object = self.dir.0.join("object");
                std::fs::write(&object, b"crash matrix object").unwrap();
                self.requester.ctl(&[
                    "store",
                    "--contact",
                    &contact,
                    "--file",
                    object.to_str().unwrap(),
                    "--retention-seconds",
                    "60",
                    "--max-spend",
                    &spend,
                ])
            }
            Family::Messaging => {
                let credential = self.dir.0.join("credential");
                let own = self.requester.ctl(&["credential"]).unwrap();
                std::fs::write(&credential, own.to_string()).unwrap();
                let message = self.dir.0.join("message");
                std::fs::write(&message, b"crash matrix message").unwrap();
                self.requester.ctl(&[
                    "message-send",
                    "--to",
                    &self.requester.id,
                    "--credential",
                    credential.to_str().unwrap(),
                    "--file",
                    message.to_str().unwrap(),
                    "--via",
                    &contact,
                    "--retention-seconds",
                    "60",
                    "--max-spend",
                    &spend,
                ])
            }
            Family::Computation => self.requester.ctl(&[
                "compute",
                "--via",
                &contact,
                "--source",
                "6 * 7",
                "--max-ms",
                "1000",
                "--max-spend",
                &spend,
            ]),
        }
    }

    // Credits the provider has charged the requester so far; reading it also proves neither side underflowed.
    fn charged(&self) -> u64 {
        let issued = number(&balance(&self.provider, &self.requester), "issued");
        assert!(
            issued <= FUNDING,
            "the provider issued more than it granted"
        );
        let owned = number(&balance(&self.requester, &self.provider), "owned");
        assert!(
            owned <= FUNDING,
            "the requester owns more than it was given"
        );
        FUNDING - issued
    }

    // Restart whichever node aborted, without the crash point; `crashed` names it.
    fn restart(&mut self, crashed: Side) {
        match crashed {
            Side::Provider => {
                self.provider.env.clear();
                self.provider.start(Some(self.port));
            }
            Side::Requester => {
                self.requester.env.clear();
                let contact = self.provider.contact(self.port);
                self.requester.start_args(None, &["--contact", &contact]);
                self.requester
                    .ctl(&["fetch", "--contact", &contact])
                    .unwrap();
            }
        }
    }
}

/// What one matrix cell observed, printed as one line of the matrix.
struct Cell {
    family: Family,
    side: Side,
    point: &'static str,
    crashed: bool,
    first: Result<Value, String>,
    charged: u64,
    unknown: usize,
    leases: u64,
}

// Whether a request error reports an uncertain outcome.
fn is_unknown(error: &str) -> bool {
    error.contains("unknown_outcome")
}

// Run one cell of the matrix and check its invariants; see the module documentation.
fn cell(family: Family, side: Side, point: &'static str) -> Cell {
    let mut pair = Pair::start(family, side, point);
    let first = pair.request(family);
    let crashing = match side {
        Side::Provider => &mut pair.provider,
        Side::Requester => &mut pair.requester,
    };
    let crashed = crashing.exited(Duration::from_secs(10));
    if crashed {
        pair.restart(side);
    } else {
        // The point is not on this side's path, so nothing interrupted the request.
        assert!(first.is_ok(), "{family:?}/{side:?}/{point}: {first:?}");
    }
    let charged = pair.charged();
    // A maintenance pass (about one second) must not apply anything a second time.
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(
        pair.charged(),
        charged,
        "{family:?}/{side:?}/{point}: maintenance changed the charge"
    );
    assert!(
        charged <= MAX_SPEND,
        "{family:?}/{side:?}/{point}: {charged}"
    );
    let unknown = pair
        .requester
        .ctl(&["outcomes", "--unknown"])
        .unwrap()
        .as_array()
        .map_or(0, Vec::len);
    match &first {
        Ok(reply) => {
            assert!(
                charged > 0,
                "{family:?}/{side:?}/{point}: success without a charge: {reply}"
            );
            if let Some(price) = reply.get("price").and_then(Value::as_u64) {
                assert_eq!(charged, price, "{family:?}/{side:?}/{point}: {reply}");
            }
        }
        // A provider crash reaches the requester as `unknown_outcome`; a requester crash cuts the control reply, and
        // the operation it had begun reads back as unknown after the restart. Either way it is recorded, not retried.
        Err(error) => {
            assert!(
                is_unknown(error) || side == Side::Requester,
                "{family:?}/{side:?}/{point}: {error}"
            );
            assert_eq!(
                unknown, 1,
                "{family:?}/{side:?}/{point}: unknown not recorded"
            );
        }
    }
    // An accepted Storage lease the requester recorded survives the crash.
    let leases = number(&pair.requester.ctl(&["status"]).unwrap(), "leases");
    if leases == 1 {
        let listed = pair.requester.ctl(&["leases"]).unwrap();
        let lease = listed[0]["leaseId"].as_str().unwrap().to_string();
        let retrieved = pair.requester.ctl(&[
            "retrieve",
            "--lease",
            &lease,
            "--max-spend",
            &MAX_SPEND.to_string(),
        ]);
        assert!(
            retrieved.is_ok(),
            "{family:?}/{side:?}/{point}: {retrieved:?}"
        );
    }
    // Nothing was retried behind the caller's back, and a fresh request is charged exactly once on top.
    let before = pair.charged();
    let second = pair.request(family);
    assert!(second.is_ok(), "{family:?}/{side:?}/{point}: {second:?}");
    let after = pair.charged();
    assert!(
        after > before,
        "{family:?}/{side:?}/{point}: second request free"
    );
    if let Some(price) = second
        .as_ref()
        .unwrap()
        .get("price")
        .and_then(Value::as_u64)
    {
        assert_eq!(after - before, price, "{family:?}/{side:?}/{point}");
    }
    Cell {
        family,
        side,
        point,
        crashed,
        first,
        charged,
        unknown,
        leases,
    }
}

// Run every crash point for one family and side, printing the observed matrix rows.
fn run(family: Family, side: Side) {
    for point in POINTS {
        let cell = cell(family, side, point);
        eprintln!(
            "crash matrix | {:?} | {:?} | {} | crashed {} | first {} | charged {} | unknown recorded {} | leases {}",
            cell.family,
            cell.side,
            cell.point,
            cell.crashed,
            match &cell.first {
                Ok(_) => "ok".to_string(),
                Err(error) => error.chars().take(80).collect(),
            },
            cell.charged,
            cell.unknown,
            cell.leases,
        );
    }
}

// Storage store with the provider crashing at each point.
#[test]
fn storage_provider_crashes() {
    run(Family::Storage, Side::Provider);
}

// Storage store with the requester crashing at each point.
#[test]
fn storage_requester_crashes() {
    run(Family::Storage, Side::Requester);
}

// Messaging placement with the provider crashing at each point.
#[test]
fn messaging_provider_crashes() {
    run(Family::Messaging, Side::Provider);
}

// Messaging placement with the requester crashing at each point.
#[test]
fn messaging_requester_crashes() {
    run(Family::Messaging, Side::Requester);
}

// Computation with the provider crashing at each point.
#[test]
fn computation_provider_crashes() {
    run(Family::Computation, Side::Provider);
}

// Computation with the requester crashing at each point.
#[test]
fn computation_requester_crashes() {
    run(Family::Computation, Side::Requester);
}
