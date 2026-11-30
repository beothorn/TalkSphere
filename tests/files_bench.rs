//! Throughput benchmark of Public File Sharing between two real `serve --node-root` processes.
//!
//! Ignored by default; run it with
//! `cargo test --locked --release --test files_bench -- --ignored --nocapture`. `TALKSPHERE_FILES_BENCH_BYTES` sets the
//! shared file size (default 15 MiB). The host prices every download at the one-credit minimum so the client's credit
//! grant, not the price, bounds the run. The test prints pieces and MiB per second; it asserts only that the download
//! completes and that the extracted bytes match, never a speed.
#![cfg(target_os = "linux")]
mod support;
use std::time::{Duration, Instant};
use support::{Dir, Node, free_port, fund, number};

const HOST: &str = r#"{"version":1,"files":{"pricing":{"model":"cr2se.public-file-sharing.v1","minimumPrice":1,
"manifestByteFactor":{"numerator":1,"denominator":1048576},"downloadByteFactor":{"numerator":1,"denominator":1048576},
"catalogPrice":1}}}"#;
const CLIENT: &str = r#"{"version":1}"#;
/// Default shared file size: as large as the current manifest bound allows.
const DEFAULT_BYTES: u64 = 15 * 1024 * 1024;
/// Piece size of shares built by this node.
const PIECE_BYTES: u64 = 16_384;

// One host shares a file of the configured size; one client downloads it in a single run and extracts it.
#[test]
#[ignore = "benchmark; run explicitly with --ignored"]
fn download_throughput_between_two_processes() {
    let bytes: u64 = std::env::var("TALKSPHERE_FILES_BENCH_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_BYTES);
    let pieces = bytes.div_ceil(PIECE_BYTES);
    let dir = Dir::new("files-bench");
    let source = dir.0.join("big.bin");
    let file = std::fs::File::create(&source).unwrap();
    file.set_len(bytes).unwrap();
    drop(file);
    // TALKSPHERE_FILES_BENCH_REQUEST_BYTES narrows the host's download bound, for many smaller requests.
    let host_config = match std::env::var("TALKSPHERE_FILES_BENCH_REQUEST_BYTES") {
        Ok(bytes) => HOST.replace(
            r#""files":{"#,
            &format!(r#""files":{{"info":{{"maximumDownloadBytes":{bytes}}},"#),
        ),
        Err(_) => HOST.to_string(),
    };
    let mut host = Node::init(&dir.0, "host", Some(&host_config));
    let mut client = Node::init(&dir.0, "client", Some(CLIENT));
    let port = free_port();
    // TALKSPHERE_FILES_BENCH_LOG sets both nodes' log filter, for profiling a run.
    let filter = std::env::var("TALKSPHERE_FILES_BENCH_LOG").ok();
    host.start_with(Some(port), filter.as_deref());
    client.start_full_args(None, filter.as_deref(), &["--contact", &host.contact(port)]);
    fund(&host, &client, pieces + 100);
    let deadline = Instant::now() + Duration::from_secs(20);
    while number(&host.ctl(&["status"]).unwrap(), "connections") != 1 {
        assert!(Instant::now() < deadline, "the nodes never connected");
        std::thread::sleep(Duration::from_millis(100));
    }
    let shared_at = Instant::now();
    let shared = host
        .ctl(&["files-share", "--path", source.to_str().unwrap()])
        .unwrap();
    let share = shared["share"].as_str().unwrap().to_string();
    let sharing = shared_at.elapsed();
    let out = dir.0.join("out");
    let started = Instant::now();
    let done = client
        .ctl(&[
            "files-download",
            "--share",
            &share,
            "--via",
            &host.id,
            "--max-spend",
            &(pieces + 100).to_string(),
            "--output",
            out.to_str().unwrap(),
        ])
        .unwrap();
    let elapsed = started.elapsed().as_secs_f64();
    // TALKSPHERE_FILES_BENCH_KEEP names a directory that receives both logs before anything is asserted.
    if let Ok(keep) = std::env::var("TALKSPHERE_FILES_BENCH_KEEP") {
        for node in [&host, &client] {
            let name = node.log_path().file_name().unwrap().to_owned();
            let target = std::path::Path::new(&keep).join(format!(
                "{}-{}",
                node.root.file_name().unwrap().to_string_lossy(),
                name.to_string_lossy()
            ));
            let _ = std::fs::copy(node.log_path(), target);
        }
    }

    assert_eq!(done["complete"], true, "{done}");
    assert_eq!(number(&done, "storedPieces"), pieces, "{done}");
    let extracted = std::fs::metadata(out.join("big.bin")).unwrap().len();
    assert_eq!(extracted, bytes);
    eprintln!(
        "files_bench: {bytes} bytes, {pieces} pieces; shared in {:.2}s; downloaded in {elapsed:.2}s: {:.1} pieces/s, {:.2} MiB/s",
        sharing.as_secs_f64(),
        pieces as f64 / elapsed,
        bytes as f64 / elapsed / 1_048_576.0
    );
    host.stop();
    client.stop();
}
