use std::process::{Command, Output};

fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_talksphere"))
        .args(arguments)
        .output()
        .expect("TalkSphere executable should run")
}

fn successful_stdout(arguments: &[&str]) -> String {
    let output = run(arguments);
    assert!(output.status.success(), "{arguments:?}: {output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).expect("CLI output should be UTF-8")
}

#[test]
fn overview_is_successful_and_discovers_detailed_help() {
    let overview = successful_stdout(&["--help"]);
    assert!(overview.contains("talksphere help <topic>"));
    assert!(overview.contains("serve"));
    assert!(overview.contains("--version"));
    assert!(overview.contains(
        "authenticated Transport server available on Linux; Peer Protocol library and explicit custom-node example available; minimum useful paid Storage node via node-init, serve --node-root and node-ctl"
    ));
    for arguments in [&[][..], &["-h"], &["help"]] {
        assert_eq!(successful_stdout(arguments), overview);
    }
}

#[test]
fn command_and_option_details_are_accessible_without_starting_server() {
    for topic in [
        "help",
        "version",
        "serve",
        "--help",
        "-h",
        "--version",
        "-V",
    ] {
        let details = successful_stdout(&["help", topic]);
        assert!(details.contains("Usage:"), "{topic}: {details}");
    }
    let serve_help = successful_stdout(&["help", "serve"]);
    assert!(serve_help.contains("opens no sockets"));
    assert!(serve_help.contains("existing protected keys"));
    assert!(serve_help.contains("plans/4_Transport_integration/PLAN.md"));
    assert_eq!(successful_stdout(&["serve", "--help"]), serve_help);
    assert_eq!(successful_stdout(&["serve", "-h"]), serve_help);
    assert_eq!(
        successful_stdout(&["help", "--version"]),
        successful_stdout(&["help", "version"])
    );
}

// The peer policy topic is discoverable under each spelling, and the node-ctl help names every policy,
// wanted-Storage and replica action so none is undocumented.
#[test]
fn policy_help_is_discoverable_and_node_ctl_help_names_every_new_action() {
    let policy = successful_stdout(&["help", "policy"]);
    for name in ["policy.json", "policy-sim", "policy_sim"] {
        assert_eq!(successful_stdout(&["help", name]), policy, "{name}");
    }
    assert!(
        policy.contains("docs_technical/policy/PARAMETERS.md") && policy.contains("policy_sim")
    );
    assert!(successful_stdout(&["--help"]).contains("help policy"));
    let node_ctl = successful_stdout(&["help", "node-ctl"]);
    for action in [
        "fulfil",
        "wanted-add",
        "replica-add",
        "replicas",
        "policy-show",
        "policy-explain",
    ] {
        assert!(node_ctl.contains(action), "node-ctl help lacks {action}");
    }
    let node = successful_stdout(&["help", "node-show"]);
    assert!(node.contains("policy.json"));
    let serve = successful_stdout(&["help", "--contact"]);
    assert!(serve.contains("reconnectMaxSeconds") && serve.contains("pingSeconds"));
}

#[test]
fn version_is_derived_from_package_metadata() {
    let expected = format!("talksphere {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(successful_stdout(&["--version"]), expected);
    assert_eq!(successful_stdout(&["-V"]), expected);
}

// Missing required store selection is a syntax error and cannot start a server.
#[test]
fn serve_requires_explicit_identity_selection() {
    let output = run(&["serve"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("--identity-store"));
    assert!(error.contains("talksphere --help"));
}

#[test]
fn invalid_arguments_report_usage_errors_on_stderr() {
    for arguments in [
        vec!["unknown"],
        vec!["help", "unknown"],
        vec!["serve", "--listen", "127.0.0.1:8000"],
        vec!["--version", "extra"],
        vec!["--help", "extra"],
    ] {
        let output = run(&arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("error:"));
        assert!(error.contains("talksphere --help"));
    }
}

#[cfg(unix)]
#[test]
fn non_utf8_arguments_report_a_usage_error_without_panicking() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    let output = Command::new(env!("CARGO_BIN_EXE_talksphere"))
        .arg(OsString::from_vec(vec![0xff]))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("valid UTF-8"));
    assert!(!error.contains("panicked"));
}

// Local Services exercise instructions remain discoverable without initializing stores or opening sockets.
#[test]
fn services_help_explains_scope_and_recovery() {
    let details = successful_stdout(&["help", "services"]);
    for text in [
        "cargo run --locked --example services",
        "price=7, remaining=93",
        "volatile",
        "fresh grants",
        "no application protocol",
    ] {
        assert!(details.contains(text), "{details}");
    }
}

// Peer Protocol remains discoverable without creating keys, stores, grants or network listeners.
#[test]
fn peer_protocol_help_explains_explicit_nodes_and_configuration() {
    let overview = successful_stdout(&["--help"]);
    assert!(overview.contains("help peer-protocol"));
    let details = successful_stdout(&["help", "peer-protocol"]);
    for text in [
        "cargo run --locked --example peer -- run",
        "help run",
        "volatile",
        "no application protocol",
        "bounded workers",
        "RUST_LOG",
        "RUNTIME.md",
        "status 0",
    ] {
        assert!(details.contains(text), "{details}");
    }
}

// The Storage topic advertises the explicit Linux exercise and exposes detailed help without acquiring state.
#[test]
fn storage_help_describes_the_native_exercise() {
    assert!(successful_stdout(&["--help"]).contains("help storage"));
    let details = successful_stdout(&["help", "storage"]);
    assert!(details.contains("cargo run --locked --example storage -- run"));
    assert!(details.contains("cargo run --locked --example storage -- help run"));
    assert!(details.contains("RUST_LOG"));
}

// The Messaging topic advertises the explicit Linux exercise and exposes detailed help without acquiring state.
#[test]
fn messaging_help_describes_the_replicated_exercise() {
    assert!(successful_stdout(&["--help"]).contains("help messaging"));
    let details = successful_stdout(&["help", "messaging"]);
    assert!(details.contains("cargo run --locked --example messaging -- run"));
    assert!(details.contains("cargo run --locked --example messaging -- help run"));
    assert!(details.contains("two providers"));
    assert!(details.contains("RUST_LOG"));
    assert!(details.contains("docs_technical/messaging/EXERCISE.md"));
}

// The pages topic advertises the explicit Linux exercise and exposes detailed help without acquiring state, under both of its names.
#[test]
fn pages_help_describes_the_hosted_exercise() {
    assert!(successful_stdout(&["--help"]).contains("help pages"));
    let details = successful_stdout(&["help", "pages"]);
    assert!(details.contains("cargo run --locked --example pages -- run"));
    assert!(details.contains("cargo run --locked --example pages -- help run"));
    assert!(details.contains("two hosts"));
    assert!(details.contains("never accepts connections") || details.contains("only dials out"));
    assert!(details.contains("RUST_LOG"));
    assert!(details.contains("docs_technical/pages/EXERCISE.md"));
    assert_eq!(successful_stdout(&["help", "hosted-publications"]), details);
}

// The feeds topic advertises the explicit Linux exercise and exposes detailed help without acquiring state, under both of its names.
#[test]
fn feeds_help_describes_both_delivery_modes() {
    assert!(successful_stdout(&["--help"]).contains("help feeds"));
    let details = successful_stdout(&["help", "feeds"]);
    assert!(details.contains("cargo run --locked --example feeds -- run"));
    assert!(details.contains("cargo run --locked --example feeds -- help run"));
    assert!(details.contains("two hosts"));
    assert!(details.contains("direct publisher"));
    assert!(details.contains("only dials out"));
    assert!(details.contains("restricted"));
    assert!(details.contains("untrusted"));
    assert!(details.contains("RUST_LOG"));
    assert!(details.contains("docs_technical/feeds/EXERCISE.md"));
    assert_eq!(successful_stdout(&["help", "public-feeds"]), details);
}

// The journey topic explains servers, outbound-only clients and every family command under each of its names, and every new
// node-ctl option spelling resolves to the node-ctl topic.
#[test]
fn journey_help_lists_family_sections_and_commands() {
    assert!(successful_stdout(&["--help"]).contains("help journey"));
    let details = successful_stdout(&["help", "journey"]);
    for needle in [
        "messaging",
        "hostedPublications",
        "never needs to accept connections",
        "fulfil",
        "message-send",
        "page-publish",
        "feed-read",
        "--max-spend",
        "unknown_outcome",
        "3219a71",
        "docs_technical/client-journey/WALKTHROUGH.md",
    ] {
        assert!(details.contains(needle), "{needle}");
    }
    assert_eq!(successful_stdout(&["help", "client-journey"]), details);
    assert_eq!(successful_stdout(&["help", "messages"]), details);
    let node_ctl = successful_stdout(&["help", "node-ctl"]);
    for option in [
        "--to",
        "--credential",
        "--via",
        "--message",
        "--placement",
        "--minimum-release",
        "--dir",
        "--sequence",
        "--readers",
        "--body",
        "--own-feed",
        "--direct",
        "--hosts",
    ] {
        assert_eq!(successful_stdout(&["help", option]), node_ctl, "{option}");
    }
    assert!(successful_stdout(&["help", "node-init"]).contains("hostedPublications"));
}

// The Computation topic is reachable under every spelling, node-ctl help names both actions, and the hidden worker
// rejects arguments as a usage error.
#[test]
fn computation_help_is_discoverable() {
    let topic = successful_stdout(&["help", "computation"]);
    for name in [
        "compute",
        "compute-check",
        "compute-worker",
        "--max-ms",
        "--source",
        "--language",
        "--language-version",
        "--operation",
        "--deterministic",
    ] {
        assert_eq!(successful_stdout(&["help", name]), topic, "{name}");
    }
    assert!(
        topic.contains("minimumTrust") && topic.contains("plans/20_Computation_module/PLAN.md")
    );
    assert_eq!(successful_stdout(&["compute-worker", "--help"]), topic);
    assert!(successful_stdout(&["--help"]).contains("help computation"));
    let node_ctl = successful_stdout(&["help", "node-ctl"]);
    assert!(node_ctl.contains("compute --via") && node_ctl.contains("compute-check --operation"));
    let output = run(&["compute-worker", "extra"]);
    assert_eq!(output.status.code(), Some(2));
}

// The worker evaluates one request read on stdin and writes one reply line on stdout: a value, a language error and a
// result above the bound; a malformed request exits 1 with nothing on stdout. Its own limits stop a source that exhausts
// its address space or loops past its CPU seconds, without a reply (the launcher's deadline usually comes first).
#[cfg(target_os = "linux")]
#[test]
fn the_compute_worker_serves_one_request() {
    use std::io::Write;
    let serve = |request: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_talksphere"))
            .arg("compute-worker")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let request = |source: &str| {
        serde_json::json!({"source": source, "resultBytes": 16, "memoryBytes": 268_435_456u64, "cpuSeconds": 5})
            .to_string()
    };
    let output = serve(&request("6*7"));
    assert!(output.status.success());
    assert_eq!(output.stdout, b"{\"result\":\"42\"}\n");
    let output = serve(&request("throw new Error('boom')"));
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(reply["error"].as_str().unwrap().contains("boom"));
    assert_eq!(
        serve(&request("'x'.repeat(17)")).stdout,
        b"{\"tooLarge\":true}\n"
    );
    let output = serve("not json");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let limited = |source: &str, memory_bytes: u64, cpu_seconds: u64| {
        serde_json::json!({"source": source, "resultBytes": 16, "memoryBytes": memory_bytes, "cpuSeconds": cpu_seconds})
            .to_string()
    };
    for request in [
        limited("let s = 'x'; for (;;) s = s + s;", 67_108_864, 30),
        limited("for (;;) {}", 268_435_456, 1),
    ] {
        let output = serve(&request);
        assert!(!output.status.success(), "{request}");
        assert!(output.stdout.is_empty(), "{request}");
    }
}

// The Node API topic is reachable under every spelling; node-api-token refuses bad syntax with status 2 and a missing
// node root with status 1, and creates and revokes a client in a real root without printing the token.
#[test]
fn node_api_help_and_tokens() {
    let topic = successful_stdout(&["help", "node-api"]);
    for name in [
        "nodeApi",
        "node-api-token",
        "--client",
        "--create",
        "--revoke",
    ] {
        assert_eq!(successful_stdout(&["help", name]), topic, "{name}");
    }
    assert!(topic.contains("loopback") && topic.contains("plans/21_Node_API_module/PLAN.md"));
    assert_eq!(successful_stdout(&["node-api-token", "--help"]), topic);
    assert!(successful_stdout(&["--help"]).contains("node-api-token"));
    assert_eq!(
        run(&["node-api-token", "--node-root", "r", "--client", "ui"])
            .status
            .code(),
        Some(2)
    );
    let dir = std::env::temp_dir().join(format!("talksphere-cli-api-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let root = dir.join("node");
    let token = dir.join("ui.token");
    let args = |extra: &[&str]| -> Vec<String> {
        let mut words: Vec<String> = [
            "node-api-token",
            "--node-root",
            root.to_str().unwrap(),
            "--client",
            "ui",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        words.extend(extra.iter().map(|s| s.to_string()));
        words
    };
    let output = |extra: &[&str]| {
        let words = args(extra);
        run(&words.iter().map(String::as_str).collect::<Vec<_>>())
    };
    assert_eq!(output(&["--revoke"]).status.code(), Some(1));
    assert!(
        run(&["node-init", "--node-root", root.to_str().unwrap()])
            .status
            .success()
    );
    let created = output(&["--create", token.to_str().unwrap()]);
    assert!(created.status.success(), "{created:?}");
    let secret = std::fs::read_to_string(&token).unwrap();
    assert!(!String::from_utf8_lossy(&created.stdout).contains(secret.trim()));
    assert_eq!(
        output(&["--create", dir.join("other").to_str().unwrap()])
            .status
            .code(),
        Some(1)
    );
    assert!(output(&["--revoke"]).status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

// The backup topic is reachable under every spelling, and both commands refuse bad syntax with status 2 and a missing
// root or backup with status 1.
#[test]
fn backup_help_and_refusals() {
    let topic = successful_stdout(&["help", "node-backup"]);
    for name in ["backup", "restore", "node-restore", "--backup"] {
        assert_eq!(successful_stdout(&["help", name]), topic, "{name}");
    }
    assert!(topic.contains("not encrypted") && topic.contains("stopped"));
    assert_eq!(
        run(&["node-backup", "--node-root", "r"]).status.code(),
        Some(2)
    );
    let missing = std::env::temp_dir().join(format!("talksphere-no-node-{}", std::process::id()));
    let output = missing.with_extension("backup");
    let refused = run(&[
        "node-backup",
        "--node-root",
        missing.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
    ]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(!output.exists());
    let refused = run(&[
        "node-restore",
        "--backup",
        output.to_str().unwrap(),
        "--node-root",
        missing.to_str().unwrap(),
    ]);
    assert_eq!(refused.status.code(), Some(1));
}
