//! Third-party payment of paid work (CR2SE Peer Protocol single-invocation payment binding, AT-E06), shared by
//! `node-ctl` and the Node API.
//!
//! Callers: the control `store` command, the maintenance loop and the Node API ports, each supplying its own way to run
//! one exchange with a peer. The requester first asks the issuer for its exact transfer fee with a quote it declines,
//! invokes the work with a fresh transfer ID and that fee bound to the invocation, and after the work committed signs and
//! submits the single transfer of `finalPrice + fee` to the issuer. The provider, on a separate connection, queries the
//! issuer for that transfer and recognizes payment once. Either side confirms only from the issuer's own authenticated
//! answer; a refusal, a changed fee or silence leaves the payment unsettled or unknown, and the work is never repeated
//! to repair it.
use super::owners::Owners;
use crate::modules::{
    identity::api::IdentityId,
    ledger::{self, payment::Payment as State, transfer::Order},
    peer_protocol::{
        self as peer,
        authority::{Action, Authority},
        contract::{Association, Context, OperationKey as PeerKey},
        engine::endpoint::requests::{ExactFee, FeeConsent, Plan, Reply},
        ledger_control::{
            query::{Response, Transfer},
            settlement::{self, Ports, Problem},
            transfer_client::{Offer, Signed},
        },
    },
    services::{contract::OperationKey, runtime::Payment},
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Grant budget for the local payment authorities.
const GRANT_BYTES: usize = 16_777_216;

/// Why a payment step failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentError {
    /// The issuer could not be reached, quoted nothing or answered something else.
    Unavailable,
    /// The issuer refused, or its answer does not match the agreed payment.
    Refused,
    /// The issuer's answer was lost after the request was sent; the transfer may have happened.
    Unknown,
    /// Local accounting, signing or randomness failed.
    Local,
}

/// How a payment exchange with a peer ended: its reply, or whether a lost answer means the outcome is unknown.
pub type Exchange<'a> = &'a dyn Fn(IdentityId, Plan, bool) -> Result<Reply, PaymentError>;

/// Third-party payment for one node.
pub struct Payments<'a> {
    /// The node's owners.
    pub owners: &'a Owners,
}

