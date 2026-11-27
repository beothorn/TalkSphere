//! The Discovery participant: durable preparation, idempotent commit, abort and status of accepted operations.
//!
//! Callers: the Services provider adapter. The coordinator prepares an effect, records a durable decision, then commits or
//! aborts it; after a crash it asks for status instead of repeating work. An index batch is applied at the coordinator's
//! decision time through the indexer, whose store recognizes a batch that was already written, so a crash between applying
//! and journaling is repaired by committing again. A committed batch's reply is rebuilt from the journal, never from live
//! state. A query changes nothing; its staged result is kept so the reply that was charged can be repeated exactly.
use super::journal::{Effect, Entry, Journal};
use crate::modules::{
    discovery::{
        codec::Record,
        error::Error,
        index::{Indexer, Plan},
        response::Response,
    },
    messaging::ports::Entropy,
    services::{self, contract::OperationKey, value::Budget},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Durable participant state, as the coordinator observes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// No staged operation is known.
    Absent,
    /// The effect is prepared; this token commits it.
    Prepared([u8; 32]),
    /// The effect was applied once.
    Committed,
    /// The coordinator aborted it; nothing was applied.
    Aborted,
}

/// The participant.
pub struct Participant {
    indexer: Arc<Indexer>,
    journal: Journal,
    entropy: Arc<dyn Entropy>,
    budget: Budget,
    ready: AtomicBool,
}

impl Participant {
    /// A participant over an indexer and a journal; `budget` bounds decoding retained query results. It admits no new work
    /// until [`Participant::recover`] has run.
    pub fn new(
        indexer: Arc<Indexer>,
        journal: Journal,
        entropy: Arc<dyn Entropy>,
        budget: Budget,
    ) -> Self {
        tracing::trace!("Creating the Discovery participant");
        Self {
            indexer,
            journal,
            entropy,
            budget,
            ready: AtomicBool::new(false),
        }
    }

    /// Admit new work. Every prepared operation stays prepared for the Services coordinator to decide, so nothing is decided
    /// here; returns how many are waiting.
    pub fn recover(&self) -> usize {
        tracing::trace!(
            "Recovering the Discovery participant and deferring prepared work to Services"
        );
        let waiting = self.journal.prepared().len();
        self.ready.store(true, Ordering::SeqCst);
        tracing::debug!(waiting, "Discovery participant recovery finished");
        waiting
    }

    /// Whether new work is admitted.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    /// The indexer.
    pub fn indexer(&self) -> &Arc<Indexer> {
        &self.indexer
    }

    /// The effect journaled as prepared or committed under `key`.
    pub fn effect(&self, key: OperationKey) -> Option<Effect> {
        match self.journal.get(key) {
            Some(Entry::Prepared { effect, .. } | Entry::Committed { effect, .. }) => Some(effect),
            _ => None,
        }
    }

    /// Durably prepare an effect and return the token that authorizes its commit; preparing the same effect again returns
    /// the same token.
    /// # Errors
    /// `Unavailable` before recovery or without randomness; `Conflict` for a different effect under the same key or a
    /// finished key; `Limit` when an index batch no longer fits the store; `Storage` on a failed write.
    pub fn prepare(&self, key: OperationKey, effect: &Effect) -> Result<[u8; 32], Error> {
        tracing::trace!("Preparing a Discovery effect");
        if let Some(entry) = self.journal.get(key) {
            return match entry {
                Entry::Prepared {
                    effect: existing,
                    token,
                } if existing == *effect => Ok(token),
                _ => Err(Error::Conflict),
            };
        }
        if !self.is_ready() {
            return Err(Error::Unavailable);
        }
        if let Effect::Index { records, .. } = effect {
            let decoded = decode(records)?;
            self.indexer
                .store()
                .admit(key.requester, &decoded.iter().collect::<Vec<_>>())?;
        }
        let mut token = [0; 32];
        self.entropy
            .fill(&mut token)
            .map_err(|_| Error::Unavailable)?;
        self.journal.put(
            key,
            Entry::Prepared {
                effect: effect.clone(),
                token,
            },
        )?;
        Ok(token)
    }

    /// Apply a prepared effect at most once at decision time `at` and return its result; committing again returns the same.
    /// # Errors
    /// `NotAvailable` for an unknown key or wrong token, `Conflict` for an aborted one, otherwise the failure of applying (the
    /// effect stays prepared and committing again is safe).
    pub fn commit_at(
        &self,
        key: OperationKey,
        token: &[u8; 32],
        at: u64,
    ) -> Result<Response, Error> {
        tracing::trace!("Committing a Discovery effect at its decision time");
        match self.journal.get(key) {
            None => Err(Error::NotAvailable),
            Some(Entry::Aborted) => Err(Error::Conflict),
            Some(Entry::Committed { effect, at }) => self.result(&effect, at),
            Some(Entry::Prepared {
                token: expected, ..
            }) if expected != *token => Err(Error::NotAvailable),
            Some(Entry::Prepared { effect, .. }) => {
                let at = if matches!(effect, Effect::Query { .. }) {
                    0
                } else {
                    at
                };
                if let Effect::Index {
                    ids,
                    records,
                    price,
                } = &effect
                {
                    let plan = Plan {
                        records: decode(records)?,
                        price: *price,
                    };
                    self.indexer.commit_index(key.requester, ids, &plan, at)?;
                }
                let result = self.result(&effect, at)?;
                self.journal.put(key, Entry::Committed { effect, at })?;
                Ok(result)
            }
        }
    }

    /// Release a prepared effect the coordinator aborted; aborting an absent or aborted operation is a no-op.
    /// # Errors
    /// `Conflict` for a committed operation, `NotAvailable` for a wrong token, `Storage` on a failed write.
    pub fn abort(&self, key: OperationKey, token: Option<&[u8; 32]>) -> Result<(), Error> {
        tracing::trace!("Aborting a Discovery effect");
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

    /// The result an effect produces at decision time `at`: an index batch's placements, or a query's retained result.
    /// # Errors
    /// `Storage` for a retained result that no longer decodes; `Invalid` for inconsistent effects.
    pub fn result(&self, effect: &Effect, at: u64) -> Result<Response, Error> {
        match effect {
            Effect::Query { result } => {
                let value = services::codec::decode(result, self.budget, self.budget.bytes)
                    .map_err(|_| Error::Storage)?;
                Response::parse(&value).map_err(|_| Error::Storage)
            }
            Effect::Index {
                ids,
                records,
                price,
            } => {
                let plan = Plan {
                    records: decode(records)?,
                    price: *price,
                };
                self.indexer.index_result(ids, &plan, at)
            }
        }
    }
}

// Decode records that were validated before they were journaled.
fn decode(records: &[Vec<u8>]) -> Result<Vec<Record>, Error> {
    records
        .iter()
        .map(|r| Record::decode(r, u16::MAX))
        .collect()
}
