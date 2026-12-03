//! The real Node API ports: the node's Transport, Peer Protocol, Services and Ledger, reached through its link.
//!
//! Callers: the Node API sessions, through the [`Ports`] trait. Connections are opened through the node loop, pinned to the
//! expected identity when the client gives one, and refused for private network destinations unless the operator allows
//! them. Each connection keeps the direct metadata cache read over it, so an invocation selects exactly the Board and
//! definition the client was shown. Every remote operation is one Peer Protocol exchange; once an exchange has been
//! opened, silence or a cancellation that arrives too late is `outcome_unknown` for paid work and is never retried.
//!
//! Limits of this adapter, each answered explicitly: `service.check` concludes only Storage byte checks of objects stored
//! through this API, whose bytes the node keeps; any other check is `inconclusive` without contacting the provider; `service.offer` fulfils only wanted Storage offerings, and only when `maximum_resource_price` covers the
//! largest store the offering allows; a cancelled exchange is abandoned rather than sent a Transport CANCEL.
use crate::{
    composition::node::{
        link::Link,
        owners::Owners,
        payments::{PaymentError, Payments},
    },
    modules::{
        board::selection::Selection as BoardSelection,
        identity::api::IdentityId,
        ledger::transfer::Order,
        node_api::{
            error::{ApiError, Code},
            ports::{
                Call, Checked, Endpoint, Invoked, Offer, Opened, Ports, Redeemed, Selection,
                ThirdParty, Transfer,
            },
        },
        peer_protocol::{
            self as peer,
            engine::endpoint::{
                cache::PeerCache,
                requests::{Ceiling, Challenge, Completion, FeeConsent, Invocation, Plan, Reply},
                wanted::Invitation,
            },
            requester::Spending,
        },
        services::{self, contract::OperationKey, handler::Check, value::Value},
        storage,
        transport::handles::{ConnectionHandle, StreamHandle},
    },
};
use serde_json::{Value as Json, json};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

/// Grant budget for Services observation and coordination grants.
const GRANT_BYTES: usize = 16_777_216;
/// How often a waiting exchange checks for cancellation.
const CANCEL_POLL: Duration = Duration::from_millis(50);
// How long a cancelled exchange may take to report its closure before the API answers anyway.
const CANCEL_COMPLETION_WAIT: Duration = Duration::from_secs(2);

// One connection a client opened.
struct Entry {
    peer: IdentityId,
    connection: ConnectionHandle,
    cache: Option<Arc<PeerCache>>,
    fresh: bool,
}

/// The node's ports.
pub struct NodePorts {
    owners: Arc<Owners>,
    link: Link,
    allow_private: bool,
    entries: Mutex<HashMap<u64, Entry>>,
    next: AtomicU64,
    expectations: Option<super::expectations::Expectations>,
}

impl NodePorts {
    /// Ports over a ready node; `allow_private` permits private network destinations.
    pub fn new(owners: Arc<Owners>, link: Link, allow_private: bool) -> Self {
        Self {
            owners,
            link,
            allow_private,
            entries: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            expectations: None,
        }
    }

    /// Keep the bytes of Storage objects stored through the API in `expectations`, so their checks can conclude.
    pub fn with_expectations(mut self, expectations: super::expectations::Expectations) -> Self {
        self.expectations = Some(expectations);
        self
    }

    // After a committed Storage store, validate and catalog its lease exactly as `node-ctl store` does, so the node can
    // renew, check and recover it like any other lease. A failure is logged; the store itself is already committed.
    fn catalog_store(
        &self,
        selection: &Selection,
        operation: OperationKey,
        input: &Value,
        call: &Call,
    ) {
        let is_store = selection.service == "cr2se.storage"
            && matches!(input, Value::Object(fields) if fields.iter().any(|(n, v)| n == "operation" && *v == Value::String("store".into())));
        if !is_store {
            return;
        }
        let Ok(observe) = self.owners.services.grant(
            self.owners.local,
            services::authority::Action::Observe,
            GRANT_BYTES,
        ) else {
            return;
        };
        let context = context(&observe, call);
        let remembered = storage::requester::catalog::remember(
            &storage::requester::catalog::Services {
                coordinator: &self.owners.runtime,
                context: &context,
            },
            self.owners.catalog.as_ref(),
            operation,
            input,
            crate::composition::node::owners::BUDGET,
            storage::requester::store::Policy {
                observed_unix_seconds: crate::test_hooks::unix_now().unwrap_or(0),
                maximum_clock_difference_seconds: 60,
            },
        );
        if remembered.is_err() {
            tracing::warn!("A Storage lease stored through the Node API could not be cataloged");
        }
    }

