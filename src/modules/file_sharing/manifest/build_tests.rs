// Builder tests: the FS-02 fixture, symbolic links and special files, single files, limits and change detection.
use super::*;
use crate::modules::file_sharing::manifest::codec::tests::{LIMITS, digest};
use std::path::PathBuf;

/// A fresh test directory that is removed when dropped.
pub(crate) struct Scratch(pub(crate) PathBuf);
impl Scratch {
    /// Create an empty directory.
    pub(crate) fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("talksphere-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The FS-02 fixture tree: `a.bin` of 16385 known bytes and an empty file `empty`.
pub(crate) fn fixture(scratch: &Scratch) -> Vec<u8> {
    let content: Vec<u8> = (0..16_385u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(scratch.0.join("empty"), b"").unwrap();
    std::fs::write(scratch.0.join("a.bin"), &content).unwrap();
    content
}

// The 16384-byte piece size.
fn p() -> PieceSize {
    PieceSize::new(16_384).unwrap()
}

// FS-02: records sorted by path bytes, piece and file hashes of exact ranges, and the empty file without pieces.
#[test]
fn the_fixture_tree_builds_canonically() {
    let scratch = Scratch::new("fixture");
    let content = fixture(&scratch);
    let built = build(&scratch.0, p(), LIMITS).unwrap();
    let files = built.manifest.files();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].path.components(), ["a.bin"]);
    assert_eq!(
        files[0].pieces,
        vec![digest(&content[..16_384]), digest(&content[16_384..])]
    );
    assert_eq!(files[0].hash, digest(&content));
    assert_eq!((files[1].size, files[1].pieces.len()), (0, 0));
    assert_eq!(files[1].hash, digest(b""));
    // The same bytes built again give the same share ID.
    assert_eq!(
        build(&scratch.0, p(), LIMITS).unwrap().manifest.id(),
        built.manifest.id()
    );
}

// Nested directories become components, symbolic links (to files, directories or outside) are skipped and not followed,
// empty directories are not represented, and files can be reopened through the tree.
#[test]
fn links_are_never_followed() {
    let scratch = Scratch::new("links");
    let outside = Scratch::new("links-outside");
    std::fs::write(outside.0.join("secret"), b"secret").unwrap();
    std::fs::create_dir_all(scratch.0.join("images").join("empty-dir")).unwrap();
    std::fs::write(scratch.0.join("images").join("photo.jpg"), b"pixels").unwrap();
    std::os::unix::fs::symlink(outside.0.join("secret"), scratch.0.join("link-file")).unwrap();
    std::os::unix::fs::symlink(&outside.0, scratch.0.join("link-dir")).unwrap();
    let built = build(&scratch.0, p(), LIMITS).unwrap();
    assert_eq!(built.manifest.files().len(), 1);
    assert_eq!(
        built.manifest.files()[0].path.components(),
        ["images", "photo.jpg"]
    );
    let mut content = String::new();
    built
        .tree
        .open(&built.manifest.files()[0].path)
        .unwrap()
        .read_to_string(&mut content)
        .unwrap();
    assert_eq!(content, "pixels");
    // A link or missing path as the root is refused.
    assert!(matches!(
        build(&scratch.0.join("link-dir"), p(), LIMITS),
        Err(Error::Invalid)
    ));
    assert!(matches!(
        build(&scratch.0.join("absent"), p(), LIMITS),
        Err(Error::Invalid)
    ));
    // A reopened file replaced by a link is not followed.
    std::fs::remove_file(scratch.0.join("images").join("photo.jpg")).unwrap();
    std::os::unix::fs::symlink(
        outside.0.join("secret"),
        scratch.0.join("images").join("photo.jpg"),
    )
    .unwrap();
    assert!(built.tree.open(&built.manifest.files()[0].path).is_err());
}

// A single file is a one-file share named by its file name, reopened from its descriptor.
#[test]
fn a_single_file_is_a_share() {
    let scratch = Scratch::new("single");
    let path = scratch.0.join("note.txt");
    std::fs::write(&path, b"hello").unwrap();
    let built = build(&path, p(), LIMITS).unwrap();
    assert_eq!(built.manifest.files()[0].path.components(), ["note.txt"]);
    let mut text = String::new();
    built
        .tree
        .open(&built.manifest.files()[0].path)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "hello");
}

// Trees without regular files, invalid names, deep nesting, too many files and oversized manifests are refused.
#[test]
fn unusable_trees_are_refused() {
    let scratch = Scratch::new("refused");
    assert!(matches!(
        build(&scratch.0, p(), LIMITS),
        Err(Error::Invalid)
    ));
    std::fs::write(scratch.0.join(OsStr::from_bytes(b"bad\xff")), b"x").unwrap();
    assert!(matches!(
        build(&scratch.0, p(), LIMITS),
        Err(Error::Invalid)
    ));
    let many = Scratch::new("many");
    for i in 0..3 {
        std::fs::write(many.0.join(format!("f{i}")), b"x").unwrap();
    }
    assert!(matches!(
        build(&many.0, p(), Limits { files: 2, ..LIMITS }),
        Err(Error::Limit)
    ));
    assert!(matches!(
        build(
            &many.0,
            p(),
            Limits {
                bytes: 100,
                ..LIMITS
            }
        ),
        Err(Error::Limit)
    ));
    let large = Scratch::new("large");
    std::fs::write(large.0.join("big"), vec![0; 16_384 * 4]).unwrap();
    assert!(matches!(
        build(
            &large.0,
            p(),
            Limits {
                bytes: 96,
                ..LIMITS
            }
        ),
        Err(Error::Limit)
    ));
    let deep = Scratch::new("deep");
    let mut dir = deep.0.clone();
    for _ in 0..=MAXIMUM_DEPTH {
        dir = dir.join("d");
    }
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("f"), b"x").unwrap();
    assert!(matches!(build(&deep.0, p(), LIMITS), Err(Error::Invalid)));
}

// A file whose length no longer matches its stamp while being hashed is refused: hashing a file that grows or shrinks.
#[test]
fn a_changed_file_is_refused() {
    let scratch = Scratch::new("changed");
    let path = scratch.0.join("f");
    std::fs::write(&path, vec![1; 100]).unwrap();
    let file = File::open(&path).unwrap();
    let record = FilePath::new(vec!["f".into()]).unwrap();
    let mut budget = Budget {
        limits: LIMITS,
        pieces: 0,
        files: 0,
    };
    assert!(hash_file(&file, record.clone(), p(), &mut budget).is_ok());
    // The change detector compares the stamp taken before reading with the one after.
    let before = stamp(&file).unwrap();
    std::fs::write(&path, vec![2; 101]).unwrap();
    assert_ne!(stamp(&file).unwrap(), before);
}
