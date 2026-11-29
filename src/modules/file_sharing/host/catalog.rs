//! The host's signed share records and catalog pages (CR2SE Public File Sharing section 14).
//!
//! Callers: the host engine for catalog pages and node composition for withdrawal announcements. The host signs one positive
//! Discovery share record per hosted share and reuses it while more than half of its lifetime remains; a replacement always
//! has a greater `(sequence, issuedAt)`, written before it is signed so a restart never repeats a version. Withdrawing a share
//! signs a newer negative record, kept so later positive claims supersede it. Record files are public signed statements.
use crate::modules::{
    discovery::codec::{Body, Claim, Record, ShareId},
    file_sharing::{error::Error, terms::Terms},
    identity::api::IdentityId,
    messaging::{
        file_io::{create_dir, hex, write_atomic},
        ports::Signer,
    },
};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Largest stored record file.
const MAXIMUM_RECORD_BYTES: u64 = 1024;

/// The catalog of one host.
pub struct Catalog {
    directory: PathBuf,
    lifetime_seconds: u64,
    // Serializes choosing and persisting versions.
    writing: Mutex<()>,
}

impl Catalog {
    /// Open (creating when absent) the catalog in `directory`; new records live `lifetime_seconds`, at most the offering's
    /// `maximumCatalogRecordLifetimeSeconds`.
    /// # Errors
    /// `Invalid` for a zero lifetime or one above the offering's; `Storage` when the directory is unusable.
    pub fn open(directory: &Path, lifetime_seconds: u64, terms: &Terms) -> Result<Self, Error> {
        tracing::trace!("Opening the share record catalog");
        if lifetime_seconds == 0 || lifetime_seconds > terms.maximum_catalog_record_lifetime_seconds
        {
            return Err(Error::Invalid);
        }
        create_dir(directory).map_err(|_| Error::Storage)?;
        Ok(Self {
            directory: directory.to_path_buf(),
            lifetime_seconds,
            writing: Mutex::new(()),
        })
    }

    /// The current positive record of a hosted share at `now`, signing and persisting a newer one when none is usable.
    /// # Errors
    /// `Storage` when the record cannot be read or written; `Unavailable` when signing fails; `Limit` when the sequence would
    /// wrap.
    pub fn current(&self, signer: &dyn Signer, share: ShareId, now: u64) -> Result<Record, Error> {
        tracing::trace!("Selecting the current share record");
        let _writing = self.writing.lock().unwrap_or_else(|p| p.into_inner());
        let previous = self.stored(share)?;
        if let Some(record) = &previous
            && usable(record, signer.identity(), share, now, self.lifetime_seconds)
        {
            return Ok(record.clone());
        }
        self.sign_next(signer, share, true, previous.as_ref(), now)
    }

    /// Sign and persist a newer negative record for a share this host withdrew, or nothing when it never claimed it.
    /// # Errors
    /// As [`Catalog::current`].
    pub fn withdraw(
        &self,
        signer: &dyn Signer,
        share: ShareId,
        now: u64,
    ) -> Result<Option<Record>, Error> {
        tracing::trace!("Withdrawing a share claim");
        let _writing = self.writing.lock().unwrap_or_else(|p| p.into_inner());
        let Some(previous) = self.stored(share)? else {
            return Ok(None);
        };
        self.sign_next(signer, share, false, Some(&previous), now)
            .map(Some)
    }

    // Sign the next version after `previous` and write it before returning it.
    fn sign_next(
        &self,
        signer: &dyn Signer,
        share: ShareId,
        available: bool,
        previous: Option<&Record>,
        now: u64,
    ) -> Result<Record, Error> {
        let (sequence, issued_at) = match previous {
            None => (1, now),
            Some(record) => (
                record.claim().sequence.checked_add(1).ok_or(Error::Limit)?,
                now.max(record.claim().issued_at),
            ),
        };
        let record = Record::sign(
            signer,
            Claim {
                sequence,
                issued_at,
                expires_at: issued_at
                    .checked_add(self.lifetime_seconds)
                    .ok_or(Error::Limit)?,
                body: Body::Share {
                    share_id: share,
                    available,
                },
            },
        )
        .map_err(|_| Error::Unavailable)?;
        write_atomic(&self.path(share), record.bytes()).map_err(|_| Error::Storage)?;
        Ok(record)
    }

