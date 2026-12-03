//! Expectations the node keeps for checks of work done through the Node API.
//!
//! Callers: the real ports. A CR2SE check is computed by the requester from evidence it pays for and from what it
//! privately knows the answer should be (CR2SE Node API `service.check`). For a Storage object stored through the API the
//! node keeps the object's bytes, so a later paid byte check at any offset can be judged; without kept bytes a check is
//! inconclusive and nothing is bought. The bytes are the client's own data, stored owner-only under the node root, never
//! in a session blob and never logged. At most `MAXIMUM_KEPT` objects are kept; the oldest is dropped first.
use crate::modules::{
    identity::api::IdentityId,
    messaging::file_io::{hex, write_atomic},
};
use std::path::{Path, PathBuf};

/// Most Storage objects kept for checks.
pub const MAXIMUM_KEPT: usize = 256;

/// The kept expectations of one node.
pub struct Expectations {
    dir: PathBuf,
}

impl Expectations {
    /// Expectations kept in `dir`, created owner-only when absent.
    /// # Errors
    /// A message when the directory cannot be created.
    pub fn open(dir: &Path) -> Result<Self, String> {
        crate::modules::messaging::file_io::create_dir(dir)
            .map_err(|_| "the check expectations cannot be kept".to_string())?;
        Ok(Self {
            dir: dir.to_path_buf(),
        })
    }

    /// Keep the bytes of the Storage object `lease` stored at `provider`, dropping the oldest when full. A failure only
    /// means a later check of it is inconclusive.
    pub fn keep(&self, provider: IdentityId, lease: &[u8; 32], bytes: &[u8]) {
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            let mut files: Vec<_> = entries
                .filter_map(Result::ok)
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect();
            if files.len() >= MAXIMUM_KEPT {
                files.sort();
                for (_, path) in files.iter().take(files.len() + 1 - MAXIMUM_KEPT) {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        if write_atomic(&self.path(provider, lease), bytes).is_err() {
            tracing::warn!(
                "A stored object could not be kept for checks; a check of it will be inconclusive"
            );
        }
    }

    /// The byte at `offset` of the kept object `lease` at `provider`, if it is kept and long enough.
    pub fn byte(&self, provider: IdentityId, lease: &[u8; 32], offset: u64) -> Option<u8> {
        let bytes = std::fs::read(self.path(provider, lease)).ok()?;
        bytes.get(usize::try_from(offset).ok()?).copied()
    }

    // The file of one kept object.
    fn path(&self, provider: IdentityId, lease: &[u8; 32]) -> PathBuf {
        self.dir
            .join(format!("{}-{}", hex(&provider.0), hex(lease)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A kept object answers bytes at every offset and nothing past its end; another provider or lease has none; the
    // oldest object is dropped when the limit is reached.
    #[test]
    fn kept_objects_answer_their_bytes() {
        let dir =
            std::env::temp_dir().join(format!("talksphere-expectations-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let kept = Expectations::open(&dir).unwrap();
        kept.keep(IdentityId([1; 32]), &[2; 32], b"abc");
        assert_eq!(kept.byte(IdentityId([1; 32]), &[2; 32], 2), Some(b'c'));
        assert_eq!(kept.byte(IdentityId([1; 32]), &[2; 32], 3), None);
        assert_eq!(kept.byte(IdentityId([9; 32]), &[2; 32], 0), None);
        for n in 0..MAXIMUM_KEPT {
            // Leases differ in their first bytes; the pause gives each file a later modification time.
            let mut lease = [0; 32];
            lease[..8].copy_from_slice(&(n as u64).to_le_bytes());
            std::thread::sleep(std::time::Duration::from_millis(2));
            kept.keep(IdentityId([3; 32]), &lease, b"x");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), MAXIMUM_KEPT);
        assert_eq!(kept.byte(IdentityId([1; 32]), &[2; 32], 0), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
