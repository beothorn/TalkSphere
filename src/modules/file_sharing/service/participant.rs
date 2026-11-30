//! The File Sharing participant: durable preparation, idempotent commit, abort and status of accepted reads.
//!
//! Callers: the Services provider adapter. Nothing changes at the host when a read commits; what matters is that the reply
//! charged for is exactly the staged one, even after a lost reply and a restart. The staged result is journaled at
//! preparation and answered from the journal afterwards, never by reading the share again.
use super::journal::{Entry, Journal};
use crate::modules::{
    file_sharing::error::Error, messaging::ports::Entropy, services::contract::OperationKey,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Durable participant state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// No staged operation is known.
    Absent,
    /// The result is staged; this token commits it.
    Prepared([u8; 32]),
    /// Committed once.
    Committed,
    /// Aborted by the coordinator.
    Aborted,
}

/// The participant.
pub struct Participant {
    journal: Journal,
    entropy: Arc<dyn Entropy>,
    ready: AtomicBool,
}

impl Participant {
    /// A participant over a journal; it admits no new work until [`Participant::recover`] has run.
    pub fn new(journal: Journal, entropy: Arc<dyn Entropy>) -> Self {
        tracing::trace!("Creating the File Sharing participant");
        Self {
            journal,
            entropy,
            ready: AtomicBool::new(false),
        }
    }

    /// Admit new work; every prepared operation stays for the Services coordinator to decide. Returns how many wait.
    pub fn recover(&self) -> usize {
        tracing::trace!("Recovering the File Sharing participant and deferring to Services");
        let waiting = self.journal.prepared().len();
        self.ready.store(true, Ordering::SeqCst);
        waiting
    }

    /// Whether new work is admitted.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    /// The staged or committed result of an operation; `None` also for a committed result that could not be produced again
    /// after a restart.
    pub fn result(&self, key: OperationKey) -> Option<Vec<u8>> {
        match self.journal.get(key) {
            Some(Entry::Prepared { result, .. }) => Some(result),
            Some(Entry::Committed { result }) if !result.is_empty() => Some(result),
            _ => None,
        }
    }

    /// Durably stage a result and return its commit token; staging the same result again returns the same token.
    /// # Errors
    /// `Unavailable` before recovery or without randomness; `Conflict` for another result or a finished key; `Limit` or
    /// `Storage` from the journal.
    pub fn prepare(&self, key: OperationKey, result: &[u8]) -> Result<[u8; 32], Error> {
        self.prepare_from(key, result, None)
    }

    /// Like [`Participant::prepare`], journaling `source`, the request the result can be produced from again, instead of
    /// the result itself.
    /// # Errors
    /// As for [`Participant::prepare`].
    pub fn prepare_from(
        &self,
        key: OperationKey,
        result: &[u8],
        source: Option<&[u8]>,
    ) -> Result<[u8; 32], Error> {
        tracing::trace!("Staging a File Sharing result");
        if let Some(entry) = self.journal.get(key) {
            return match entry {
                Entry::Prepared {
                    result: staged,
                    token,
                } if staged == result => Ok(token),
                _ => Err(Error::Conflict),
            };
        }
        if !self.is_ready() {
            return Err(Error::Unavailable);
        }
        let mut token = [0; 32];
        self.entropy
            .fill(&mut token)
            .map_err(|_| Error::Unavailable)?;
        self.journal.put_from(
            key,
            Entry::Prepared {
                result: result.to_vec(),
                token,
            },
            source,
        )?;
        Ok(token)
    }

    /// Commit a staged result once; committing again succeeds without change.
    /// # Errors
    /// `NotAvailable` for an unknown key or wrong token, `Conflict` after an abort, `Storage` on a failed write.
    pub fn commit(&self, key: OperationKey, token: &[u8; 32]) -> Result<(), Error> {
        tracing::trace!("Committing a File Sharing result");
        match self.journal.get(key) {
            None => Err(Error::NotAvailable),
            Some(Entry::Aborted) => Err(Error::Conflict),
            Some(Entry::Committed { .. }) => Ok(()),
            Some(Entry::Prepared {
                token: expected, ..
            }) if expected != *token => Err(Error::NotAvailable),
            Some(Entry::Prepared { result, .. }) => {
                self.journal.put(key, Entry::Committed { result })
            }
        }
    }

    /// Release a staged result the coordinator aborted; aborting an absent or aborted operation changes nothing.
    /// # Errors
    /// `Conflict` after a commit, `NotAvailable` for a wrong token, `Storage` on a failed write.
    pub fn abort(&self, key: OperationKey, token: Option<&[u8; 32]>) -> Result<(), Error> {
        tracing::trace!("Aborting a File Sharing operation");
        match self.journal.get(key) {
            None | Some(Entry::Aborted) => Ok(()),
            Some(Entry::Committed { .. }) => Err(Error::Conflict),
            Some(Entry::Prepared {
                token: expected, ..
            }) => {
                if token.is_some_and(|t| *t != expected) {
                    return Err(Error::NotAvailable);
                }
                self.journal.put(key, Entry::Aborted)
            }
        }
    }

    /// The durable state of an operation.
    pub fn status(&self, key: OperationKey) -> Status {
        match self.journal.get(key) {
            None => Status::Absent,
            Some(Entry::Prepared { token, .. }) => Status::Prepared(token),
            Some(Entry::Committed { .. }) => Status::Committed,
            Some(Entry::Aborted) => Status::Aborted,
        }
    }
}
