// Extraction tests (FS-13): exact trees, no overwrite, links never followed, hazardous names refused and nothing partial.
use super::*;
use crate::modules::file_sharing::{
    download::pieces::tests::limits,
    manifest::{Manifest, PieceSize, build::tests::Scratch, codec::tests::file},
    request::Range,
};

// A store holding a complete share of the given files.
fn complete(dir: &Scratch, files: &[(&[&str], &[u8])]) -> (Pieces, ShareId) {
    let manifest = Manifest::new(
        PieceSize::new(16_384).unwrap(),
        files.iter().map(|(p, c)| file(p, c)).collect(),
    )
    .unwrap();
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&manifest).unwrap();
    for (index, (_, content)) in files.iter().enumerate() {
        if !content.is_empty() {
            let count = content.len().div_ceil(16_384) as u32;
            let range = Range {
                file_index: index as u32,
                first_piece: 0,
                piece_count: count,
            };
            store.record(manifest.id(), &range, content, None).unwrap();
        }
    }
    (store, manifest.id())
}

// A tree with nested directories and an empty file is written exactly, and a second extraction refuses to overwrite.
#[test]
fn trees_are_written_exactly_without_overwrite() {
    let (dir, out) = (Scratch::new("x-store"), Scratch::new("x-out"));
    let (store, id) = complete(
        &dir,
        &[
            (&["a", "b", "c.txt"], b"deep"),
            (&["empty"], b""),
            (&["top.txt"], b"top"),
        ],
    );
    assert_eq!(extract(&store, id, &out.0), Ok(vec![0, 1, 2]));
    assert_eq!(std::fs::read(out.0.join("a/b/c.txt")).unwrap(), b"deep");
    assert_eq!(std::fs::read(out.0.join("empty")).unwrap(), b"");
    std::fs::write(out.0.join("a/b/c.txt"), b"mine").unwrap();
    // The verified files were moved into place, so the share left the store and cannot be extracted again.
    assert_eq!(
        extract(&store, id, &out.0),
        Err(Stopped {
            error: Error::NotAvailable,
            written: vec![]
        })
    );
    assert_eq!(std::fs::read(out.0.join("a/b/c.txt")).unwrap(), b"mine");
    // No temporary files remain.
    assert_eq!(std::fs::read_dir(out.0.join("a/b")).unwrap().count(), 1);
}

// Pre-existing links, as a directory or as the final name, are never followed, and a file where a directory is needed
// conflicts: nothing is written outside the destination.
#[test]
fn links_and_obstacles_never_escape() {
    let (dir, out, outside) = (
        Scratch::new("x-links"),
        Scratch::new("x-links-out"),
        Scratch::new("x-outside"),
    );
    let (store, id) = complete(&dir, &[(&["d", "f"], b"data")]);
    std::os::unix::fs::symlink(&outside.0, out.0.join("d")).unwrap();
    assert!(extract(&store, id, &out.0).is_err());
    assert_eq!(std::fs::read_dir(&outside.0).unwrap().count(), 0);
    std::fs::remove_file(out.0.join("d")).unwrap();
    std::fs::create_dir(out.0.join("d")).unwrap();
    std::os::unix::fs::symlink(outside.0.join("target"), out.0.join("d/f")).unwrap();
    assert_eq!(
        extract(&store, id, &out.0).unwrap_err().error,
        Error::Conflict
    );
    assert!(!outside.0.join("target").exists());
    std::fs::remove_dir_all(out.0.join("d")).unwrap();
    std::fs::write(out.0.join("d"), b"file").unwrap();
    assert_eq!(
        extract(&store, id, &out.0).unwrap_err().error,
        Error::Conflict
    );
    // A destination that is a link or missing is refused.
    let link = outside.0.join("link");
    std::os::unix::fs::symlink(&out.0, &link).unwrap();
    assert_eq!(
        extract(&store, id, &link).unwrap_err().error,
        Error::Invalid
    );
    assert_eq!(
        extract(&store, id, &out.0.join("absent"))
            .unwrap_err()
            .error,
        Error::Invalid
    );
}

// Reserved device names, colons and trailing dots or spaces are refused before anything is written, and incomplete or
// unknown shares are not extracted.
#[test]
fn hazardous_and_incomplete_shares_are_refused() {
    for bad in [
        "CON", "nul.txt", "com1", "a:b", "trail.", "trail ", "C:evil",
    ] {
        assert!(hazardous(bad), "{bad}");
    }
    for ok in ["console", "com10", ".hidden", "a b", "conf.d"] {
        assert!(!hazardous(ok), "{ok}");
    }
    let (dir, out) = (Scratch::new("x-hazard"), Scratch::new("x-hazard-out"));
    let (store, id) = complete(&dir, &[(&["aux"], b"x"), (&["ok"], b"y")]);
    assert_eq!(
        extract(&store, id, &out.0).unwrap_err().error,
        Error::Invalid
    );
    assert_eq!(std::fs::read_dir(&out.0).unwrap().count(), 0);
    let dir = Scratch::new("x-partial");
    let manifest =
        Manifest::new(PieceSize::new(16_384).unwrap(), vec![file(&["f"], b"abc")]).unwrap();
    let store = Pieces::open(&dir.0, limits()).unwrap();
    store.begin(&manifest).unwrap();
    assert_eq!(
        extract(&store, manifest.id(), &out.0).unwrap_err().error,
        Error::NotAvailable
    );
    assert_eq!(
        extract(&store, ShareId([1; 32]), &out.0).unwrap_err().error,
        Error::NotAvailable
    );
}

// Two paths that fold to one name conflict instead of overwriting when the destination treats them as equal; on a
// byte-exact destination both are written.
#[test]
fn case_variants_never_overwrite() {
    let (dir, out) = (Scratch::new("x-case"), Scratch::new("x-case-out"));
    let (store, id) = complete(&dir, &[(&["Photo"], b"upper"), (&["photo"], b"lower")]);
    match extract(&store, id, &out.0) {
        Ok(_) => {
            assert_eq!(std::fs::read(out.0.join("Photo")).unwrap(), b"upper");
            assert_eq!(std::fs::read(out.0.join("photo")).unwrap(), b"lower");
        }
        Err(stopped) => assert_eq!(stopped.error, Error::Conflict),
    }
}