impl Payments<'_> {
    /// The issuer's exact fee for moving `amount` of its credits from this node to `provider`, learned from a transfer
    /// quote that is declined, so nothing moves.
    /// # Errors
    /// `Unavailable` when the issuer quotes nothing.
    pub fn issuer_fee(
        &self,
        exchange: Exchange<'_>,
        issuer: IdentityId,
        provider: IdentityId,
        amount: u64,
    ) -> Result<u64, PaymentError> {
        tracing::trace!("Asking a third-party issuer for its transfer fee");
        let order = Order {
            transfer_id: fresh_id()?,
            issuer,
            owner: self.owners.local,
            new_owner: provider,
            amount,
        };
        let quoted = Arc::new(Quoted(Mutex::new(None)));
        let plan = Plan::Transfer {
            signed: Box::new(self.sign_order(order, amount)?),
            consent: quoted.clone(),
        };
        // The declined quote ends the exchange with a local refusal; only the recorded fee matters.
        let _ = exchange(issuer, plan, false);
        let fee = *quoted.0.lock().unwrap_or_else(|e| e.into_inner());
        fee.ok_or(PaymentError::Unavailable)
    }

    /// A fresh single-invocation payment binding: a new transfer ID and the agreed fee.
    /// # Errors
    /// `Local` without randomness.
    pub fn binding(fee: u64) -> Result<Payment, PaymentError> {
        Ok(Payment {
            transfer: Some(fresh_id()?),
            fee: Some(fee),
        })
    }

    /// Submit the transfer that pays the committed third-party invocation `key` at `issuer` and confirm it from the
    /// issuer's result, returning the settlement state afterwards. A failure leaves the payment unsettled or unknown.
    pub fn pay(
        &self,
        exchange: Exchange<'_>,
        issuer: IdentityId,
        key: OperationKey,
        provider: IdentityId,
    ) -> &'static str {
        tracing::trace!("Paying committed third-party work at its issuer");
        let original = association(self.owners.local, provider, key);
        let outcome = (|| -> Result<(), PaymentError> {
            let (authority, grant) = peer_grant(self.owners.local)?;
            let coordinate = self.ledger_grant(ledger::authority::Action::Coordinate)?;
            let action = settlement::next(
                &peer_context(&grant),
                &authority,
                original,
                &self.owners.account,
                &ledger_context(&coordinate),
            )
            .map_err(|_| PaymentError::Refused)?;
            let plan = Plan::Transfer {
                signed: Box::new(self.sign_order(action.order, action.fee)?),
                consent: Arc::new(ExactFee(action.fee)),
            };
            match exchange(issuer, plan, true) {
                Ok(Reply::Transfer(completion)) => self.confirm(original, completion.proof()),
                Ok(_) => Err(PaymentError::Refused),
                Err(error) => {
                    let problem = if error == PaymentError::Unknown {
                        Problem::Unreachable
                    } else {
                        Problem::Refused
                    };
                    self.record_problem(original, problem);
                    Err(error)
                }
            }
        })();
        if outcome.is_err() {
            tracing::warn!(
                "A third-party payment was not confirmed; the work stays committed and the payment unresolved"
            );
        }
        self.state(key)
    }

    /// Resolve every unresolved third-party payment this node is owed, by querying each issuer. Returns how many were
    /// settled now; unreachable issuers are asked again next time.
    pub fn resolve(&self, exchange: Exchange<'_>) -> usize {
        tracing::trace!("Resolving third-party payments owed to this node");
        let Ok(coordinate) = self.ledger_grant(ledger::authority::Action::Coordinate) else {
            return 0;
        };
        let Ok(keys) = self
            .owners
            .account
            .unresolved_payments(&ledger_context(&coordinate))
        else {
            return 0;
        };
        let mut settled = 0;
        for key in keys {
            let Ok(action) = self
                .owners
                .account
                .payment_request(&ledger_context(&coordinate), key)
            else {
                continue;
            };
            // Only the provider queries; a requester's own unsubmitted payments are left to its operator.
            if action.submit {
                continue;
            }
            let services_key = OperationKey {
                requester: key.requester,
                connection: key.connection,
                stream: key.stream,
            };
            let original = association(self.owners.local, key.requester, services_key);
            let plan = Plan::TransferGet {
                owner: action.order.owner,
                id: action.order.transfer_id,
            };
            match exchange(action.order.issuer, plan, false) {
                Ok(Reply::Ledger(Response::Transfer(transfer))) => {
                    if self.confirm(original, &transfer).is_ok() {
                        settled += 1;
                    }
                }
                Ok(_) => self.record_problem(original, Problem::Refused),
                // Without a reachable issuer the payment stays pending, and is asked about again later.
                Err(_) => {}
            }
        }
        settled
    }

    /// The settlement state of the invocation `key`: `settled`, `unsettled`, `unknown` or `pending`.
    pub fn state(&self, key: OperationKey) -> &'static str {
        let ledger_key = ledger::contract::OperationKey {
            requester: key.requester,
            connection: key.connection,
            stream: key.stream,
        };
        let state = self
            .ledger_grant(ledger::authority::Action::Coordinate)
            .ok()
            .and_then(|grant| {
                self.owners
                    .account
                    .payment(&ledger_context(&grant), ledger_key)
                    .ok()
                    .flatten()
            });
        match state {
            Some(State::Settled) => "settled",
            Some(State::Unsettled) => "unsettled",
            Some(State::Unknown) => "unknown",
            _ => "pending",
        }
    }

    // Confirm a payment from the issuer's own authenticated transfer observation.
    fn confirm(&self, original: Association, observation: &Transfer) -> Result<(), PaymentError> {
        let (authority, grant) = peer_grant(self.owners.local)?;
        let coordinate = self.ledger_grant(ledger::authority::Action::Coordinate)?;
        let evidence = self.ledger_grant(ledger::authority::Action::Evidence)?;
        settlement::confirm(
            &peer_context(&grant),
            &authority,
            original,
            observation,
            Ports {
                owner: &self.owners.account,
                authority: self.owners.ledger_authority.clone(),
                evidence: &ledger_context(&evidence),
                coordinate: &ledger_context(&coordinate),
            },
        )
        .map_err(|_| PaymentError::Refused)
    }

    // Record a refused or unreachable payment; the obligation stays.
    fn record_problem(&self, original: Association, problem: Problem) {
        let recorded = peer_grant(self.owners.local).and_then(|(authority, grant)| {
            let coordinate = self.ledger_grant(ledger::authority::Action::Coordinate)?;
            settlement::problem(
                &peer_context(&grant),
                &authority,
                original,
                &self.owners.account,
                &ledger_context(&coordinate),
                problem,
            )
            .map_err(|_| PaymentError::Local)
        });
        if recorded.is_err() {
            tracing::warn!("A third-party payment problem could not be recorded");
        }
    }

    // Sign a transfer order as its owner with the node key.
    fn sign_order(&self, order: Order, maximum_fee: u64) -> Result<Signed, PaymentError> {
        let bytes = order.encode().map_err(|_| PaymentError::Local)?;
        let signature = self
            .owners
            .authority
            .sign(&bytes)
            .map_err(|_| PaymentError::Local)?;
        Ok(Signed {
            order,
            key: self.owners.authority.public_key(),
            signature: signature.0,
            maximum_fee,
        })
    }

    // A Ledger grant for `action`.
    fn ledger_grant(
        &self,
        action: ledger::authority::Action,
    ) -> Result<ledger::authority::Grant, PaymentError> {
        self.owners
            .ledger_authority
            .grant(self.owners.local, action, GRANT_BYTES)
            .map_err(|_| PaymentError::Local)
    }
}

