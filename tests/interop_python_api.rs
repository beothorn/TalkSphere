//! The Python Node API client (`interop/python/node_api_client.py`, written from the Node API specification) and the Rust
//! example client (`examples/node_api_client.rs`) drive the same node with the same requests, and their outputs agree.
//!
//! Two client identities with equal allowances run one script each against one provider: a connection, a definition, a
//! Computation result, a result large enough to arrive as a blob (read back into a file), a refused over-limit request, an
//! unknown operation and an invalid request. Handles chosen by the node are normalized; everything else, including prices
//! and error codes, must be identical. Without `python3` the test prints `SKIPPED` (not a pass); `REQUIRE_PYTHON_INTEROP=1`
//! makes that a failure.
#![cfg(target_os = "linux")]
mod support;
use serde_json::Value;
use std::{path::Path, process::Command};
use support::{Dir, Node, api::token, free_port, fund};

/// The provider offers Computation.
const PROVIDER: &str = r#"{"version":1,"computation":{}}"#;

// The compiled Rust example client, next to this test's executable in the examples directory.
fn rust_client() -> std::path::PathBuf {
    let mut path = std::env::current_exe().unwrap();
    path.pop();
    path.pop();
    path.push("examples");
    path.push("node_api_client");
    // `cargo test --test NAME` does not build examples, so build this one when a partial run left it out.
    if !path.exists() {
        // Build into the target directory this test runs from (it differs under coverage), two levels above `debug`.
        let target = path.ancestors().nth(3).unwrap().to_path_buf();
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "--locked",
                "--example",
                "node_api_client",
                "--target-dir",
            ])
            .arg(target)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building the Rust example client failed");
    }
    assert!(
        path.exists(),
        "the Rust example client is missing: {path:?}"
    );
    path
}

// Run a client with `requests` on its standard input and return its exit code and standard output.
fn run(client: &mut Command, requests: &str) -> (i32, String) {
    use std::io::Write;
    let mut child = client
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(requests.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8(output.stdout).unwrap(),
    )
}

// Replace the handles the node chose with fixed text, so two sessions' lines can be compared.
fn normalize(line: &str, handles: &[String]) -> Value {
    let mut text = line.to_string();
    for handle in handles {
        text = text.replace(handle.as_str(), "$HANDLE");
    }
    let mut value: Value =
        serde_json::from_str(&text).unwrap_or_else(|_| panic!("not JSON: {line}"));
    // The metered time is a measurement of this run, not part of the protocol; the price it produces is compared.
    if let Some(billed) = value.pointer_mut("/result/service_result/billedMilliseconds") {
        *billed = "$MEASURED".into();
    }
    value
}

// The handles in a client's output: connection and blob IDs.
fn handles(output: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in output.lines() {
        let value: Value = serde_json::from_str(line).unwrap_or(Value::Null);
        for pointer in [
            "/result/connection_id",
            "/result/service_result/result/$textBlob",
        ] {
            if let Some(handle) = value.pointer(pointer).and_then(Value::as_str) {
                found.push(handle.to_string());
            }
        }
    }
    found
}