    // The stored record of a share, if any.
    fn stored(&self, share: ShareId) -> Result<Option<Record>, Error> {
        let path = self.path(share);
        match std::fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::Storage),
            Ok(m) if m.len() > MAXIMUM_RECORD_BYTES => Err(Error::Storage),
            Ok(_) => {
                let bytes = std::fs::read(path).map_err(|_| Error::Storage)?;
                Record::decode(&bytes, 1)
                    .map(Some)
                    .map_err(|_| Error::Storage)
            }
        }
    }

    // The record file of a share.
    fn path(&self, share: ShareId) -> PathBuf {
        self.directory.join(format!("{}.record", hex(&share.0)))
    }
}

// Whether a stored record still claims availability for this host and has more than half its lifetime ahead.
fn usable(record: &Record, host: IdentityId, share: ShareId, now: u64, lifetime: u64) -> bool {
    record.signer() == host
        && matches!(record.claim().body, Body::Share { share_id, available: true } if share_id == share)
        && record.claim().issued_at <= now
        && record.claim().expires_at.saturating_sub(now) > lifetime / 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{
        discovery::codec::record::tests::signer,
        file_sharing::{manifest::build::tests::Scratch, terms::tests::terms},
    };

    const SHARE: ShareId = ShareId([5; 32]);

    // A record is reused while fresh, replaced with a greater sequence when older than half its lifetime, and persisted
    // across reopening.
    #[test]
    fn records_are_reused_then_renewed() {
        let dir = Scratch::new("catalog");
        let (t, host) = (terms(), signer(2));
        let catalog = Catalog::open(&dir.0, 100, &t).unwrap();
        let first = catalog.current(&host, SHARE, 1000).unwrap();
        assert_eq!(
            (first.claim().sequence, first.claim().expires_at),
            (1, 1100)
        );
        assert_eq!(catalog.current(&host, SHARE, 1040).unwrap(), first);
        let renewed = Catalog::open(&dir.0, 100, &t)
            .unwrap()
            .current(&host, SHARE, 1051)
            .unwrap();
        assert_eq!(
            (renewed.claim().sequence, renewed.claim().issued_at),
            (2, 1051)
        );
    }

    // Withdrawal signs a newer negative record even when the clock went back; sharing again signs a greater positive one.
    #[test]
    fn withdrawal_supersedes_the_claim() {
        let dir = Scratch::new("withdrawal");
        let (t, host) = (terms(), signer(2));
        let catalog = Catalog::open(&dir.0, 100, &t).unwrap();
        assert_eq!(catalog.withdraw(&host, SHARE, 1000), Ok(None));
        let first = catalog.current(&host, SHARE, 1000).unwrap();
        let negative = catalog.withdraw(&host, SHARE, 990).unwrap().unwrap();
        assert!(negative.version() > first.version());
        assert!(matches!(
            negative.claim().body,
            Body::Share {
                available: false,
                ..
            }
        ));
        let again = catalog.current(&host, SHARE, 1001).unwrap();
        assert!(again.version() > negative.version());
        assert!(matches!(
            again.claim().body,
            Body::Share {
                available: true,
                ..
            }
        ));
    }

    // Lifetimes outside the offering and damaged record files are refused.
    #[test]
    fn bad_lifetimes_and_files_are_refused() {
        let dir = Scratch::new("badcatalog");
        let t = terms();
        assert_eq!(Catalog::open(&dir.0, 0, &t).err(), Some(Error::Invalid));
        assert_eq!(Catalog::open(&dir.0, 201, &t).err(), Some(Error::Invalid));
        let catalog = Catalog::open(&dir.0, 200, &t).unwrap();
        std::fs::write(catalog.path(SHARE), b"damaged").unwrap();
        assert_eq!(
            catalog.current(&signer(2), SHARE, 1).err(),
            Some(Error::Storage)
        );
    }
}
