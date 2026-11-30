//! A multi-gigabyte share downloaded from two hosts across a crash of the downloader (large shares step 22).
//!
//! Ignored by default because it moves gigabytes; run it with
//! `TMPDIR=/path/on/a/disk cargo test --locked --release --test files_large -- --ignored --nocapture`.
//! `TALKSPHERE_FILES_LARGE_BYTES` sets the file size (default 2 GiB). The source is a sparse file with a few written regions,
//! so it costs no disk; the downloader's copy does, and the downloader refuses to start without enough free space. Two hosts
//! serve the same version 2 share in place. The downloader is killed while downloading from both, restarted, finishes from
//! the second host alone, and extracts a file that must equal the source byte for byte.
#![cfg(target_os = "linux")]
mod support;
use std::{
    io::{Read, Seek, SeekFrom, Write},
    process::Command,
    time::{Duration, Instant},
};
use support::{BIN, Dir, Node, free_port, fund, number, text};

const HOST: &str = r#"{"version":1,"files":{}}"#;
const CLIENT: &str = r#"{"version":1}"#;
/// Default file size: 2 GiB.
const DEFAULT_BYTES: u64 = 2 << 30;

// Write a sparse source file of `bytes` bytes with a distinct 1 MiB region every 256 MiB and at the end.
fn sparse_source(path: &std::path::Path, bytes: u64) {
    let mut file = std::fs::File::create(path).unwrap();
    file.set_len(bytes).unwrap();
    let mut offset = 0;
    while offset < bytes {
        let block: Vec<u8> = (0..1_048_576u32)
            .map(|i| (i as u64 ^ offset) as u8 | 1)
            .collect();
        let length = block.len().min((bytes - offset) as usize);
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(&block[..length]).unwrap();
        offset += 256 << 20;
    }
}

// Whether two files have the same bytes, compared in 4 MiB blocks.
fn same_bytes(a: &std::path::Path, b: &std::path::Path) -> bool {
    let (mut x, mut y) = (
        std::fs::File::open(a).unwrap(),
        std::fs::File::open(b).unwrap(),
    );
    let (mut p, mut q) = (vec![0u8; 4 << 20], vec![0u8; 4 << 20]);
    loop {
        let n = x.read(&mut p).unwrap();
        let mut m = 0;
        while m < n {
            let read = y.read(&mut q[m..n]).unwrap();
            if read == 0 {
                return false;
            }
            m += read;
        }
        if n == 0 {
            return y.read(&mut q[..1]).unwrap() == 0;
        }
        if p[..n] != q[..n] {
            return false;
        }
    }
}

