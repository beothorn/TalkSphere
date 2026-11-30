//! Removal of settled operation bindings so a long-running ledger keeps admitting new work.
//!
//! Callers: the Services coordinator, through its accounting port, once it has itself finished with an operation. CR2SE lets
//! historical accounting be compacted "when it no longer protects obligations, retries, or balances": an aborted operation
//! holds nothing, and a committed, confirmed one has already changed balances. Third-party payments are never compacted,
//! because their transfer tuple is the replay guard against paying twice. Early-release records are not touched; they stay
//! for the ledger's lifetime. A removed key is remembered in a bounded list, oldest first, so it is refused instead of being
//! reserved again; keys come from unique connection instances, so the oldest one dropping off the list cannot recur.
use super::{
    Error,
    authority::Action,
    contract::{Context, OperationKey},
    persistence::Persistence,
    reservation::Status,
    state::Ledger,
    terms::Mode,
};
use std::collections::VecDeque;

/// What happened when an operation was offered for compaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forgotten {
    /// The binding was removed and its key retired.
    Removed,
    /// No binding exists for the key (never reserved, or already removed); nothing changed.
    Absent,
    /// The binding is a third-party payment and is kept as its replay guard; nothing changed.
    Kept,
}

impl<P: Persistence> Ledger<P> {
    /// Remove the settled binding of `key` and retire the key.
    ///
    /// `key` is the Services operation key whose reservation was made by `reserve`. Repeating the call is harmless.
    /// # Errors
    /// `Conflict` while the operation is still reserved, prepared or awaiting payment confirmation; authority, `Storage` and
    /// `Unknown` failures as for every Ledger commit, with no change.
    pub fn forget(&self, context: &Context<'_>, key: OperationKey) -> Result<Forgotten, Error> {
        tracing::trace!("Compacting a settled Ledger operation binding");
        self.change(context, Action::Coordinate, |s| {
            let Some(op) = s.operations.get(&key) else {
                return Ok(Forgotten::Absent);
            };
            if op.mode == Mode::ThirdParty {
                return Ok(Forgotten::Kept);
            }
            let settled =
                op.status == Status::Aborted || (op.status == Status::Committed && op.confirmed);
            if !settled {
                return Err(Error::Conflict);
            }
            s.operations.remove(&key);
            retire(&mut s.retired, key, self.limits.operations);
            Ok(Forgotten::Removed)
        })
    }
}

// Remember a removed key, dropping the oldest once the list is full.
pub(super) fn retire(retired: &mut VecDeque<OperationKey>, key: OperationKey, limit: usize) {
    tracing::trace!("Retiring a compacted operation key");
    if retired.contains(&key) {
        return;
    }
    while retired.len() >= limit {
        retired.pop_front();
    }
    retired.push_back(key);
}

// Encode retired keys in order as [requester, connection, stream] rows.
pub(super) fn encode(retired: &VecDeque<OperationKey>) -> serde_json::Value {
    tracing::trace!("Encoding retired Ledger operation keys");
    serde_json::Value::Array(
        retired
            .iter()
            .map(|k| serde_json::json!([k.requester.0, k.connection, k.stream]))
            .collect(),
    )
}

// Decode retired keys; an absent member means none, duplicates and oversized lists are refused.
pub(super) fn decode(
    v: &serde_json::Value,
    maximum: usize,
) -> Result<VecDeque<OperationKey>, Error> {
    tracing::trace!("Decoding retired Ledger operation keys");
    if v.is_null() {
        return Ok(VecDeque::new());
    }
    let rows = v.as_array().ok_or(Error::Invalid)?;
    if rows.len() > maximum {
        return Err(Error::Limit);
    }
    let mut out = VecDeque::with_capacity(rows.len());
    for row in rows {
        let a = row
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or(Error::Invalid)?;
        let key = OperationKey {
            requester: crate::modules::identity::api::IdentityId(super::reservation::array(&a[0])?),
            connection: super::reservation::array(&a[1])?,
            stream: u32::try_from(super::state::number(&a[2])?).map_err(|_| Error::Invalid)?,
        };
        if out.contains(&key) {
            return Err(Error::Invalid);
        }
        out.push_back(key);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "tests/compaction.rs"]
mod tests;
