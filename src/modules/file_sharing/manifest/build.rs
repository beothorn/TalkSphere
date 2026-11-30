//! Building a manifest from a local file or directory tree without following symbolic links (CR2SE section 6).
//!
//! Callers: the host import and `node-ctl files-share`. The root is opened without following a link, every directory and file
//! under it is reached through the descriptor of its parent with `O_NOFOLLOW`, and symbolic links and special files are
//! skipped, never followed. Each regular file is read once to compute its piece and file hashes; if its size or modification
//! metadata changes while it is read the build fails, so a manifest never describes bytes that cannot be served. Names that
//! are not valid canonical components are refused, not renamed. The tree can reopen any file safely for a later copy.
use super::{FilePath, FileRecord, Limits, Manifest, PieceSize, path};
use crate::modules::{
    cryptography::primitives::hash::{self, Sha256State},
    file_sharing::error::Error,
};
use rustix::fs::{self, AtFlags, CWD, Dir, FileType, Mode, OFlags};
use std::{
    ffi::OsStr,
    fs::File,
    io::Read,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
};

/// Deepest directory nesting walked.
pub const MAXIMUM_DEPTH: usize = 32;

// Where the share's files come from: one file, or the files under a directory.
enum Root {
    File(File),
    Directory(File),
}

/// The opened source of a built share. It reopens files through the retained root descriptor.
pub struct Tree {
    root: Root,
}

/// A manifest built from a local source.
pub struct Built {
    /// The canonical manifest.
    pub manifest: Manifest,
    /// The source its files can be read from again.
    pub tree: Tree,
    /// The identity of each file while it was hashed, in manifest order, so a host serving the files in place can tell
    /// that they are still the bytes the manifest describes.
    pub stamps: Vec<Stamp>,
    /// For a version 2 manifest, each file's piece hashes in manifest order, from which the host builds the piece trees it
    /// serves proofs from; empty for version 1, whose manifest lists them.
    pub piece_hashes: Vec<Vec<[u8; 32]>>,
}

/// What identifies a file's exact content without reading it: device, inode, size and change times.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stamp {
    /// Device of the file system.
    pub device: u64,
    /// Inode within it.
    pub inode: u64,
    /// Length in bytes.
    pub size: u64,
    /// Modification time, seconds and nanoseconds.
    pub modified: (i64, i64),
    /// Status change time, seconds and nanoseconds.
    pub changed: (i64, i64),
}

impl Stamp {
    /// The stamp of an open file.
    /// # Errors
    /// `Storage` when its metadata cannot be read.
    pub fn of(file: &File) -> Result<Self, Error> {
        let m = file.metadata().map_err(|_| Error::Storage)?;
        Ok(Self {
            device: m.dev(),
            inode: m.ino(),
            size: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }
}

impl Tree {
    /// Open one file of the manifest again, without following links.
    /// # Errors
    /// `Storage` when it cannot be opened as a regular file.
    pub fn open(&self, path: &FilePath) -> Result<File, Error> {
        tracing::trace!("Reopening a shared file through its root");
        match &self.root {
            Root::File(file) => file
                .try_clone()
                .map_err(|_| Error::Storage)
                .and_then(|mut f| {
                    use std::io::Seek;
                    f.rewind().map_err(|_| Error::Storage)?;
                    Ok(f)
                }),
            Root::Directory(directory) => {
                let (last, parents) = path.components().split_last().ok_or(Error::Invalid)?;
                let mut current = directory.try_clone().map_err(|_| Error::Storage)?;
                for name in parents {
                    current = open_at(&current, name.as_str(), true)?;
                }
                regular(open_at(&current, last.as_str(), false)?)
            }
        }
    }
}

/// Build a manifest of `source` with pieces of `piece` bytes, bounded by `limits`.
/// # Errors
/// `Invalid` for a link or special file as the root, a name that is not a canonical component, a tree without regular files,
/// nesting deeper than [`MAXIMUM_DEPTH`] or a file that changed while it was read; `Limit` for more files or a larger
/// manifest than allowed; `Storage` when something cannot be read.
pub fn build(source: &Path, piece: PieceSize, limits: Limits) -> Result<Built, Error> {
    build_version(source, piece, limits, super::codec::FORMAT_VERSION)
}

/// Like [`build`], producing a manifest of format `version`: [`super::codec::FORMAT_VERSION`] lists piece hashes,
/// [`super::codec::TREE_VERSION`] records one piece root per file and returns the piece hashes beside it.
/// # Errors
/// As for [`build`], and `Invalid` for an unknown version.
pub fn build_version(
    source: &Path,
    piece: PieceSize,
    limits: Limits,
    version: u8,
) -> Result<Built, Error> {
    tracing::trace!("Building a share manifest from local files");
    let tree_version = match version {
        super::codec::FORMAT_VERSION => false,
        super::codec::TREE_VERSION => true,
        _ => return Err(Error::Invalid),
    };
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let opened =
        File::from(fs::openat(CWD, source, flags, Mode::empty()).map_err(|_| Error::Invalid)?);
    let metadata = opened.metadata().map_err(|_| Error::Storage)?;
    let mut budget = Budget {
        limits,
        pieces: 0,
        files: 0,
        tree_version,
    };
    let (root, mut files) = if metadata.is_file() {
        let name = source.file_name().ok_or(Error::Invalid)?;
        let path = FilePath::new(vec![component(name)?])?;
        let record = hash_file(&opened, path, piece, &mut budget)?;
        (Root::File(opened), vec![record])
    } else if metadata.is_dir() {
        let mut files = Vec::new();
        walk(&opened, &mut Vec::new(), piece, &mut budget, &mut files)?;
        (Root::Directory(opened), files)
    } else {
        return Err(Error::Invalid);
    };
    files.sort_by(|a, b| a.0.path.cmp(&b.0.path));
    let (mut files, stamps): (Vec<_>, Vec<_>) = files.into_iter().unzip();
    let mut piece_hashes = Vec::new();
    if tree_version {
        for file in &mut files {
            let hashes = std::mem::take(&mut file.pieces);
            let mut root = super::tree::Root::default();
            hashes.iter().for_each(|h| root.push(h));
            file.root = Some(root.finish());
            piece_hashes.push(hashes);
        }
    }
    let manifest = if tree_version {
        Manifest::new_v2(piece, files)?
    } else {
        Manifest::new(piece, files)?
    };
    if manifest.bytes().len() as u64 > limits.bytes {
        return Err(Error::Limit);
    }
    Ok(Built {
        manifest,
        tree: Tree { root },
        stamps,
        piece_hashes,
    })
}

// The running totals that stop an oversized share before it is fully hashed.
struct Budget {
    limits: Limits,
    pieces: u64,
    files: u32,
    // A version 2 manifest does not grow with pieces, so only files bound it.
    tree_version: bool,
}

impl Budget {
    // Account one more file of `count` pieces; in version 1 each piece adds at least its 32-byte hash to the manifest.
    fn add(&mut self, count: u32) -> Result<(), Error> {
        self.files = self.files.checked_add(1).ok_or(Error::Limit)?;
        self.pieces = self
            .pieces
            .checked_add(u64::from(count))
            .ok_or(Error::Limit)?;
        let listed = if self.tree_version {
            0
        } else {
            self.pieces.saturating_mul(32)
        };
        if self.files > self.limits.files || listed > self.limits.bytes {
            return Err(Error::Limit);
        }
        Ok(())
    }
}

// Collect every regular file below `directory`, skipping links and special files.
fn walk(
    directory: &File,
    prefix: &mut Vec<String>,
    piece: PieceSize,
    budget: &mut Budget,
    files: &mut Vec<(FileRecord, Stamp)>,
) -> Result<(), Error> {
    if prefix.len() >= MAXIMUM_DEPTH {
        return Err(Error::Invalid);
    }
    let mut names = Vec::new();
    for entry in Dir::read_from(directory).map_err(|_| Error::Storage)? {
        let entry = entry.map_err(|_| Error::Storage)?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            names.push(name.to_vec());
        }
        // A directory far beyond the file limit is refused before its names are all collected.
        if names.len() as u64 > u64::from(budget.limits.files) + 1024 {
            return Err(Error::Limit);
        }
    }
    names.sort();
    for name in names {
        let os_name = OsStr::from_bytes(&name);
        let stat = fs::statat(directory, os_name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|_| Error::Storage)?;
        match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => {
                prefix.push(component(os_name)?);
                let child = open_at(directory, os_name, true)?;
                walk(&child, prefix, piece, budget, files)?;
                prefix.pop();
            }
            FileType::RegularFile => {
                let mut components = prefix.clone();
                components.push(component(os_name)?);
                let file = regular(open_at(directory, os_name, false)?)?;
                files.push(hash_file(&file, FilePath::new(components)?, piece, budget)?);
            }
            // Symbolic links and other special files are not part of a share and are never followed.
            _ => tracing::debug!("Skipping an entry that is not a regular file or directory"),
        }
    }
    Ok(())
}

