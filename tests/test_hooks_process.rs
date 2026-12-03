//! The test-only node hooks over real processes: a clock offset moves a node's time, and a crash point aborts it exactly
//! there, leaving a warning in its log. These hooks exist only in debug builds, which `cargo test` uses.
#![cfg(target_os = "linux")]
mod support;
use std::time::Duration;
use support::{Dir, Node, free_port, fund, number};

// The current Unix time in seconds.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

// Two nodes one day ahead agree on a lease accepted at that time; the same provider set to abort before acceptance dies
// when the next store reaches it, and says in its log that test hooks were active.
#[test]
fn the_clock_offset_and_crash_points_control_a_node() {
    let dir = Dir::new("test-hooks");
    let mut b = Node::init(&dir.0, "b", None);
    let mut a = Node::init(&dir.0, "a", None);
    // Both nodes move together: quotes and Board times are absolute, so peers a day apart refuse each other.
    for node in [&mut a, &mut b] {
        node.env.push((
            "TALKSPHERE_TEST_CLOCK_OFFSET_SECONDS".into(),
            "86400".into(),
        ));
    }
    let pb = free_port();
    b.start(Some(pb));
    a.start(None);
    fund(&b, &a, 100_000);
    let object = dir.0.join("object");
    std::fs::write(&object, b"abc").unwrap();
    let contact = b.contact(pb);
    a.ctl(&["fetch", "--contact", &contact]).unwrap();
    let store = |a: &Node| {
        a.ctl(&[
            "store",
            "--contact",
            &contact,
            "--file",
            object.to_str().unwrap(),
            "--retention-seconds",
            "60",
            "--max-spend",
            "100",
        ])
    };
    let stored = store(&a).unwrap();
    let accepted = number(&stored, "acceptedAt");
    assert!(
        accepted >= now() + 86_000 && accepted <= now() + 86_500,
        "{stored}"
    );
    b.stop();
    b.env.push((
        "TALKSPHERE_TEST_CRASH_AT".into(),
        "before_acceptance".into(),
    ));
    b.start(Some(pb));
    a.ctl(&["fetch", "--contact", &contact]).unwrap();
    assert!(store(&a).is_err());
    assert!(
        b.wait_exit(Duration::from_secs(20)),
        "the crash point did not abort the node"
    );
    let log = std::fs::read_to_string(b.log_path()).unwrap();
    assert!(log.contains("Test hooks are active"));
    a.stop();
}
