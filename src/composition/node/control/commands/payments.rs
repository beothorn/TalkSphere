//! Third-party payment from `node-ctl` and the maintenance loop, over the node's peer exchanges.
//!
//! Callers: the `store` command and the maintenance loop. The payment rules live in
//! [`crate::composition::node::payments`]; this file only supplies the control handler's way of running an exchange,
//! reaching the issuer by its contact or over a live connection.
use super::Handler;
use crate::{
    composition::node::{
        control::protocol::{Code, ControlError},
        payments::{PaymentError, Payments},
    },
    modules::{
        identity::api::{Contact, IdentityId},
        peer_protocol::engine::endpoint::requests::{Plan, Reply},
        services::{contract::OperationKey, runtime::Payment},
    },
};
use std::time::Instant;

impl Handler {
    /// The issuer's exact fee for moving `amount` of its credits from this node to `provider`, from a declined quote.
    /// # Errors
    /// The issuer is unreachable or quotes nothing.
    pub(super) fn issuer_fee(
        &self,
        issuer: &Contact,
        provider: IdentityId,
        amount: u64,
        start: Instant,
    ) -> Result<u64, ControlError> {
        let exchange = |peer, plan, paid| self.payment_exchange(issuer, peer, plan, paid, start);
        Payments {
            owners: &self.owners,
        }
        .issuer_fee(&exchange, issuer.expected_id, provider, amount)
        .map_err(|_| ControlError::new(Code::Unavailable, "the issuer quoted no transfer fee"))
    }

    /// A fresh payment binding for `fee`.
    /// # Errors
    /// No randomness is available.
    pub(super) fn third_party_payment(&self, fee: u64) -> Result<Payment, ControlError> {
        Payments::binding(fee)
            .map_err(|_| ControlError::new(Code::Unavailable, "no randomness is available"))
    }

    /// Pay committed third-party work at `issuer` and return the settlement state.
    pub(super) fn pay_issuer(
        &self,
        issuer: &Contact,
        key: OperationKey,
        provider: IdentityId,
        start: Instant,
    ) -> &'static str {
        let exchange = |peer, plan, paid| self.payment_exchange(issuer, peer, plan, paid, start);
        Payments {
            owners: &self.owners,
        }
        .pay(&exchange, issuer.expected_id, key, provider)
    }

    /// Resolve third-party payments owed to this node over live connections to their issuers.
    pub(crate) fn resolve_payments(&self) -> usize {
        let exchange = |peer: IdentityId, plan, paid| {
            let contact = Contact {
                expected_id: peer,
                endpoint: None,
            };
            self.payment_exchange(&contact, peer, plan, paid, Instant::now())
        };
        Payments {
            owners: &self.owners,
        }
        .resolve(&exchange)
    }

    // One payment exchange through the control handler's peer exchange.
    fn payment_exchange(
        &self,
        contact: &Contact,
        peer: IdentityId,
        plan: Plan,
        paid: bool,
        start: Instant,
    ) -> Result<Reply, PaymentError> {
        self.exchange(contact, peer, plan, start, paid)
            .map_err(|error| match error.code {
                Code::UnknownOutcome => PaymentError::Unknown,
                Code::Unavailable => PaymentError::Unavailable,
                _ => PaymentError::Refused,
            })
    }
}
