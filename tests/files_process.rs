//! Public File Sharing over real `serve --node-root` processes: two hosting servers, a Discovery indexer and an
//! outbound-only downloader driven through `node-ctl`. A directory tree is shared, published, located and downloaded from
//! both hosts, interrupted and resumed, extracted safely, refused when corrupted or unknown, and logs hold neither key bytes
//! nor file content.
#![cfg(target_os = "linux")]
mod support;
use std::time::Duration;
use support::{Dir, Node, balance, free_port, fund, number, text};

// One piece per download, so a share of a few pieces still spreads its requests over both hosts.
const HOST: &str = r#"{"version":1,"files":{"info":{"maximumDownloadBytes":16384}}}"#;
const INDEXER: &str = r#"{"version":1,"discovery":{}}"#;
const CLIENT: &str = r#"{"version":1}"#;
// A marker repeated through the shared file, which no log may contain.
const MARKER: &str = "UNMISTAKABLE-SHARED-CONTENT";

// Poll until `check` holds or fail with `message`.
fn eventually(message: &str, mut check: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !check() {
        assert!(std::time::Instant::now() < deadline, "{message}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

// The shared tree: a nested file of three pieces, a small file and an empty one.
fn tree(dir: &Dir) -> (String, Vec<u8>) {
    let root = dir.0.join("share");
    std::fs::create_dir_all(root.join("docs")).unwrap();
    let big: Vec<u8> = MARKER.bytes().cycle().take(40_000).collect();
    std::fs::write(root.join("docs").join("big.txt"), &big).unwrap();
    std::fs::write(root.join("small.txt"), b"small file").unwrap();
    std::fs::write(root.join("empty"), b"").unwrap();
    (root.to_str().unwrap().to_string(), big)
}

// Two hosts share the same tree and publish their addresses and share records at an indexer; the client, configured with the
// indexer only, locates both, downloads in two interrupted steps from both hosts under bounds, and extracts the exact tree.
#[test]
fn a_share_is_located_downloaded_from_two_hosts_and_extracted() {
    let dir = Dir::new("files-journey");
    let (path, big) = tree(&dir);
    let mut ix = Node::init(&dir.0, "ix", Some(INDEXER));
    let mut a = Node::init(&dir.0, "a", Some(HOST));
    let mut b = Node::init(&dir.0, "b", Some(HOST));
    let mut k = Node::init(&dir.0, "k", Some(CLIENT));
    let (pix, pa, pb) = (free_port(), free_port(), free_port());
    ix.start_with(Some(pix), Some("trace"));
    a.start_full_args(Some(pa), Some("trace"), &["--contact", &ix.contact(pix)]);
    b.start_full_args(Some(pb), Some("trace"), &["--contact", &ix.contact(pix)]);
    k.start_full_args(None, Some("trace"), &["--contact", &ix.contact(pix)]);
    fund(&ix, &a, 100);
    fund(&ix, &b, 100);
    fund(&ix, &k, 100);
    fund(&a, &k, 1000);
    fund(&b, &k, 1000);
    eventually("the nodes never connected", || {
        number(&ix.ctl(&["status"]).unwrap(), "connections") == 3
    });
    let shared = a.ctl(&["files-share", "--path", &path]).unwrap();
    assert_eq!(
        (&shared["inPlace"], &shared["manifestVersion"]),
        (&true.into(), &2.into()),
        "{shared}"
    );
    let share = text(&shared, "share");
    assert_eq!(
        b.ctl(&["files-share", "--path", &path]).unwrap()["share"],
        share.as_str()
    );
    assert_eq!(shared["files"].as_array().unwrap().len(), 3);
    for host in [&a, &b] {
        host.ctl(&["discovery-publish", "--via", &ix.id, "--max-spend", "10"])
            .unwrap();
        let published = host
            .ctl(&[
                "files-publish",
                "--share",
                &share,
                "--via",
                &ix.id,
                "--max-spend",
                "10",
            ])
            .unwrap();
        assert!(published["hosts"][0]["error"].is_null(), "{published}");
    }
    // A catalog of host A lists the signed record of the share.
    let listed = k
        .ctl(&["files-catalog", "--via", &a.contact(pa), "--max-spend", "5"])
        .unwrap();
    assert_eq!(listed["shares"][0]["share"], share.as_str(), "{listed}");

    // The first run pays for the lookups (3), the manifest and one piece (one credit per MiB, at least one per request),
    // then stops at its bound.
    let ixc = ix.id.clone();
    let first = k
        .ctl(&[
            "files-download",
            "--share",
            &share,
            "--locate",
            "--indexers",
            &ixc,
            "--max-spend",
            "5",
        ])
        .unwrap();
    assert_eq!(first["complete"], false, "{first}");
    assert_eq!(number(&first, "storedPieces"), 1, "{first}");
    assert!(number(&first, "spent") <= 5);
    assert_eq!(first["hosts"].as_array().unwrap().len(), 2);
    // Progress is visible without contacting anyone: pieces and bytes stored of the total, and no download running now.
    let state = k.ctl(&["files"]).unwrap();
    let download = &state["downloads"][0];
    assert_eq!(number(download, "missingPieces"), 3, "{state}");
    assert_eq!(
        (
            number(download, "storedPieces"),
            number(download, "totalPieces")
        ),
        (1, 4),
        "{state}"
    );
    assert_eq!(number(download, "totalBytes"), 40_000 + 10, "{state}");
    assert!(
        number(download, "storedBytes") > 0 && download["active"] == false,
        "{state}"
    );

    // The resumed run takes the remaining pieces from both hosts and extracts the verified tree.
    let out = dir.0.join("extracted");
    let done = k
        .ctl(&[
            "files-download",
            "--share",
            &share,
            "--locate",
            "--indexers",
            &ixc,
            "--max-spend",
            "400",
            "--output",
            out.to_str().unwrap(),
        ])
        .unwrap();
    assert_eq!(done["complete"], true, "{done}");
    assert_eq!(number(&done, "storedPieces"), 3, "{done}");
    assert!(
        done["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| number(h, "spent") > 0),
        "{done}"
    );
    assert_eq!(
        std::fs::read(out.join("docs").join("big.txt")).unwrap(),
        big
    );
    assert_eq!(std::fs::read(out.join("small.txt")).unwrap(), b"small file");
    assert_eq!(std::fs::read(out.join("empty")).unwrap(), b"");
    // An existing output directory is refused and nothing there is touched.
    std::fs::write(out.join("small.txt"), b"mine").unwrap();
    assert!(
        k.ctl(&[
            "files-download",
            "--share",
            &share,
            "--via",
            &a.contact(pa),
            "--max-spend",
            "5",
            "--output",
            out.to_str().unwrap()
        ])
        .is_err()
    );
    assert_eq!(std::fs::read(out.join("small.txt")).unwrap(), b"mine");

    // Withdrawal announces the negative record, and the host refuses the share afterwards without charge.
    let withdrawn = a
        .ctl(&[
            "files-withdraw",
            "--share",
            &share,
            "--via",
            &ix.id,
            "--max-spend",
            "10",
        ])
        .unwrap();
    assert_eq!(withdrawn["removed"], true, "{withdrawn}");
    let before = number(&balance(&k, &a), "owned");
    let refused = k
        .ctl(&[
            "files-manifest",
            "--share",
            &share,
            "--via",
            &a.contact(pa),
            "--max-spend",
            "50",
        ])
        .unwrap_err();
    assert!(refused.contains("does not host"), "{refused}");
    assert_eq!(number(&balance(&k, &a), "owned"), before);

    let mut secrets: Vec<Vec<u8>> = Vec::new();
    for node in [&ix, &a, &b, &k] {
        for entry in std::fs::read_dir(node.root.join("identity")).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            if bytes.len() >= 32 {
                secrets.push(bytes[..32].to_vec());
            }
        }
    }
    let paths = [ix.log_path(), a.log_path(), b.log_path(), k.log_path()];
    for node in [&mut k, &mut a, &mut b, &mut ix] {
        node.stop();
    }
    for path in paths {
        let log = std::fs::read(&path).unwrap();
        assert!(log.len() > 10_000, "no trace output");
        let text = String::from_utf8_lossy(&log);
        assert!(!text.contains(MARKER), "a log held file content");
        for secret in &secrets {
            assert!(
                !log.windows(secret.len()).any(|w| w == secret.as_slice()),
                "a log held key bytes"
            );
        }
    }
}

// A host whose stored copy was damaged refuses rather than serving wrong bytes and charges nothing for them; an unknown
// share is refused without charge; and a restarted host still serves what it imported.
#[test]
fn damaged_and_unknown_shares_cost_nothing_and_hosting_survives_restart() {
    let dir = Dir::new("files-damage");
    let (path, _) = tree(&dir);
    let mut a = Node::init(&dir.0, "a", Some(HOST));
    let mut k = Node::init(&dir.0, "k", Some(CLIENT));
    let pa = free_port();
    a.start(Some(pa));
    k.start_args(None, &["--contact", &a.contact(pa)]);
    fund(&a, &k, 1000);
    eventually("the client never connected", || {
        number(&a.ctl(&["status"]).unwrap(), "connections") == 1
    });
    // A stored copy, so the test can damage the host's own bytes, of a version 1 share: the downloader asks version 2
    // first, gets an uncharged share_unavailable, and continues with version 1.
    let shared = a
        .ctl(&[
            "files-share",
            "--path",
            &path,
            "--copy",
            "--manifest-version",
            "1",
        ])
        .unwrap();
    assert_eq!(
        (&shared["inPlace"], &shared["manifestVersion"]),
        (&false.into(), &1.into()),
        "{shared}"
    );
    let share = text(&shared, "share");
    let unknown = "00".repeat(32);
    let refused = k
        .ctl(&[
            "files-manifest",
            "--share",
            &unknown,
            "--via",
            &a.id,
            "--max-spend",
            "50",
        ])
        .unwrap_err();
    assert!(refused.contains("does not host"), "{refused}");
    assert_eq!(number(&balance(&k, &a), "owned"), 1000);

    // Restart: the share is still hosted.
    a.stop();
    a.start(Some(pa));
    eventually("the client never reconnected", || {
        number(&a.ctl(&["status"]).unwrap(), "connections") == 1
    });
    let fetched = k
        .ctl(&[
            "files-manifest",
            "--share",
            &share,
            "--via",
            &a.id,
            "--max-spend",
            "50",
        ])
        .unwrap();
    let price = number(&fetched, "price");
    // Damage every stored piece of the first file: the host refuses and only the manifest was ever paid.
    let stored = a
        .root
        .join("files")
        .join("shares")
        .join(&share)
        .join("file-0");
    std::fs::write(
        &stored,
        vec![0u8; std::fs::metadata(&stored).unwrap().len() as usize],
    )
    .unwrap();
    let report = k
        .ctl(&[
            "files-download",
            "--share",
            &share,
            "--via",
            &a.id,
            "--max-spend",
            "500",
        ])
        .unwrap();
    assert_eq!(report["complete"], false, "{report}");
    assert_eq!(report["hosts"][0]["dropped"], "refused", "{report}");
    assert_eq!(number(&balance(&k, &a), "owned"), 1000 - price);
    for node in [&mut k, &mut a] {
        node.stop();
    }
}
