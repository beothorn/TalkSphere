//! The Node API's whole view of its node: connections, metadata, services and Ledger controls.
//!
//! Callers: the operations, which call these ports with values already validated, and node composition, which
//! implements them over Transport, Peer Protocol, Services and the Ledger. A port never sees a session, a token or a
//! blob handle; it receives logical values and an opaque connection key it issued itself. Each call carries a [`Call`]
//! whose cancellation flag the port observes where it can. A port returns `outcome_unknown` whenever an effect may have
//! committed, and never repeats work to find out.
use super::error::ApiError;
use crate::modules::{identity::api::IdentityId, services::value::Value};
use serde_json::Value as Json;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

/// The context of one port call.
#[derive(Clone)]
pub struct Call {
    /// Set when the client asked to cancel the request or the session ended.
    pub cancelled: Arc<AtomicBool>,
    /// When the node gives up waiting.
    pub deadline: Instant,
}

impl Call {
    /// Whether cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// A peer endpoint the client asked to connect to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// An IP literal or a canonical DNS name.
    pub address: String,
    /// The port, 1 to 65535.
    pub port: u16,
}

/// A connection a port opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opened {
    /// The port's own key for it.
    pub key: u64,
    /// The authenticated peer.
    pub peer: IdentityId,
}

/// The offering a service operation selects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The Board offering ID.
    pub offering_id: String,
    /// The service name.
    pub service: String,
    /// The service version.
    pub version: u32,
    /// The credit issuer that pays.
    pub issuer: IdentityId,
}

/// A completed invocation.
#[derive(Debug, Clone, PartialEq)]
pub struct Invoked {
    /// The complete, validated service output.
    pub output: Value,
    /// The price charged.
    pub final_price: u64,
    /// For third-party credits: the issuer fee and whether the issuer confirmed payment.
    pub third_party: Option<ThirdParty>,
}

/// The payment side of an invocation paid with third-party credits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThirdParty {
    /// The agreed issuer transfer fee.
    pub transfer_fee: u64,
    /// Whether the issuer confirmed payment.
    pub settled: bool,
}

/// A completed check.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The locally computed check output.
    pub check_result: Value,
    /// The price charged for evidence.
    pub final_price: u64,
}

/// What a `service.offer` fulfils.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The selected wanted offering.
    pub selection: Selection,
    /// The largest quoted operation size accepted, in the offering's credits.
    pub maximum_resource_price: u64,
}

/// A signed transfer the client submits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    /// The canonical unsigned order bytes.
    pub order: Vec<u8>,
    /// The owner's Ed25519 public key.
    pub public_key: [u8; 32],
    /// The owner's signature over the order.
    pub signature: [u8; 64],
    /// The largest fee accepted.
    pub maximum_fee: u64,
}

/// A redeemed claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Redeemed {
    /// The claim ID.
    pub claim_id: [u8; 32],
    /// The amount the issuer recorded.
    pub amount: u64,
}

/// Everything the Node API asks of its node.
pub trait Ports: Send + Sync {
    /// Connect to `endpoint`, requiring `expected` when given.
    /// # Errors
    /// `not_authorized` for a destination the node's policy refuses or a different identity; `not_available` when
    /// unreachable.
    fn open(
        &self,
        endpoint: &Endpoint,
        expected: Option<IdentityId>,
        call: &Call,
    ) -> Result<Opened, ApiError>;
    /// Start a graceful close.
    fn close(&self, key: u64);
    /// Whether the connection is still connected.
    fn connected(&self, key: u64) -> bool;
    /// Whether the peer answers a ping before the deadline.
    fn ping(&self, key: u64, call: &Call) -> bool;
    /// The peer's current Board as lossless JSON.
    /// # Errors
    /// A mapped peer or local failure.
    fn board(&self, key: u64, call: &Call) -> Result<Json, ApiError>;
    /// The definition of one offering as lossless JSON.
    /// # Errors
    /// `not_available` for an unknown offering, or a mapped failure.
    fn definition(&self, key: u64, offering: &str, call: &Call) -> Result<Json, ApiError>;
    /// Invoke `selection` with `input`, spending at most `maximum`.
    /// # Errors
    /// A refusal before acceptance (uncharged), `cancelled`, or `outcome_unknown`.
    fn invoke(
        &self,
        key: u64,
        selection: &Selection,
        input: Value,
        maximum: u64,
        call: &Call,
    ) -> Result<Invoked, ApiError>;
    /// Check under `selection` with `arguments`, spending at most `maximum`, using the node's retained expectations.
    /// # Errors
    /// As [`Ports::invoke`].
    fn check(
        &self,
        key: u64,
        selection: &Selection,
        arguments: Value,
        maximum: u64,
        call: &Call,
    ) -> Result<Checked, ApiError>;
    /// Fulfil a wanted offering with an installed provider.
    /// # Errors
    /// `unsupported` without a matching provider, or as [`Ports::invoke`].
    fn offer(&self, key: u64, offer: &Offer, call: &Call) -> Result<Invoked, ApiError>;
    /// This node's balance at the issuer.
    /// # Errors
    /// A mapped failure.
    fn balance(&self, key: u64, call: &Call) -> Result<u64, ApiError>;
    /// Submit a signed transfer and return the issuer's transfer result.
    /// # Errors
    /// A mapped failure or `outcome_unknown`.
    fn transfer(&self, key: u64, transfer: &Transfer, call: &Call) -> Result<Json, ApiError>;
    /// The issuer's result of an earlier transfer.
    /// # Errors
    /// A mapped failure.
    fn transfer_get(
        &self,
        key: u64,
        owner: IdentityId,
        transfer_id: [u8; 16],
        call: &Call,
    ) -> Result<Json, ApiError>;
    /// Redeem an encrypted claim, binding the result to `expected` when given.
    /// # Errors
    /// A mapped failure or `outcome_unknown`.
    fn redeem(
        &self,
        key: u64,
        envelope: &[u8],
        expected: Option<[u8; 32]>,
        call: &Call,
    ) -> Result<Redeemed, ApiError>;
}