    // After a committed Storage store, keep its bytes for later checks of the returned lease.
    fn remember_store(
        &self,
        peer: IdentityId,
        selection: &Selection,
        input: &Value,
        output: &Value,
    ) {
        let (Some(expectations), true) = (&self.expectations, selection.service == "cr2se.storage")
        else {
            return;
        };
        let field = |value: &Value, name: &str| match value {
            Value::Object(fields) => fields
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone()),
            _ => None,
        };
        let (Some(Value::String(operation)), Some(Value::Bytes(data)), Some(Value::Bytes(lease))) = (
            field(input, "operation"),
            field(input, "data"),
            field(output, "leaseId"),
        ) else {
            return;
        };
        if let (true, Ok(lease)) = (operation == "store", <[u8; 32]>::try_from(lease.as_slice())) {
            expectations.keep(peer, &lease, &data);
        }
    }

    fn entries(&self) -> MutexGuard<'_, HashMap<u64, Entry>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    // The peer and connection of a key.
    fn entry(&self, key: u64) -> Result<(IdentityId, ConnectionHandle), ApiError> {
        self.entries()
            .get(&key)
            .map(|e| (e.peer, e.connection.clone()))
            .ok_or(ApiError::new(
                Code::NotAvailable,
                "the connection is closed",
            ))
    }

    // The metadata cache of a key, creating an empty one on first use.
    fn cache(&self, key: u64) -> Result<Arc<PeerCache>, ApiError> {
        let mut entries = self.entries();
        let entry = entries.get_mut(&key).ok_or(ApiError::new(
            Code::NotAvailable,
            "the connection is closed",
        ))?;
        if let Some(cache) = &entry.cache {
            return Ok(cache.clone());
        }
        let cache = Arc::new(
            PeerCache::new(self.owners.registry.clone(), Default::default()).map_err(|_| {
                ApiError::new(Code::InternalError, "the metadata cache is unavailable")
            })?,
        );
        entry.cache = Some(cache.clone());
        Ok(cache)
    }

    // Run one exchange to completion. Before it opens, cancellation is `cancelled`; after, silence or cancellation is
    // `outcome_unknown` for paid work and `not_available` otherwise.
    fn exchange(&self, key: u64, plan: Plan, paid: bool, call: &Call) -> Result<Reply, ApiError> {
        let (_, connection) = self.entry(key)?;
        self.exchange_on(&connection, plan, paid, call)
    }

    // Run one exchange on `connection`, as [`NodePorts::exchange`] does.
    fn exchange_on(
        &self,
        connection: &ConnectionHandle,
        plan: Plan,
        paid: bool,
        call: &Call,
    ) -> Result<Reply, ApiError> {
        if call.is_cancelled() {
            return Err(ApiError::new(
                Code::Cancelled,
                "the request was cancelled before any effect",
            ));
        }
        let (request, completed) = self.owners.endpoint.request(plan);
        let stream = self
            .link
            .open(connection, Arc::new(request), remaining(call))
            .map_err(|_| ApiError::new(Code::NotAvailable, "the exchange could not be opened"))?;
        let lost = || {
            if paid {
                ApiError::new(
                    Code::OutcomeUnknown,
                    "no completion was observed; the outcome is unknown",
                )
            } else {
                ApiError::new(Code::NotAvailable, "the peer did not answer in time")
            }
        };
        let completion = loop {
            match completed.recv_timeout(CANCEL_POLL) {
                Ok(completion) => break completion,
                Err(RecvTimeoutError::Timeout) if call.is_cancelled() => {
                    return Err(self.cancel_exchange(&stream, &completed, paid));
                }
                Err(RecvTimeoutError::Timeout) if Instant::now() < call.deadline => {}
                Err(_) => return Err(lost()),
            }
        };
        if let Err(error) = &completion.result {
            tracing::debug!(?error, cause = ?completion.cause, remote = ?completion.failure.as_ref().map(|f| f.code), "A Node API exchange did not complete successfully");
        }
        if let Some(failure) = &completion.failure {
            return Err(ApiError::from_peer(failure.code));
        }
        // A local spending refusal at the quote comes before acceptance, so no remote work exists.
        if matches!(
            (&completion.result, &completion.cause),
            (Err(peer::Error::Unknown), Some(peer::Error::Insufficient))
        ) {
            return Err(ApiError::new(
                Code::PriceRejected,
                "the quote is above the spending bound",
            ));
        }
        completion.result.map_err(|error| peer_error(error, paid))
    }

    // Send Transport CANCEL for an exchange whose client gave up, then wait briefly for its completion.
    // Unpaid work has no effect to lose, so it ends `cancelled`. Paid work may already have been accepted
    // and the requester cannot tell from a closed stream, so it stays `outcome_unknown` unless the
    // provider's real failure arrives first. The cancel never undoes an effect the provider accepted.
    fn cancel_exchange(
        &self,
        stream: &StreamHandle,
        completed: &Receiver<Completion>,
        paid: bool,
    ) -> ApiError {
        tracing::debug!(
            paid,
            "A Node API client cancelled an open exchange; sending Transport CANCEL"
        );
        let cancelled = || {
            ApiError::new(
                Code::Cancelled,
                "the request was cancelled before any effect",
            )
        };
        let unknown = || {
            ApiError::new(
                Code::OutcomeUnknown,
                "the request was cancelled after the exchange opened; the outcome is unknown",
            )
        };
        if self.link.cancel(stream).is_err() {
            return if paid { unknown() } else { cancelled() };
        }
        let failure = completed
            .recv_timeout(CANCEL_COMPLETION_WAIT)
            .ok()
            .and_then(|completion| completion.failure);
        match (failure, paid) {
            (Some(failure), _) => ApiError::from_peer(failure.code),
            (None, true) => unknown(),
            (None, false) => cancelled(),
        }
    }

    // The committed output and price of an operation, releasing its coordinator record afterwards.
    fn completed(&self, key: OperationKey, call: &Call) -> Result<(Value, u64), ApiError> {
        let internal = || {
            ApiError::new(
                Code::InternalError,
                "the committed result could not be read",
            )
        };
        let observe = self
            .owners
            .services
            .grant(
                self.owners.local,
                services::authority::Action::Observe,
                GRANT_BYTES,
            )
            .map_err(|_| internal())?;
        let (_, completion) = self
            .owners
            .runtime
            .completed(&context(&observe, call), key)
            .map_err(|_| internal())?;
        if let Ok(grant) = self.owners.services.grant(
            self.owners.local,
            services::authority::Action::Coordinate,
            GRANT_BYTES,
        ) && self
            .owners
            .runtime
            .release(&context(&grant, call), key)
            .is_err()
        {
            tracing::warn!(
                "A consumed Node API result could not be released; it stays until compaction"
            );
        }
        Ok((completion.output, completion.price))
    }

    // The fresh selection of an offering the client named, which must be issued by `issuer`.
    fn select(
        &self,
        key: u64,
        selection: &Selection,
    ) -> Result<(BoardSelection, Arc<PeerCache>), ApiError> {
        let (peer, _) = self.entry(key)?;
        let cache = self.cache(key)?;
        let chosen = cache
            .selection(
                peer,
                &selection.offering_id,
                &selection.service,
                selection.version,
            )
            .map_err(|_| {
                ApiError::new(
                    Code::TermsChanged,
                    "the offering is not current; read it again",
                )
            })?;
        if chosen.offering().issuer != selection.issuer {
            return Err(ApiError::new(
                Code::TermsChanged,
                "the offering's credit issuer is another identity",
            ));
        }
        Ok((chosen, cache))
    }

    // Whether `ip` is a destination this node lets clients reach.
    fn allowed(&self, ip: IpAddr) -> bool {
        if ip.is_unspecified() || ip.is_multicast() {
            return false;
        }
        let private = match ip {
            IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_broadcast(),
            IpAddr::V6(v6) => {
                (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
        self.allow_private || !private
    }
}

impl Ports for NodePorts {
    fn open(
        &self,
        endpoint: &Endpoint,
        expected: Option<IdentityId>,
        call: &Call,
    ) -> Result<Opened, ApiError> {
        tracing::trace!("Opening a connection for a Node API client");
        let unreachable = || ApiError::new(Code::NotAvailable, "the endpoint could not be reached");
        let address: SocketAddr = (endpoint.address.as_str(), endpoint.port)
            .to_socket_addrs()
            .map_err(|_| unreachable())?
            .next()
            .ok_or_else(unreachable)?;
        if !self.allowed(address.ip()) {
            return Err(ApiError::new(
                Code::NotAuthorized,
                "the node does not allow this destination",
            ));
        }
        let fresh = expected.is_none_or(|peer| self.link.peers().connection_to(peer).is_none());
        let (peer, session) = self
            .link
            .connect_to(address, expected, remaining(call))
            .map_err(|_| unreachable())?;
        if expected.is_some_and(|e| e != peer) {
            return Err(ApiError::new(
                Code::NotAuthorized,
                "the peer is another identity",
            ));
        }
        let key = self.next.fetch_add(1, Ordering::SeqCst);
        self.entries().insert(
            key,
            Entry {
                peer,
                connection: session.connection,
                cache: None,
                fresh,
            },
        );
        Ok(Opened { key, peer })
    }

    // Only a connection this API opened itself is drained; one the node already had keeps serving it.
    fn close(&self, key: u64) {
        if let Some(entry) = self.entries().remove(&key)
            && entry.fresh
        {
            self.link.close(&entry.connection);
        }
    }

    fn connected(&self, key: u64) -> bool {
        self.entry(key)
            .is_ok_and(|(_, c)| self.link.peers().peer_of(c.id()).is_some())
    }

    fn ping(&self, key: u64, call: &Call) -> bool {
        self.entry(key).is_ok_and(|(_, c)| {
            self.link
                .ping(&c, remaining(call).min(Duration::from_secs(10)))
        })
    }

    fn board(&self, key: u64, call: &Call) -> Result<Json, ApiError> {
        let cache = self.cache(key)?;
        let Reply::Metadata(remote) = self.exchange(key, Plan::Board(cache), false, call)? else {
            return Err(ApiError::new(
                Code::InternalError,
                "the peer returned no Board",
            ));
        };
        serde_json::from_slice(remote.bytes())
            .map_err(|_| ApiError::new(Code::InternalError, "the Board is unreadable"))
    }

    fn definition(&self, key: u64, offering: &str, call: &Call) -> Result<Json, ApiError> {
        let (peer, _) = self.entry(key)?;
        let board = self.board(key, call)?;
        let entry = board["providedServices"]
            .as_array()
            .into_iter()
            .chain(board["wantedServices"].as_array())
            .flatten()
            .find(|o| o["id"] == offering)
            .cloned()
            .ok_or(ApiError::new(
                Code::NotAvailable,
                "the peer has no such offering",
            ))?;
        let plan = Plan::Definition {
            cache: self.cache(key)?,
            offering: offering.to_string(),
        };
        self.exchange(key, plan, false, call)?;
        let service = entry["service"].as_str().unwrap_or_default();
        let version = entry["serviceVersion"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);
        let selection = self
            .cache(key)?
            .selection(peer, offering, service, version)
            .map_err(|_| {
                ApiError::new(
                    Code::Unsupported,
                    "this node does not understand that service",
                )
            })?;
        Ok(selection.definition().document.value().clone())
    }

    fn invoke(
        &self,
        key: u64,
        selection: &Selection,
        input: Value,
        maximum: u64,
        call: &Call,
    ) -> Result<Invoked, ApiError> {
        tracing::trace!("Invoking a service for a Node API client");
        let (peer, _) = self.entry(key)?;
        let (chosen, cache) = self.select(key, selection)?;
        // Credits of the provider or of this node need no transfer; any other issuer is paid with one bound transfer,
        // its fee learned first and counted within the client's maximum.
        let third_party = selection.issuer != peer && selection.issuer != self.owners.local;
        let payments = Payments {
            owners: &self.owners,
        };
        let exchange =
            |issuer: IdentityId, plan, paid| self.issuer_exchange(issuer, plan, paid, call);
        let payment = if third_party {
            let fee = payments
                .issuer_fee(&exchange, selection.issuer, peer, maximum)
                .map_err(|_| {
                    ApiError::new(
                        Code::NotAvailable,
                        "the credit issuer quoted no transfer fee",
                    )
                })?;
            Payments::binding(fee)
                .map_err(|_| ApiError::new(Code::InternalError, "no randomness is available"))?
        } else {
            Default::default()
        };
        let fee = payment.fee;
        let input_copy = input.clone();
        let plan = Plan::Invoke(Box::new(Invocation {
            selection: chosen,
            cache,
            input,
            spending: Spending { maximum, payment },
            consent: Arc::new(Ceiling(maximum)),
        }));
        let kept_input = input_copy;
        let Reply::Work(operation) = self.exchange(key, plan, true, call)? else {
            return Err(ApiError::new(
                Code::OutcomeUnknown,
                "the peer returned no work result",
            ));
        };
        self.catalog_store(selection, operation, &kept_input, call);
        let (output, final_price) = self.completed(operation, call)?;
        self.remember_store(peer, selection, &kept_input, &output);
        let third_party = fee.map(|transfer_fee| {
            let state = payments.pay(&exchange, selection.issuer, operation, peer);
            ThirdParty {
                transfer_fee,
                settled: state == "settled",
            }
        });
        Ok(Invoked {
            output,
            final_price,
            third_party,
        })
    }

    // Without expectations kept for this invocation nothing can be concluded, and no evidence is bought.
    // A Storage byte check buys evidence only when the node kept the object's bytes; anything else concludes nothing
    // and buys nothing, as the specification requires without expectations.
    fn check(
        &self,
        key: u64,
        selection: &Selection,
        arguments: Value,
        maximum: u64,
        call: &Call,
    ) -> Result<Checked, ApiError> {
        tracing::trace!("Checking work done through the Node API");
        let (peer, _) = self.entry(key)?;
        let (chosen, cache) = self.select(key, selection)?;
        let inconclusive = || Checked {
            check_result: outcome("inconclusive"),
            final_price: 0,
        };
        let field = |name: &str| match &arguments {
            Value::Object(fields) => fields
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone()),
            _ => None,
        };
        let (Some(Value::Bytes(lease)), Some(Value::Uint64(offset))) =
            (field("leaseId"), field("offset"))
        else {
            return Ok(inconclusive());
        };
        let Ok(lease) = <[u8; 32]>::try_from(lease.as_slice()) else {
            return Ok(inconclusive());
        };
        let expected = self
            .expectations
            .as_ref()
            .filter(|_| selection.service == "cr2se.storage")
            .and_then(|kept| kept.byte(peer, &lease, offset));
        let Some(expected) = expected else {
            return Ok(inconclusive());
        };
        let price = chosen
            .offering()
            .source
            .get("checkPrice")
            .and_then(crate::modules::board::offering::integer)
            .unwrap_or(0);
        let plan = Plan::Check(Box::new(Challenge {
            selection: chosen,
            cache,
            challenge: arguments,
            spending: Spending {
                maximum,
                payment: Default::default(),
            },
            consent: Arc::new(Ceiling(maximum)),
        }));
        let Reply::Check(operation) = self.exchange(key, plan, true, call)? else {
            return Err(ApiError::new(
                Code::OutcomeUnknown,
                "the peer returned no check result",
            ));
        };
        let expectations = Value::Object(vec![
            ("leaseId".into(), Value::Bytes(lease.to_vec())),
            ("offset".into(), Value::Uint64(offset)),
            ("expectedByte".into(), Value::Bytes(vec![expected])),
            ("active".into(), Value::Bool(true)),
        ]);
        let observe = self
            .owners
            .services
            .grant(
                self.owners.local,
                services::authority::Action::Observe,
                GRANT_BYTES,
            )
            .map_err(|_| {
                ApiError::new(Code::InternalError, "the check result could not be read")
            })?;
        let verdict = self
            .owners
            .runtime
            .check_outcome(&context(&observe, call), operation, Some(&expectations))
            .map_err(|_| {
                ApiError::new(Code::InternalError, "the check result could not be read")
            })?;
        let name = match verdict {
            Check::Pass => "pass",
            Check::Fail => "fail",
            Check::Inconclusive => "inconclusive",
        };
        Ok(Checked {
            check_result: outcome(name),
            final_price: price,
        })
    }

    fn offer(&self, key: u64, offer: &Offer, call: &Call) -> Result<Invoked, ApiError> {
        tracing::trace!("Offering an installed provider for a Node API client");
        if offer.selection.service != "cr2se.storage" {
            return Err(ApiError::new(
                Code::Unsupported,
                "this node can fulfil only wanted Storage offerings",
            ));
        }
        let (chosen, cache) = self.select(key, &offer.selection)?;
        let terms = storage::terms::Terms::parse(chosen.offering()).map_err(|_| {
            ApiError::new(Code::Unsupported, "the wanted Storage terms are not usable")
        })?;
        let largest = storage::pricing::store(
            terms.maximum_bytes,
            terms.maximum_seconds,
            terms.upload,
            terms.retention,
            terms.minimum_price,
        )
        .map_err(|_| {
            ApiError::new(
                Code::ResourceLimit,
                "the wanted offering's largest store is not representable",
            )
        })?;
        if largest > offer.maximum_resource_price {
            return Err(ApiError::new(
                Code::ResourceLimit,
                "the wanted offering allows stores above the resource price",
            ));
        }
        let plan = Plan::Offer(Box::new(Invitation {
            selection: chosen,
            cache,
        }));
        let Reply::Work(operation) = self.exchange(key, plan, true, call)? else {
            return Err(ApiError::new(
                Code::OutcomeUnknown,
                "the peer returned no work result",
            ));
        };
        let (output, final_price) = self.completed(operation, call)?;
        Ok(Invoked {
            output,
            final_price,
            third_party: None,
        })
    }

    fn balance(&self, key: u64, call: &Call) -> Result<u64, ApiError> {
        match self.exchange(key, Plan::Balance, false, call)? {
            Reply::Ledger(peer::ledger_control::query::Response::Balance(balance)) => Ok(balance),
            _ => Err(ApiError::new(
                Code::InternalError,
                "the issuer returned another response",
            )),
        }
    }

    fn transfer(&self, key: u64, transfer: &Transfer, call: &Call) -> Result<Json, ApiError> {
        let order = Order::decode(&transfer.order)
            .map_err(|_| ApiError::invalid("the transfer order is not canonical"))?;
        let signed = peer::ledger_control::transfer_client::Signed {
            order,
            key: transfer.public_key,
            signature: transfer.signature,
            maximum_fee: transfer.maximum_fee,
        };
        let plan = Plan::Transfer {
            signed: Box::new(signed),
            consent: Arc::new(AtMost(transfer.maximum_fee)),
        };
        let Reply::Transfer(completion) = self.exchange(key, plan, true, call)? else {
            return Err(ApiError::new(
                Code::OutcomeUnknown,
                "the issuer returned another response",
            ));
        };
        Ok(transfer_json(completion.proof()))
    }

    fn transfer_get(
        &self,
        key: u64,
        owner: IdentityId,
        transfer_id: [u8; 16],
        call: &Call,
    ) -> Result<Json, ApiError> {
        match self.exchange(
            key,
            Plan::TransferGet {
                owner,
                id: transfer_id,
            },
            false,
            call,
        )? {
            Reply::Ledger(peer::ledger_control::query::Response::Transfer(transfer)) => {
                Ok(transfer_json(&transfer))
            }
            _ => Err(ApiError::new(
                Code::InternalError,
                "the issuer returned another response",
            )),
        }
    }

    fn redeem(
        &self,
        key: u64,
        envelope: &[u8],
        expected: Option<[u8; 32]>,
        call: &Call,
    ) -> Result<Redeemed, ApiError> {
        let plan = Plan::Claim {
            envelope: envelope.to_vec(),
            id: expected,
        };
        let Reply::Claim(redeemed) = self.exchange(key, plan, true, call)? else {
            return Err(ApiError::new(
                Code::OutcomeUnknown,
                "the issuer returned another response",
            ));
        };
        Ok(Redeemed {
            claim_id: redeemed.id,
            amount: redeemed.amount,
        })
    }
}

impl NodePorts {
    // One payment exchange with an issuer over a live connection to it.
    fn issuer_exchange(
        &self,
        issuer: IdentityId,
        plan: Plan,
        paid: bool,
        call: &Call,
    ) -> Result<Reply, PaymentError> {
        let session = self
            .link
            .connect(issuer, None, remaining(call))
            .map_err(|_| PaymentError::Unavailable)?;
        self.exchange_on(&session.connection, plan, paid, call)
            .map_err(|error| match error.code {
                Code::OutcomeUnknown => PaymentError::Unknown,
                Code::NotAvailable => PaymentError::Unavailable,
                _ => PaymentError::Refused,
            })
    }
}

// Approve a transfer fee no greater than the client's maximum.
struct AtMost(u64);

impl FeeConsent for AtMost {
    fn approve(
        &self,
        offer: &peer::ledger_control::transfer_client::Offer,
    ) -> Result<(), peer::Error> {
        if offer.fee() > self.0 {
            Err(peer::Error::Insufficient)
        } else {
            Ok(())
        }
    }
}

// The issuer's transfer result as JSON.
fn transfer_json(transfer: &peer::ledger_control::query::Transfer) -> Json {
    let result = transfer.result();
    let order = &result.order;
    let format = crate::modules::identity::text::format;
    json!({
        "issuer_id": format(transfer.issuer()), "transfer_id": peer::base64::encode(&order.transfer_id),
        "owner_id": format(order.owner), "new_owner_id": format(order.new_owner),
        "amount": order.amount.to_string(), "fee": result.fee.to_string(),
    })
}

// A check result value naming its outcome.
fn outcome(name: &str) -> Value {
    Value::Object(vec![("outcome".into(), Value::String(name.into()))])
}

// A peer protocol failure without a remote code.
fn peer_error(error: peer::Error, paid: bool) -> ApiError {
    match error {
        peer::Error::Unknown if paid => {
            ApiError::new(Code::OutcomeUnknown, "the outcome is unknown")
        }
        peer::Error::Insufficient => ApiError::new(
            Code::InsufficientCredits,
            "not enough credits at the issuer",
        ),
        peer::Error::Invalid => {
            ApiError::new(Code::InvalidRequest, "the request or reply is not valid")
        }
        peer::Error::Denied => ApiError::new(
            Code::NotAuthorized,
            "the peer did not authorize the request",
        ),
        peer::Error::Limit => ApiError::new(Code::ResourceLimit, "a limit was reached"),
        peer::Error::Unsupported => ApiError::new(
            Code::Unsupported,
            "the peer or this node does not support it",
        ),
        peer::Error::Cancelled => ApiError::new(
            Code::Cancelled,
            "the request was cancelled before any effect",
        ),
        _ => ApiError::new(Code::NotAvailable, "the peer did not complete the request"),
    }
}

// The time left before a call's deadline.
fn remaining(call: &Call) -> Duration {
    call.deadline.saturating_duration_since(Instant::now())
}

// A Services context bounded by a call's deadline.
fn context<'a>(
    grant: &'a services::authority::Grant,
    call: &Call,
) -> services::contract::Context<'a> {
    services::contract::Context {
        version: 1,
        grant,
        deadline: call.deadline,
        cancelled: false,
    }
}
