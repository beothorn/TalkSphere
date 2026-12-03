//! The PoC guide's three identities as real node processes: Alice (reachable), Bob (outbound only) and Carol (a second
//! reachable provider with her own ledger), each with its own root, keys, clock offset and log.
use super::{Dir, Node, free_port};
use std::time::Duration;

/// Alice, Bob and Carol in one private directory.
pub struct Cast {
    pub dir: Dir,
    pub alice: Node,
    pub bob: Node,
    pub carol: Node,
    pub alice_port: u16,
    pub carol_port: u16,
}

/// Node configurations of the three identities; `None` is the default minimum node.
#[derive(Default, Clone, Copy)]
pub struct Configs<'a> {
    pub alice: Option<&'a str>,
    pub bob: Option<&'a str>,
    pub carol: Option<&'a str>,
}

impl Cast {
    /// Initialize the three nodes under `name`, every node moved forward by `offset_seconds` (all together, since
    /// peers compare absolute times).
    pub fn new(name: &str, configs: Configs<'_>, offset_seconds: u64) -> Self {
        let dir = Dir::new(name);
        let mut alice = Node::init(&dir.0, "alice", configs.alice);
        let mut bob = Node::init(&dir.0, "bob", configs.bob);
        let mut carol = Node::init(&dir.0, "carol", configs.carol);
        for node in [&mut alice, &mut bob, &mut carol] {
            node.env.push((
                "TALKSPHERE_TEST_CLOCK_OFFSET_SECONDS".into(),
                offset_seconds.to_string(),
            ));
        }
        Self {
            dir,
            alice,
            bob,
            carol,
            alice_port: free_port(),
            carol_port: free_port(),
        }
    }

    /// Start Alice and Carol listening and Bob dialing out to both, with trace logs.
    pub fn start(&mut self) {
        self.alice.start_with(Some(self.alice_port), Some("trace"));
        self.carol.start_with(Some(self.carol_port), Some("trace"));
        self.start_bob();
    }

    /// Start (or restart) Bob, keeping live connections to Alice and Carol.
    pub fn start_bob(&mut self) {
        let (alice, carol) = (self.alice_contact(), self.carol_contact());
        self.bob.start_full_args(
            None,
            Some("trace"),
            &["--contact", &alice, "--contact", &carol],
        );
    }

    /// Alice's contact text.
    pub fn alice_contact(&self) -> String {
        self.alice.contact(self.alice_port)
    }

    /// Carol's contact text.
    pub fn carol_contact(&self) -> String {
        self.carol.contact(self.carol_port)
    }

    /// Wait until `check` holds or fail with `message`.
    pub fn eventually(message: &str, within: Duration, mut check: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + within;
        while !check() {
            assert!(std::time::Instant::now() < deadline, "{message}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Fail when any node's log contains one of `secrets`, naming the node.
    pub fn assert_logs_exclude(&self, secrets: &[&str]) {
        for (name, node) in [
            ("alice", &self.alice),
            ("bob", &self.bob),
            ("carol", &self.carol),
        ] {
            let log = std::fs::read_to_string(node.log_path()).unwrap_or_default();
            for secret in secrets {
                assert!(
                    !log.contains(secret),
                    "{name}'s log holds a secret or private content"
                );
            }
        }
    }
}
