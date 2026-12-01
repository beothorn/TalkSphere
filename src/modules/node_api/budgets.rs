//! Per-client spending budgets, kept durably so a restart cannot reset them.
//!
//! Callers: the spending operations. Each client has a total `spending` budget and a `per_request` cap from node
//! configuration; a client without an allowance may spend nothing. A request's maximum price is reserved before any quote
//! can be accepted and refused with `resource_limit` when it exceeds the cap or the remaining budget. When the request
//! ends the reservation is settled: the final price is added to what the client spent, a refusal adds nothing, and an
//! uncertain outcome counts the whole maximum, because the node cannot know it was not charged. Only the spent totals are
//! stored, atomically, in an owner-only file.
use super::error::{ApiError, Code};
use crate::modules::messaging::file_io::write_atomic;
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// A client's allowance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowance {
    /// Credits the client may spend in total.
    pub spending: u64,
    /// The largest maximum price of one request.
    pub per_request: u64,
}

/// How a reserved request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// Charged this price.
    Charged(u64),
    /// Refused or cancelled before any accepted effect.
    Nothing,
    /// The outcome is unknown; the whole maximum counts.
    Unknown,
}

#[derive(Default, Clone, Copy)]
struct Account {
    spent: u64,
    reserved: u64,
}

/// The budgets of every client.
pub struct Budgets {
    path: Option<PathBuf>,
    allowances: BTreeMap<String, Allowance>,
    accounts: Mutex<BTreeMap<String, Account>>,
}

impl Budgets {
    /// Budgets kept only in memory, for tests.
    pub fn volatile(allowances: BTreeMap<String, Allowance>) -> Self {
        Self {
            path: None,
            allowances,
            accounts: Mutex::default(),
        }
    }

    /// Budgets whose spent totals are kept in `path`.
    /// # Errors
    /// `internal_error` for an unreadable or malformed file.
    pub fn open(path: &Path, allowances: BTreeMap<String, Allowance>) -> Result<Self, ApiError> {
        let broken = || ApiError::new(Code::InternalError, "the spending record is unreadable");
        let accounts = match std::fs::read(path) {
            Ok(bytes) => {
                let value: Value = serde_json::from_slice(&bytes).map_err(|_| broken())?;
                let spent = value["spent"]
                    .as_object()
                    .filter(|_| value["version"] == 1)
                    .ok_or_else(broken)?;
                spent
                    .iter()
                    .map(|(name, n)| {
                        let spent = n.as_str().and_then(|s| s.parse().ok()).ok_or_else(broken)?;
                        Ok((name.clone(), Account { spent, reserved: 0 }))
                    })
                    .collect::<Result<_, ApiError>>()?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(_) => return Err(broken()),
        };
        Ok(Self {
            path: Some(path.to_path_buf()),
            allowances,
            accounts: Mutex::new(accounts),
        })
    }

    /// Reserve `maximum` credits for one request of `client`.
    /// # Errors
    /// `resource_limit` when it exceeds the client's cap or remaining budget.
    pub fn reserve(&self, client: &str, maximum: u64) -> Result<(), ApiError> {
        if maximum == 0 {
            return Ok(());
        }
        let refused = ApiError::new(
            Code::ResourceLimit,
            "the client's spending budget does not allow this request",
        );
        let allowance = self.allowances.get(client).copied().ok_or(refused)?;
        let mut accounts = self.lock();
        let account = accounts.entry(client.to_string()).or_default();
        let committed = account.spent.saturating_add(account.reserved);
        if maximum > allowance.per_request || committed.saturating_add(maximum) > allowance.spending
        {
            return Err(refused);
        }
        account.reserved += maximum;
        Ok(())
    }

    /// Settle a reservation of `maximum` that ended as `settled`.
    /// # Errors
    /// `internal_error` when the spent total could not be stored; the total in memory is still updated, so the client
    /// can never spend more than allowed.
    pub fn settle(&self, client: &str, maximum: u64, settled: Settled) -> Result<(), ApiError> {
        if maximum == 0 {
            return Ok(());
        }
        let mut accounts = self.lock();
        let account = accounts.entry(client.to_string()).or_default();
        account.reserved = account.reserved.saturating_sub(maximum);
        account.spent = account.spent.saturating_add(match settled {
            Settled::Charged(price) => price.min(maximum),
            Settled::Nothing => 0,
            Settled::Unknown => maximum,
        });
        self.persist(&accounts)
    }

    /// What `client` has spent.
    pub fn spent(&self, client: &str) -> u64 {
        self.lock().get(client).map_or(0, |a| a.spent)
    }

    // Store every spent total.
    fn persist(&self, accounts: &BTreeMap<String, Account>) -> Result<(), ApiError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let spent: Map<String, Value> = accounts
            .iter()
            .map(|(n, a)| (n.clone(), a.spent.to_string().into()))
            .collect();
        write_atomic(
            path,
            json!({"version": 1, "spent": spent}).to_string().as_bytes(),
        )
        .map_err(|_| {
            ApiError::new(
                Code::InternalError,
                "the spending record could not be stored",
            )
        })
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Account>> {
        self.accounts.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // An allowance of 10 with requests of at most 6.
    fn allowances() -> BTreeMap<String, Allowance> {
        BTreeMap::from([(
            "ui".to_string(),
            Allowance {
                spending: 10,
                per_request: 6,
            },
        )])
    }

    // API-09: the cap and the remaining budget bound each reservation; charged prices, refusals and unknown outcomes
    // settle as documented; spent totals survive a reopen; unknown clients and zero-price requests are handled.
    #[test]
    fn budgets_bound_and_survive() {
        let path =
            std::env::temp_dir().join(format!("talksphere-budgets-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let budgets = Budgets::open(&path, allowances()).unwrap();
        assert_eq!(
            budgets.reserve("ui", 7).unwrap_err().code,
            Code::ResourceLimit
        );
        budgets.reserve("ui", 6).unwrap();
        assert!(budgets.reserve("ui", 5).is_err());
        budgets.settle("ui", 6, Settled::Charged(2)).unwrap();
        budgets.reserve("ui", 5).unwrap();
        budgets.settle("ui", 5, Settled::Nothing).unwrap();
        budgets.reserve("ui", 4).unwrap();
        budgets.settle("ui", 4, Settled::Unknown).unwrap();
        assert_eq!(budgets.spent("ui"), 6);
        let reopened = Budgets::open(&path, allowances()).unwrap();
        assert_eq!(reopened.spent("ui"), 6);
        assert!(reopened.reserve("ui", 5).is_err());
        reopened.reserve("ui", 4).unwrap();
        assert!(reopened.reserve("agent", 1).is_err());
        reopened.reserve("agent", 0).unwrap();
        std::fs::write(&path, b"{\"version\":2}").unwrap();
        assert!(Budgets::open(&path, allowances()).is_err());
        let _ = std::fs::remove_file(&path);
        assert_eq!(Budgets::volatile(allowances()).spent("ui"), 0);
    }
}