// Records the fee of a quote and declines it, so no transfer is made.
struct Quoted(Mutex<Option<u64>>);

impl FeeConsent for Quoted {
    fn approve(&self, offer: &Offer) -> Result<(), peer::Error> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(offer.fee());
        Err(peer::Error::Insufficient)
    }
}

// A local Peer Protocol authority with a Coordinate grant for `local`.
fn peer_grant(local: IdentityId) -> Result<(Authority, peer::authority::Grant), PaymentError> {
    let authority = Authority::new();
    let grant = authority
        .grant(local, Action::Coordinate, GRANT_BYTES)
        .map_err(|_| PaymentError::Local)?;
    Ok((authority, grant))
}

// The association of an invocation seen from `local`.
fn association(local: IdentityId, peer: IdentityId, key: OperationKey) -> Association {
    Association {
        local,
        peer,
        operation: PeerKey {
            requester: key.requester,
            connection: key.connection,
            stream: key.stream,
        },
    }
}

// A Peer Protocol context under `grant`.
fn peer_context(grant: &peer::authority::Grant) -> Context<'_> {
    Context {
        version: 1,
        grant,
        deadline: Instant::now() + Duration::from_secs(30),
        cancelled: false,
    }
}

// A Ledger context under `grant`.
fn ledger_context(grant: &ledger::authority::Grant) -> ledger::contract::Context<'_> {
    ledger::contract::Context {
        version: 1,
        grant,
        deadline: Instant::now() + Duration::from_secs(30),
        cancelled: false,
    }
}

// A fresh random 16-byte transfer ID.
fn fresh_id() -> Result<[u8; 16], PaymentError> {
    let mut id = [0u8; 16];
    getrandom::fill(&mut id).map_err(|_| PaymentError::Local)?;
    Ok(id)
}
