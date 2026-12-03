//! Runs the independent Python codec (`interop/python`) against every published vector and golden fixture.
//!
//! The codec was written from the CR2SE specification alone, so passing here is evidence of interoperability that a Rust
//! round trip cannot give. When `python3` or the `cryptography` package is missing the check prints `SKIPPED` and does not
//! run: a skip is never a pass, so set `REQUIRE_PYTHON_INTEROP=1` (as CI should) to make a missing prerequisite a failure.
#![cfg(target_os = "linux")]
use std::{path::PathBuf, process::Command};

// The Python codec's directory.
fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("interop/python")
}

// Whether `python3` can import the `cryptography` package, and its version line.
fn prerequisites() -> Result<String, String> {
    let output = Command::new("python3")
        .args(["-c", "import sys, cryptography; print(sys.version.split()[0], 'cryptography', cryptography.__version__)"])
        .output()
        .map_err(|error| format!("python3 is not available: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "the cryptography package is not importable: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

// The Python codec reproduces the Transport, Cryptography, Peer Protocol, Discovery, Public Feeds and Public File Sharing
// vectors and every fixture in `fixtures/poc`, or the test is explicitly skipped.
#[test]
fn the_independent_python_codec_reproduces_every_vector_and_fixture() {
    let versions = match prerequisites() {
        Ok(versions) => versions,
        Err(reason) => {
            assert!(
                std::env::var_os("REQUIRE_PYTHON_INTEROP").is_none(),
                "interoperability evidence required but missing: {reason}"
            );
            eprintln!("SKIPPED interop_python (not a pass): {reason}");
            return;
        }
    };
    eprintln!("interop_python ran with Python {versions}");
    let output = Command::new("python3")
        .args(["-m", "unittest", "-v", "test_vectors"])
        .current_dir(directory())
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{report}");
    assert!(report.contains("Ran 11 tests"), "{report}");
}
