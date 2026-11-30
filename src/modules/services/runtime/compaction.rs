//! Release of finished operation records so a long-running coordinator keeps admitting work.
//!
//! Callers: the requester's composition once it has read a committed result, the provider's peer engine once it holds the
//! result it will send, and admission itself when the record set is full. Generic invocations have no cross-connection
//! replay guarantee (CR2SE Services), so a committed or aborted work record serves nobody after its result has been taken.
//! Three kinds are kept: records a family replays by original key (Messaging and Hosted Publications recovery and removal),
//! check records, whose history counts included-check allowances, and anything not yet finished. The Ledger binding is
//! dropped first, so a crash between the two steps leaves only a coordinator record that a later release removes. A
//! released key is remembered with the phase it ended in, bounded by the operations limit: admission refuses it and `resume`
//! answers it with that phase, because family journals recover their own records by key.
use super::*;
use std::collections::VecDeque;

impl<P: Persistence> Coordinator<P> {
    /// Release the finished record of `key` after its result has been consumed.
    ///
    /// Returns `true` when the record was removed and `false` when nothing was removed: the key is unknown or already
    /// released, or the record is one the coordinator keeps (a replayable family record or a check).
    /// # Errors
    /// `Conflict` for an unfinished operation; authority, accounting, storage and uncertain-journal failures, with the
    /// record kept.
    pub fn release(&self, context: &Context<'_>, key: OperationKey) -> Result<bool, Error> {
        tracing::trace!("Releasing a finished Services operation record");
        let mut state = self.state.lock().map_err(|_| Error::Unavailable)?;
        self.check(context, Action::Coordinate, &state)?;
        let Some(op) = state.records.get(&key) else {
            return Ok(false);
        };
        if !matches!(op.phase, Phase::Committed | Phase::Aborted) {
            return Err(Error::Conflict);
        }
        if self.kept(&state, op)? {
            return Ok(false);
        }
        let phase = op.phase;
        self.accounting.forget(context, key)?;
        let mut records = state.records.clone();
        records.remove(&key);
        let mut retired = state.retired.clone();
        retire(&mut retired, key, phase, self.config.limits.operations);
        self.store(context, &mut state, records, retired)?;
        state.pins.remove(&key);
        Ok(true)
    }

    // Remove every aborted, releasable record when admission finds the record set full. Aborted work holds nothing and has
    // no result to read, so this is the safe recovery for callers that never released a failed operation.
    pub(super) fn compact_aborted(
        &self,
        context: &Context<'_>,
        state: &mut State,
    ) -> Result<(), Error> {
        tracing::trace!("Compacting aborted Services operation records at capacity");
        let mut aborted = Vec::new();
        for op in state.records.values().filter(|o| o.phase == Phase::Aborted) {
            if !self.kept(state, op)? {
                aborted.push(op.key);
            }
        }
        if aborted.is_empty() {
            return Ok(());
        }
        let mut records = state.records.clone();
        let mut retired = state.retired.clone();
        for key in &aborted {
            self.accounting.forget(context, *key)?;
            records.remove(key);
            retire(
                &mut retired,
                *key,
                Phase::Aborted,
                self.config.limits.operations,
            );
        }
        self.store(context, state, records, retired)?;
        for key in &aborted {
            state.pins.remove(key);
        }
        tracing::debug!(
            removed = aborted.len(),
            "Compacted aborted operation records"
        );
        Ok(())
    }

    // Whether a finished record must stay: checks count allowances, and replayable family records answer retries.
    fn kept(&self, state: &State, op: &Operation) -> Result<bool, Error> {
        if op.check.is_some() {
            return Ok(true);
        }
        if !replay::is_replayable(&op.service) {
            return Ok(false);
        }
        let Some(input) = &op.input else {
            return Ok(false);
        };
        let pin = state.pins.get(&op.key).ok_or(Error::Unavailable)?;
        Ok(replay::eligible(pin.requester(), input)?.is_some())
    }
}

// Remember a released key and the phase it ended in, dropping the oldest once the list is full.
fn retire(
    retired: &mut VecDeque<(OperationKey, Phase)>,
    key: OperationKey,
    phase: Phase,
    limit: usize,
) {
    if retired.iter().any(|(k, _)| *k == key) {
        return;
    }
    while retired.len() >= limit {
        retired.pop_front();
    }
    retired.push_back((key, phase));
}