// Poll until `check` holds or fail after `limit`.
fn eventually(message: &str, limit: Duration, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !check() {
        assert!(Instant::now() < deadline, "{message}");
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[test]
#[ignore = "moves gigabytes; run explicitly with --ignored"]
fn a_large_share_survives_a_downloader_crash_and_a_change_of_host() {
    let bytes: u64 = std::env::var("TALKSPHERE_FILES_LARGE_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_BYTES);
    let dir = Dir::new("files-large");
    let source = dir.0.join("large.bin");
    sparse_source(&source, bytes);
    let mut a = Node::init(&dir.0, "a", Some(HOST));
    let mut b = Node::init(&dir.0, "b", Some(HOST));
    let mut k = Node::init(&dir.0, "k", Some(CLIENT));
    let (pa, pb) = (free_port(), free_port());
    // TALKSPHERE_FILES_LARGE_LOG sets the nodes' log filter and TALKSPHERE_FILES_LARGE_KEEP a directory that receives their
    // logs before the result is asserted.
    let filter = std::env::var("TALKSPHERE_FILES_LARGE_LOG").ok();
    a.start_with(Some(pa), filter.as_deref());
    b.start_with(Some(pb), filter.as_deref());
    let contacts = [a.contact(pa), b.contact(pb)];
    k.start_args(
        None,
        &["--contact", &contacts[0], "--contact", &contacts[1]],
    );
    fund(&a, &k, 100_000);
    fund(&b, &k, 100_000);
    eventually(
        "the client never connected",
        Duration::from_secs(20),
        || number(&k.ctl(&["status"]).unwrap(), "connections") == 2,
    );
    let started = Instant::now();
    let shared = a
        .ctl(&["files-share", "--path", source.to_str().unwrap()])
        .unwrap();
    let share = text(&shared, "share");
    assert_eq!(
        b.ctl(&["files-share", "--path", source.to_str().unwrap()])
            .unwrap()["share"],
        share.as_str()
    );
    assert_eq!(
        (&shared["manifestVersion"], &shared["inPlace"]),
        (&2.into(), &true.into())
    );
    eprintln!(
        "files_large: shared {bytes} bytes on two hosts in {:.1}s",
        started.elapsed().as_secs_f64()
    );

    // Download from both hosts in a separate node-ctl process and crash the downloader part way.
    let via = format!("{},{}", a.id, b.id);
    let mut first = Command::new(BIN)
        .args([
            "node-ctl",
            "--node-root",
            k.root.to_str().unwrap(),
            "files-download",
            "--share",
            &share,
        ])
        .args(["--via", &via, "--max-spend", "100000"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let total = bytes.div_ceil(16_384);
    // Crash after a quarter of the pieces, or 256 MiB for a large share.
    let crash_at = (total / 4).min(16_384);
    eventually(
        "the download never progressed",
        Duration::from_secs(1800),
        || {
            let state = k.ctl(&["files"]).unwrap();
            let download = &state["downloads"][0];
            download["active"] == true && number(download, "storedPieces") >= crash_at
        },
    );
    let progressed = number(&k.ctl(&["files"]).unwrap()["downloads"][0], "storedPieces");
    let first_leg = started.elapsed().as_secs_f64();
    eprintln!(
        "files_large: {progressed} of {total} pieces from two hosts in {first_leg:.1}s ({:.2} MiB/s) before the crash",
        (progressed * 16_384) as f64 / first_leg / 1_048_576.0
    );
    k.crash();
    let _ = first.wait();

    // Restart and finish from host B alone; only the missing pieces are fetched.
    k.start_full_args(None, filter.as_deref(), &["--contact", &contacts[1]]);
    eventually(
        "the client never reconnected",
        Duration::from_secs(20),
        || number(&k.ctl(&["status"]).unwrap(), "connections") >= 1,
    );
    let resumed = number(&k.ctl(&["files"]).unwrap()["downloads"][0], "storedPieces");
    assert!(
        resumed >= progressed.saturating_sub(256),
        "{resumed} < {progressed}"
    );
    let out = dir.0.join("out");
    let started = Instant::now();
    let done = k
        .ctl(&[
            "files-download",
            "--share",
            &share,
            "--via",
            &b.id,
            "--max-spend",
            "100000",
            "--output",
            out.to_str().unwrap(),
        ])
        .unwrap();
    let elapsed = started.elapsed().as_secs_f64();
    if let Ok(keep) = std::env::var("TALKSPHERE_FILES_LARGE_KEEP") {
        for node in [&k, &a, &b] {
            let name = node.root.file_name().unwrap().to_string_lossy().to_string();
            let _ = std::fs::copy(
                node.log_path(),
                std::path::Path::new(&keep).join(format!("{name}.log")),
            );
        }
    }
    assert_eq!(done["complete"], true, "{done}");
    assert_eq!(number(&done, "storedPieces"), total - resumed, "{done}");
    eprintln!(
        "files_large: resumed {} pieces from one host in {elapsed:.1}s ({:.2} MiB/s)",
        total - resumed,
        ((total - resumed) * 16_384) as f64 / elapsed / 1_048_576.0
    );
    assert!(
        same_bytes(&source, &out.join("large.bin")),
        "the extracted file differs from the source"
    );
    for node in [&mut k, &mut a, &mut b] {
        node.stop();
    }
}