// A canonical component from a local name.
fn component(name: &OsStr) -> Result<String, Error> {
    path::component(name.as_bytes()).map(str::to_string)
}

// Open a child of an opened directory without following a link.
fn open_at(
    directory: &File,
    name: impl rustix::path::Arg,
    is_directory: bool,
) -> Result<File, Error> {
    let mut flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    if is_directory {
        flags |= OFlags::DIRECTORY;
    }
    fs::openat(directory, name, flags, Mode::empty())
        .map(File::from)
        .map_err(|_| Error::Storage)
}

// Require that an opened entry is still a regular file.
fn regular(file: File) -> Result<File, Error> {
    if file.metadata().map_err(|_| Error::Storage)?.is_file() {
        Ok(file)
    } else {
        Err(Error::Storage)
    }
}

// What must not change while a file is read.
fn stamp(file: &File) -> Result<Stamp, Error> {
    Stamp::of(file)
}

// Read one file once, hashing each piece and the whole file, and refuse it if it changed meanwhile.
fn hash_file(
    file: &File,
    path: FilePath,
    piece: PieceSize,
    budget: &mut Budget,
) -> Result<(FileRecord, Stamp), Error> {
    let before = stamp(file)?;
    let size = before.size;
    let count = piece.count(size)?;
    budget.add(count)?;
    let mut reader = file;
    use std::io::Seek;
    reader.rewind().map_err(|_| Error::Storage)?;
    let mut whole = Sha256State::new(usize::try_from(size).map_err(|_| Error::Limit)?);
    let mut pieces = Vec::new();
    let mut buffer = vec![0; piece.bytes() as usize];
    for index in 0..count {
        let (_, length) = piece.bounds(size, index)?;
        let chunk = &mut buffer[..length as usize];
        // A file that shrank cannot fill the piece.
        reader.read_exact(chunk).map_err(|_| Error::Invalid)?;
        whole.update(chunk).map_err(|_| Error::Invalid)?;
        pieces.push(hash::sha256(chunk, chunk.len()).map_err(|_| Error::Invalid)?);
    }
    let mut extra = [0; 1];
    if reader.read(&mut extra).map_err(|_| Error::Storage)? != 0 || stamp(file)? != before {
        return Err(Error::Invalid);
    }
    Ok((
        FileRecord {
            path,
            size,
            pieces,
            root: None,
            hash: whole.finish(),
        },
        before,
    ))
}

#[cfg(test)]
#[path = "build_tests.rs"]
pub(crate) mod tests;