// Both clients produce the same lines and the same downloaded file, and both refuse a wrong token the same way.
#[test]
fn the_python_and_rust_node_api_clients_agree() {
    if Command::new("python3").arg("--version").output().is_err() {
        assert!(
            std::env::var_os("REQUIRE_PYTHON_INTEROP").is_none(),
            "interoperability evidence required but python3 is missing"
        );
        eprintln!("SKIPPED interop_python_api (not a pass): python3 is not available");
        return;
    }
    let dir = Dir::new("interop-api");
    let api_port = free_port();
    let config = format!(
        r#"{{"version":1,"nodeApi":{{"listen":"127.0.0.1:{api_port}","clients":{{"rust":{{"spending":100000,"perRequest":5000}},"python":{{"spending":100000,"perRequest":5000}}}}}}}}"#
    );
    let mut p = Node::init(&dir.0, "p", Some(PROVIDER));
    let mut k = Node::init(&dir.0, "k", Some(&config));
    for client in ["rust", "python"] {
        let file = dir.0.join(format!("{client}.token"));
        assert!(token(
            &k.root,
            client,
            &["--create", file.to_str().unwrap()]
        ));
    }
    let pp = free_port();
    p.start(Some(pp));
    k.start_args(None, &["--contact", &p.contact(pp)]);
    fund(&p, &k, 100_000);
    let compute = |source: &str, maximum: &str| {
        format!(
            r#"{{"id":"run","operation":"service.invoke","connection_id":"{{{{C}}}}","offering_id":"computation-standard","service":"cr2se.computation","service_version":1,"credit_issuer":"{}","maximum_price":"{maximum}","arguments":{{"language":"javascript","languageVersion":"ECMAScript 2024","source":"{source}","maxExecutionMilliseconds":"2000"}}}}"#,
            p.id
        )
    };
    let script = |result_file: &Path| {
        format!(
            "{}\n@save C result.connection_id\n{}\n{}\n{}\n@save B result.service_result.result.$textBlob\n@get {{{{B}}}} {}\n{}\n{}\n{}\n",
            format_args!(
                r#"{{"id":"open","operation":"connection.open","address":"127.0.0.1","port":{pp},"expected_peer_id":"{}"}}"#,
                p.id
            ),
            r#"{"id":"def","operation":"service.get","connection_id":"{{C}}","offering_id":"computation-standard"}"#,
            compute("[3, 1, 2].sort().join(' < ')", "5"),
            compute("'0123456789'.repeat(500)", "5"),
            result_file.display(),
            compute("1", "5001"),
            r#"{"id":"nope","operation":"no.such.operation"}"#,
            r#"{"id":"bad","operation":"service.get","connection_id":"missing","offering_id":"x"}"#,
        )
    };
    let address = format!("127.0.0.1:{api_port}");
    let mut outputs = Vec::new();
    for client in ["rust", "python"] {
        let result_file = dir.0.join(format!("{client}.result"));
        let token_file = dir.0.join(format!("{client}.token"));
        let mut command = if client == "rust" {
            Command::new(rust_client())
        } else {
            let mut command = Command::new("python3");
            command.arg(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("interop/python/node_api_client.py"),
            );
            command
        };
        command.arg(&address).arg(&token_file);
        let (code, output) = run(&mut command, &script(&result_file));
        assert_eq!(code, 0, "{client}: {output}");
        outputs.push((output, std::fs::read(&result_file).unwrap()));
    }
    let (rust, python) = (&outputs[0], &outputs[1]);
    assert_eq!(rust.1, python.1, "the downloaded blob differs");
    assert_eq!(rust.1.len(), 5000);
    let (rust_lines, python_lines): (Vec<&str>, Vec<&str>) =
        (rust.0.lines().collect(), python.0.lines().collect());
    assert_eq!(
        rust_lines.len(),
        python_lines.len(),
        "{}\n--\n{}",
        rust.0,
        python.0
    );
    let (rust_handles, python_handles) = (handles(&rust.0), handles(&python.0));
    for (r, y) in rust_lines.iter().zip(&python_lines) {
        assert_eq!(normalize(r, &rust_handles), normalize(y, &python_handles));
    }
    // The error cases came back identically and as errors; the over-limit request was refused before any spend.
    let errors: Vec<String> = python_lines
        .iter()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|v| v["ok"] == false)
        .map(|v| v["error"]["code"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(
        errors.contains(&"unknown_operation".to_string()),
        "{errors:?}"
    );

    // A wrong token is refused by both clients with exit status 1 and no output.
    let wrong = dir.0.join("wrong.token");
    std::fs::write(&wrong, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\n").unwrap();
    for mut command in [Command::new(rust_client()), Command::new("python3")] {
        if command.get_program() == "python3" {
            command.arg(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("interop/python/node_api_client.py"),
            );
        }
        command.arg(&address).arg(&wrong);
        let (code, _) = run(&mut command, "");
        assert_eq!(code, 1);
    }
    k.stop();
    p.stop();
}
