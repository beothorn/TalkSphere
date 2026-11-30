//! Writing a verified share into a destination directory without escapes or aliases (CR2SE section 21).
//!
//! Callers: `node-ctl files-extract` and composition. Every path of the manifest is judged first: names that a common
//! platform would reinterpret (reserved device names, a colon, a trailing dot or space) are refused rather than renamed. The
//! destination is held open as a directory; every directory is created and entered beneath it without following links or
//! crossing a mount, and every file is written to a new temporary file, verified against its file hash and then renamed into
//! place without replacing anything. A destination that already holds a name, including one it treats as equal because it
//! folds case or normalizes names, refuses the file. Nothing is executed and no content is interpreted.
use super::pieces::Pieces;
use crate::modules::{
    discovery::codec::ShareId,
    file_sharing::{error::Error, manifest::FilePath, service::client::Manifests},
    messaging::file_io::hex,
};
use rustix::fs::{self, AtFlags, CWD, Mode, OFlags, RenameFlags, ResolveFlags};
use std::{fs::File, io::Write, path::Path};

/// Names some platforms treat as devices, refused with or without an extension.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Why extraction stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// The category.
    pub error: Error,
    /// Files already extracted, by file index.
    pub written: Vec<u32>,
}

/// Whether a name could be reinterpreted by a common filesystem or platform and is therefore refused.
pub fn hazardous(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_lowercase();
    name.contains(':')
        || name.ends_with('.')
        || name.ends_with(' ')
        || RESERVED.contains(&stem.as_str())
}

/// Extract a complete share into the existing directory `destination`, returning the written file indexes.
///
/// A file whose verified bytes are kept on the same file system as the destination is moved into place rather than
/// copied, so a 43 GB file needs no second 43 GB; otherwise it is copied and verified again. A share with a moved file
/// is removed from the store once every file is in place, since its pieces now live in the destination.
/// # Errors
/// `Invalid` for a destination that is not a directory or a hazardous name (before anything is written), `NotAvailable` for
/// missing pieces, `Conflict` when a name already exists or collides, and `Storage` for a link, mount or write failure.
/// Files already written are reported and stay.
pub fn extract(store: &Pieces, share: ShareId, destination: &Path) -> Result<Vec<u32>, Stopped> {
    tracing::trace!("Extracting a verified share");
    let stop = |error, written: &[u32]| Stopped {
        error,
        written: written.to_vec(),
    };
    let manifest = store
        .manifest(share)
        .ok_or_else(|| stop(Error::NotAvailable, &[]))?;
    if manifest
        .files()
        .iter()
        .any(|f| f.path.components().iter().any(|c| hazardous(c)))
    {
        return Err(stop(Error::Invalid, &[]));
    }
    if store.missing_count(share).map_err(|e| stop(e, &[]))? != 0 {
        return Err(stop(Error::NotAvailable, &[]));
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let root = fs::openat(CWD, destination, flags, Mode::empty())
        .map(File::from)
        .map_err(|_| stop(Error::Invalid, &[]))?;
    let mut written = Vec::new();
    let mut moved = false;
    for (index, file) in manifest.files().iter().enumerate() {
        let index = index as u32;
        moved |=
            write_file(store, share, index, &root, &file.path).map_err(|e| stop(e, &written))?;
        written.push(index);
    }
    if moved && store.remove(share).is_err() {
        tracing::warn!(
            "An extracted share could not be removed from the download store; it shows missing pieces"
        );
    }
    Ok(written)
}

// Write one verified file beneath the held destination, by moving the store's verified copy when the file systems allow it
// (returning true) or by copying it.
fn write_file(
    store: &Pieces,
    share: ShareId,
    index: u32,
    root: &File,
    path: &FilePath,
) -> Result<bool, Error> {
    let (name, parents) = path.components().split_last().ok_or(Error::Invalid)?;
    let mut directory = root.try_clone().map_err(|_| Error::Storage)?;
    for parent in parents {
        directory = enter(&directory, parent)?;
    }
    if let Some(moved) = move_file(store, share, index, &directory, name)? {
        return Ok(moved);
    }
    // A random-looking temporary name derived from the share and file; created exclusively, never reused.
    let temporary = format!(".talksphere-{}-{index}.part", hex(&share.0[..8]));
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let output = fs::openat(
        &directory,
        temporary.as_str(),
        flags,
        Mode::RUSR | Mode::WUSR,
    )
    .map(File::from)
    .map_err(|_| Error::Storage)?;
    let result = fill(store, share, index, output).and_then(|()| {
        fs::renameat_with(
            &directory,
            temporary.as_str(),
            &directory,
            name.as_str(),
            RenameFlags::NOREPLACE,
        )
        .map_err(|e| {
            if e == rustix::io::Errno::EXIST {
                Error::Conflict
            } else {
                Error::Storage
            }
        })
    });
    if result.is_err() {
        let _ = fs::unlinkat(&directory, temporary.as_str(), AtFlags::empty());
    }
    result.map(|()| false)
}

// Move the store's copy of a file into place after verifying it completely, without replacing anything. `None` when it
// cannot be moved (another file system, or an empty file with no stored bytes) and must be copied instead.
fn move_file(
    store: &Pieces,
    share: ShareId,
    index: u32,
    directory: &File,
    name: &str,
) -> Result<Option<bool>, Error> {
    let part = store.part_path(share, index);
    if !part.exists() {
        return Ok(None);
    }
    store.assemble(share, index, |_| Ok(()))?;
    match fs::renameat_with(CWD, &part, directory, name, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(Some(true)),
        Err(rustix::io::Errno::XDEV) => Ok(None),
        Err(rustix::io::Errno::EXIST) => Err(Error::Conflict),
        Err(_) => Err(Error::Storage),
    }
}

// Write the verified pieces and sync them.
fn fill(store: &Pieces, share: ShareId, index: u32, mut output: File) -> Result<(), Error> {
    store.assemble(share, index, |chunk| {
        output.write_all(chunk).map_err(|_| Error::Storage)
    })?;
    output.sync_all().map_err(|_| Error::Storage)
}

// Create (when absent) and enter a child directory without following links or crossing a mount point.
fn enter(directory: &File, name: &str) -> Result<File, Error> {
    match fs::mkdirat(directory, name, Mode::RUSR | Mode::WUSR | Mode::XUSR) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => {}
        Err(_) => return Err(Error::Storage),
    }
    fs::openat2(
        directory,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )
    .map(File::from)
    .map_err(|e| {
        if e == rustix::io::Errno::NOTDIR {
            Error::Conflict
        } else {
            Error::Storage
        }
    })
}

#[cfg(test)]
#[path = "extract_tests.rs"]
mod tests;
