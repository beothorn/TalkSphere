//! Discovery commands: publish this node's signed address record and trust statements, index records, look up identities,
//! shares and trust, page listings, run the included retention check and follow referrals in a bounded lookup.
//!
//! Callers: the control dispatch. Every paid step is bounded by the exact price the requester computes from the indexer's
//! offering and by the command's `maximum` (per indexer, or in total for a lookup); a lost reply is an unknown outcome,
//! journaled and never retried. Every answer is locally checked before it is used: records and candidates are verified
//! signatures, never trusted facts, and a candidate is only reached by authenticating its identity. Indexing and trust
//! publication happen only when the operator asks, so nothing here spends automatically.
use super::{Handler, hex, now};
use crate::{
    composition::node::{
        client::discovery::{Indexed, Remembered},
        control::protocol::{Code, ControlError, Request, unhex},
        families::config::Family,
    },
    modules::{
        discovery::{
            self, check,
            codec::{Address, Body, Claim, Endpoint, Record, RecordId, ShareId},
            currency::Window,
            index::store::IndexId,
            lookup::{self, Candidate, Hop, Limits, Stop, Target, Visit},
            request::{Lookup, Request as Query, TrustCursor},
            response::Response,
            service::client::expectation_value,
            terms::Terms,
            wire::Remote,
        },
        identity::{
            api::{Contact, IdentityId},
            text,
        },
        peer_protocol::engine::endpoint::requests::Reply,
        services::handler::Check,
    },
};
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Instant};

/// Default lifetime of this node's own address record, in seconds (one day).
const DEFAULT_LIFETIME_SECONDS: u64 = 86_400;
/// Default record and candidate limit of one lookup.
const DEFAULT_LOOKUP_LIMIT: u32 = 16;
/// Default page size of a listing.
const DEFAULT_PAGE: u32 = 64;
/// Most endpoints the operator may name for the own record.
const MAXIMUM_OWN_ENDPOINTS: usize = 8;

impl Handler {
    /// Run one Discovery command and journal how it ended.
    pub(super) fn discovery_operation(&self, request: &Request) -> Result<Value, ControlError> {
        tracing::trace!("Running a Discovery command");
        let start = Instant::now();
        self.begin(request);
        let result = match request.op.as_str() {
            "discovery-publish" => self.discovery_publish(request, start),
            "discovery-trust-publish" => self.discovery_trust_publish(request, start),
            "discovery-index" => self.discovery_index(request, start),
            "discovery-resolve" | "discovery-locate" | "discovery-trust" => {
                self.discovery_lookup_one(request, start)
            }
            "discovery-identities" | "discovery-trust-list" => self.discovery_list(request, start),
            "discovery-check" => self.discovery_check(request, start),
            "discovery-lookup" => self.discovery_lookup(request, start),
            _ => Ok(self.discovery_show()),
        };
        self.note(request, None, &result);
        result
    }

    // Sign the node's own address record with a version recorded first, remember it locally, and index it at each host.
    fn discovery_publish(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let endpoints = self.own_endpoints(request)?;
        let lifetime = request
            .optional_u64("lifetimeSeconds")?
            .unwrap_or(DEFAULT_LIFETIME_SECONDS);
        let (sequence, issued_at) =
            self.owners
                .client
                .discovery
                .next_version(now())
                .map_err(|_| {
                    ControlError::new(
                        Code::Unavailable,
                        "the own record version could not be recorded",
                    )
                })?;
        let expires_at = issued_at
            .checked_add(lifetime)
            .filter(|_| lifetime > 0)
            .ok_or_else(|| ControlError::new(Code::Invalid, "lifetimeSeconds must be positive"))?;
        let record = Record::sign(
            self.owners.authority.as_ref(),
            Claim {
                sequence,
                issued_at,
                expires_at,
                body: Body::Address(endpoints),
            },
        )
        .map_err(|_| ControlError::new(Code::Invalid, "the address record breaks a record rule"))?;
        if let Some(indexer) = &self.owners.discovery.indexer {
            indexer.remember(record.clone());
        }
        let hosts = self.index_everywhere(request, &record, start)?;
        Ok(json!({"record": record_json(&record), "hosts": hosts}))
    }

    // Publish this node's exact local trust in a subject as a signed trust record (millionths x 1000 = billionths).
    fn discovery_trust_publish(
        &self,
        request: &Request,
        start: Instant,
    ) -> Result<Value, ControlError> {
        let subject = Self::identity_text(request.text("subject")?)?;
        let millionths = self.owners.peer_view(subject, now()).trust_millionths;
        let lifetime = request
            .optional_u64("lifetimeSeconds")?
            .unwrap_or(DEFAULT_LIFETIME_SECONDS);
        let issued_at = now();
        let record = Record::sign(
            self.owners.authority.as_ref(),
            Claim {
                sequence: issued_at,
                issued_at,
                expires_at: issued_at.saturating_add(lifetime.max(1)),
                body: Body::Trust {
                    subject,
                    score: millionths.saturating_mul(1000),
                },
            },
        )
        .map_err(|_| ControlError::new(Code::Invalid, "the trust record breaks a record rule"))?;
        let hosts = self.index_everywhere(request, &record, start)?;
        Ok(json!({"record": record_json(&record), "hosts": hosts}))
    }

    // Index a record the operator supplies, signed by anyone, at each host.
    fn discovery_index(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let bytes = request.bytes("record", 1 << 20)?;
        let record = Record::decode(&bytes, u16::MAX).map_err(|_| {
            ControlError::new(
                Code::Invalid,
                "the file is not a valid signed Discovery record",
            )
        })?;
        let hosts = self.index_everywhere(request, &record, start)?;
        Ok(json!({"record": record_json(&record), "hosts": hosts}))
    }

    // Index one record at every host of `via`, each bounded by `maximum`, recording each placement before the reply.
    pub(super) fn index_everywhere(
        &self,
        request: &Request,
        record: &Record,
        start: Instant,
    ) -> Result<Vec<Value>, ControlError> {
        let hosts = self.contacts(request, "via")?;
        let maximum = request.u64("maximum")?;
        Ok(hosts
            .iter()
            .map(|host| {
                self.index_at(host, record, maximum, start)
                    .unwrap_or_else(|e| self.target_failure(request, "host", host, e))
            })
            .collect())
    }

    // Index one record at one host and record the placement.
    fn index_at(
        &self,
        host: &Contact,
        record: &Record,
        maximum: u64,
        start: Instant,
    ) -> Result<Value, ControlError> {
        let remote = self.discovery_remote(host, start)?;
        let bytes = vec![record.bytes().to_vec()];
        let (plan, price) = remote
            .invoke(&Query::Index(bytes.clone()))
            .map_err(discovery_error)?;
        let (output, charged, _) = self.paid(host, plan, price, maximum, start)?;
        let response = Response::parse(&output).map_err(discovery_error)?;
        if check::verify_index(&bytes, &response, remote.terms()) != Check::Pass {
            return Err(ControlError::new(
                Code::Refused,
                "the index result does not match the record",
            ));
        }
        let Response::Index { placements, .. } = response else {
            return Err(ControlError::new(
                Code::Refused,
                "the host returned no index result",
            ));
        };
        self.owners
            .client
            .discovery
            .record(
                placements
                    .iter()
                    .map(|p| Indexed {
                        provider: host.expected_id,
                        index_id: p.index_id,
                        record_id: p.record_id,
                        record: record.bytes().to_vec(),
                        stored_until: p.stored_until,
                        checked: None,
                    })
                    .collect(),
            )
            .map_err(|_| {
                ControlError::new(
                    Code::Unavailable,
                    "the Discovery catalog could not be written",
                )
            })?;
        let p = placements
            .first()
            .ok_or_else(|| ControlError::new(Code::Refused, "no placement"))?;
        Ok(json!({
            "host": text::format(host.expected_id), "indexId": hex(&p.index_id.0), "storedUntil": p.stored_until,
            "price": charged,
        }))
    }

    // One exact lookup at one indexer: resolve an identity, locate a share or find trust about a subject.
    fn discovery_lookup_one(
        &self,
        request: &Request,
        start: Instant,
    ) -> Result<Value, ControlError> {
        let target = target(request)?;
        let host = single(self.contacts(request, "via")?)?;
        let remote = self.discovery_remote(&host, start)?;
        let limit = request
            .optional_u64("limit")?
            .map_or(Ok(DEFAULT_LOOKUP_LIMIT), u32::try_from)
            .map_err(|_| ControlError::new(Code::Invalid, "limit is too large"))?;
        let limit = limit.min(remote.terms().maximum_lookup_results);
        let query = match target {
            Target::Identity(id) => Query::ResolveIdentity(lookup_of(id, limit)),
            Target::Share(share) => Query::LocateShare(lookup_of(share, limit)),
            Target::Trust(subject) => Query::FindTrust(lookup_of(subject, limit)),
        };
        let response = self.verified(&host, &remote, &query, request.u64("maximum")?, start)?;
        let (records, candidates) = match &response {
            Response::ResolveIdentity(f, _) | Response::FindTrust(f, _) => {
                (&f.records, &f.indexers)
            }
            Response::LocateShare(f, _) => (&f.records, &f.indexers),
            _ => {
                return Err(ControlError::new(
                    Code::Refused,
                    "the indexer returned another operation",
                ));
            }
        };
        self.learn(
            records,
            candidates.iter().map(|c| c.address_record.as_slice()),
        );
        Ok(json!({
            "indexer": text::format(host.expected_id), "price": response.price(),
            "records": records.iter().filter_map(|b| Record::decode(b, u16::MAX).ok()).map(|r| record_json(&r)).collect::<Vec<_>>(),
            "candidates": candidates.iter().map(|c| text::format(c.identity)).collect::<Vec<_>>(),
        }))
    }

    // One page of known identities or of current trust records at one indexer.
    fn discovery_list(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let host = single(self.contacts(request, "via")?)?;
        let remote = self.discovery_remote(&host, start)?;
        let limit = request
            .optional_u64("limit")?
            .map_or(Ok(DEFAULT_PAGE), u32::try_from)
            .map_err(|_| ControlError::new(Code::Invalid, "limit is too large"))?
            .min(remote.terms().maximum_list_results);
        let query = if request.op == "discovery-identities" {
            let after = match request.optional_text("after")? {
                Some(t) => Some(Self::identity_text(t)?),
                None => None,
            };
            Query::ListIdentities { after, limit }
        } else {
            Query::ListTrust {
                after: trust_cursor(request)?,
                limit,
            }
        };
        let response = self.verified(&host, &remote, &query, request.u64("maximum")?, start)?;
        Ok(match response {
            Response::ListIdentities {
                identities,
                more,
                price,
            } => json!({
                "identities": identities.iter().map(|i| text::format(*i)).collect::<Vec<_>>(), "more": more, "price": price,
            }),
            Response::ListTrust {
                records,
                more,
                price,
            } => {
                self.learn(&records, std::iter::empty());
                json!({
                    "records": records.iter().filter_map(|b| Record::decode(b, u16::MAX).ok()).map(|r| record_json(&r)).collect::<Vec<_>>(),
                    "more": more, "price": price,
                })
            }
            _ => {
                return Err(ControlError::new(
                    Code::Refused,
                    "the indexer returned another operation",
                ));
            }
        })
    }

    // The included retention check of one recorded placement; it costs nothing and its outcome is recorded.
    fn discovery_check(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let host = single(self.contacts(request, "via")?)?;
        let index_id = IndexId(fixed(request, "placement")?);
        let placement = self
            .owners
            .client
            .discovery
            .placements()
            .into_iter()
            .find(|p| p.provider == host.expected_id && p.index_id == index_id)
            .ok_or_else(|| {
                ControlError::new(
                    Code::Refused,
                    "no such placement is recorded at that indexer",
                )
            })?;
        let remote = self.discovery_remote(&host, start)?;
        let plan = remote.check(index_id, placement.record_id);
        let outcome = match self.exchange(&host, host.expected_id, plan, start, true) {
            Ok(Reply::Check(key)) => {
                let observe = self.observe_grant()?;
                let context = self.context(&observe, start)?;
                self.owners
                    .runtime
                    .check_outcome(&context, key, Some(&expectation_value(&placement.record)))
                    .map_err(super::service_error)?
            }
            Ok(_) => {
                return Err(ControlError::new(
                    Code::Refused,
                    "the indexer returned no check result",
                ));
            }
            // A timely report that the indexer lost the placement is the one refusal that proves a failure.
            Err(e) if e.message == super::peer::UNAVAILABLE_EVIDENCE => Check::Fail,
            Err(e) => return Err(e),
        };
        let name = match outcome {
            Check::Pass => "pass",
            Check::Fail => "fail",
            Check::Inconclusive => "inconclusive",
        };
        let _ = self
            .owners
            .client
            .discovery
            .checked(host.expected_id, index_id, name);
        match outcome {
            Check::Pass => self.owners.observe(
                host.expected_id,
                crate::composition::policy::Event::CheckPassed,
            ),
            Check::Fail => self.owners.observe(
                host.expected_id,
                crate::composition::policy::Event::CheckFailed,
            ),
            Check::Inconclusive => {}
        }
        Ok(
            json!({"placement": hex(&index_id.0), "indexer": text::format(host.expected_id), "outcome": name, "price": 0}),
        )
    }

    // A bounded iterative lookup from the given contacts and every remembered indexer, spending at most `maximum` in total.
    fn discovery_lookup(&self, request: &Request, start: Instant) -> Result<Value, ControlError> {
        let target = target(request)?;
        let (outcome, learned) =
            self.run_lookup(request, "via", target, request.u64("maximum")?, start)?;
        self.learn_records(&outcome.records, &learned);
        Ok(json!({
            "records": outcome.records.iter().map(record_json).collect::<Vec<_>>(),
            "spent": outcome.spent,
            "stop": match outcome.stop { Stop::Enough => "enough", Stop::Exhausted => "exhausted", Stop::Queries => "queries", Stop::Credits => "credits" },
            "visits": outcome.visits.iter().map(|(id, visit)| visit_json(*id, visit)).collect::<Vec<_>>(),
        }))
    }

    /// Run a bounded iterative lookup for `target` from the contacts of request parameter `via` and every remembered indexer,
    /// returning the outcome and the candidate address records learned on the way.
    pub(super) fn run_lookup(
        &self,
        request: &Request,
        via: &str,
        target: Target,
        maximum: u64,
        start: Instant,
    ) -> Result<(lookup::Outcome, Vec<Vec<u8>>), ControlError> {
        let contacts: Vec<Contact> = match request.optional_text(via)? {
            Some(_) => self.contacts(request, via)?,
            None => Vec::new(),
        };
        let mut bootstrap: Vec<Candidate> = contacts
            .iter()
            .map(|c| Candidate {
                identity: c.expected_id,
                address: None,
            })
            .collect();
        for r in self.owners.client.discovery.indexers() {
            if let Ok(address) = Record::decode(&r.address, u16::MAX) {
                bootstrap.push(Candidate {
                    identity: r.identity,
                    address: Some(address),
                });
            }
        }
        bootstrap.retain(|c| c.identity != self.owners.local);
        if bootstrap.is_empty() {
            return Err(ControlError::new(
                Code::Invalid,
                "give indexer contacts or remember an indexer first",
            ));
        }
        let limits = Limits {
            credits: maximum,
            queries: request
                .optional_u64("queries")?
                .map_or(Ok(Limits::default().queries), u32::try_from)
                .map_err(|_| ControlError::new(Code::Invalid, "queries is too large"))?,
            ..Limits::default()
        };
        let mut hop = NodeHop {
            handler: self,
            contacts,
            start,
            learned: Vec::new(),
        };
        let window = Window {
            maximum_clock_skew_seconds: 300,
            maximum_record_lifetime_seconds: 30 * 86_400,
        };
        let outcome = lookup::run(target, bootstrap, limits, window, now(), &mut hop);
        let learned = std::mem::take(&mut hop.learned);
        Ok((outcome, learned))
    }

    /// Keep the verified records and candidate addresses a lookup found.
    pub(super) fn learn_records(&self, records: &[Record], candidates: &[Vec<u8>]) {
        self.learn(
            &records
                .iter()
                .map(|r| r.bytes().to_vec())
                .collect::<Vec<_>>(),
            candidates.iter().map(Vec::as_slice),
        );
    }

    // The local Discovery state: recorded placements, remembered indexers and the own record version.
    fn discovery_show(&self) -> Value {
        let d = &self.owners.client.discovery;
        json!({
            "placements": d.placements().iter().map(|p| json!({
                "indexer": text::format(p.provider), "indexId": hex(&p.index_id.0), "recordId": hex(&p.record_id.0),
                "storedUntil": p.stored_until, "checked": p.checked,
            })).collect::<Vec<_>>(),
            "indexers": d.indexers().iter().map(|r| text::format(r.identity)).collect::<Vec<_>>(),
            "ownRecordVersion": d.published().map(|(s, i)| json!({"sequence": s, "issuedAt": i})),
            "indexer": self.owners.discovery.indexer.as_ref().map(|ix| json!({
                "placements": ix.store().active(now()).len(),
            })),
        })
    }

    /// The Discovery remote of one indexer.
    pub(super) fn discovery_remote(
        &self,
        contact: &Contact,
        start: Instant,
    ) -> Result<Remote, ControlError> {
        let (selection, cache) = self.family_selection(contact, Family::Discovery, start)?;
        let terms = Terms::parse(selection.offering(), contact.expected_id).map_err(|_| {
            ControlError::new(
                Code::Refused,
                "the indexer's Discovery terms are not usable",
            )
        })?;
        // An authenticated peer with usable Discovery terms is a candidate indexer this node may refer others to.
        if let Some(indexer) = &self.owners.discovery.indexer {
            indexer.note_indexer(contact.expected_id, true);
        }
        Ok(Remote::new(terms, selection, cache))
    }

    // Run one paid lookup or listing and require that it passes the local check at this node's clock.
    fn verified(
        &self,
        host: &Contact,
        remote: &Remote,
        query: &Query,
        maximum: u64,
        start: Instant,
    ) -> Result<Response, ControlError> {
        let (plan, price) = remote.invoke(query).map_err(discovery_error)?;
        let (output, _, _) = self.paid(host, plan, price, maximum, start)?;
        let response = Response::parse(&output).map_err(discovery_error)?;
        let terms = remote.terms();
        if check::verify(query, &response, terms, Window::from(terms), now()) != Check::Pass {
            return Err(ControlError::new(
                Code::Refused,
                "the answer failed its local check",
            ));
        }
        Ok(response)
    }

    // Keep verified records in this node's cache (when it indexes) and remember the candidates' address records.
    fn learn<'a>(&self, records: &[Vec<u8>], candidates: impl Iterator<Item = &'a [u8]>) {
        if let Some(indexer) = &self.owners.discovery.indexer {
            for bytes in records {
                if let Ok(record) = Record::decode(bytes, u16::MAX) {
                    indexer.remember(record);
                }
            }
        }
        let remembered: Vec<Remembered> = candidates
            .filter_map(|bytes| Record::decode(bytes, u16::MAX).ok())
            .filter(|r| r.signer() != self.owners.local)
            .map(|r| Remembered {
                identity: r.signer(),
                address: r.bytes().to_vec(),
            })
            .collect();
        if let Err(error) = self.owners.client.discovery.remember(remembered) {
            tracing::warn!(
                ?error,
                "Discovery candidates could not be remembered; the lookup result is unaffected"
            );
        }
    }

    // The endpoints of the own address record: the operator's list, or this node's listening address.
    fn own_endpoints(&self, request: &Request) -> Result<Vec<Endpoint>, ControlError> {
        let invalid = || {
            ControlError::new(
                Code::Invalid,
                "endpoints must be distinct IP:PORT addresses with a specific IP",
            )
        };
        let addresses: Vec<SocketAddr> = match request.optional_text("endpoints")? {
            Some(list) => list
                .split(',')
                .map(|a| a.parse().map_err(|_| invalid()))
                .collect::<Result<_, _>>()?,
            None => vec![self.listen],
        };
        if addresses.is_empty()
            || addresses.len() > MAXIMUM_OWN_ENDPOINTS
            || addresses.iter().any(|a| a.ip().is_unspecified())
        {
            return Err(invalid());
        }
        addresses
            .into_iter()
            .map(|a| Endpoint::from_socket(a).map_err(|_| invalid()))
            .collect()
    }
}

// The hop of an iterative lookup: reach each candidate by its contact or its signed address, authenticate it and pay one query.
struct NodeHop<'a> {
    handler: &'a Handler,
    contacts: Vec<Contact>,
    start: Instant,
    learned: Vec<Vec<u8>>,
}

impl Hop for NodeHop<'_> {
    // Connect to the candidate's given contact, or the first IP endpoint of its address record, and pay the exact price.
    fn query(
        &mut self,
        candidate: &Candidate,
        query: &Query,
        maximum: u64,
    ) -> Result<(Response, Terms, u64), discovery::Error> {
        let contact = self
            .contacts
            .iter()
            .find(|c| c.expected_id == candidate.identity)
            .copied()
            .or_else(|| {
                let Body::Address(endpoints) = &candidate.address.as_ref()?.claim().body else {
                    return None;
                };
                let endpoint = endpoints.iter().find_map(Endpoint::socket)?;
                Some(Contact {
                    expected_id: candidate.identity,
                    endpoint: Some(endpoint),
                })
            })
            .ok_or(discovery::Error::NotAvailable)?;
        let remote = self
            .handler
            .discovery_remote(&contact, self.start)
            .map_err(|_| discovery::Error::NotAvailable)?;
        let (plan, price) = remote.invoke(query)?;
        let (output, charged, _) = self
            .handler
            .paid(&contact, plan, price, maximum, self.start)
            .map_err(|e| {
                if e.code == Code::UnknownOutcome {
                    discovery::Error::Unknown
                } else {
                    discovery::Error::NotAvailable
                }
            })?;
        let response = Response::parse(&output)?;
        if let Some(address) = &candidate.address {
            self.learned.push(address.bytes().to_vec());
        }
        Ok((response, *remote.terms(), charged))
    }
}

// The single contact of a one-indexer command.
fn single(mut contacts: Vec<Contact>) -> Result<Contact, ControlError> {
    if contacts.len() != 1 {
        return Err(ControlError::new(
            Code::Invalid,
            "give exactly one indexer contact",
        ));
    }
    Ok(contacts.remove(0))
}

// The target of a lookup command: exactly one of identity, share or subject, matching the command when it is specific.
fn target(request: &Request) -> Result<Target, ControlError> {
    let identity = request.optional_text("identity")?;
    let share = request.optional_text("share")?;
    let subject = request.optional_text("subject")?;
    let parse = |t: &str| Handler::identity_text(t);
    let wrong = || {
        ControlError::new(
            Code::Invalid,
            "give exactly one of --identity, --share or --subject",
        )
    };
    let chosen = match (identity, share, subject) {
        (Some(i), None, None) => Target::Identity(parse(i)?),
        (None, Some(_), None) => Target::Share(ShareId(fixed(request, "share")?)),
        (None, None, Some(s)) => Target::Trust(parse(s)?),
        _ => return Err(wrong()),
    };
    let matches = matches!(
        (request.op.as_str(), chosen),
        ("discovery-resolve", Target::Identity(_))
            | ("discovery-locate", Target::Share(_))
            | ("discovery-trust", Target::Trust(_))
            | ("discovery-lookup", _)
    );
    if matches { Ok(chosen) } else { Err(wrong()) }
}

// A 32-byte hexadecimal request parameter.
pub(super) fn fixed(request: &Request, name: &str) -> Result<[u8; 32], ControlError> {
    unhex(request.text(name)?)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| ControlError::new(Code::Invalid, format!("{name} must be 32 bytes of hex")))
}

// The optional three-part trust cursor: all of afterEvaluator, afterSubject and afterRecord, or none.
fn trust_cursor(request: &Request) -> Result<Option<TrustCursor>, ControlError> {
    let parts = [
        request.optional_text("afterEvaluator")?,
        request.optional_text("afterSubject")?,
        request.optional_text("afterRecord")?,
    ];
    match parts {
        [None, None, None] => Ok(None),
        [Some(e), Some(s), Some(_)] => Ok(Some(TrustCursor {
            evaluator: Handler::identity_text(e)?,
            subject: Handler::identity_text(s)?,
            record: RecordId(fixed(request, "afterRecord")?),
        })),
        _ => Err(ControlError::new(
            Code::Invalid,
            "a trust cursor needs all of --after-evaluator, --after-subject and --after-record",
        )),
    }
}

// An exact lookup with the same record and candidate limit.
fn lookup_of<T>(target: T, limit: u32) -> Lookup<T> {
    Lookup {
        target,
        record_limit: limit,
        indexer_limit: limit,
    }
}

// A verified record as JSON: its signer, version, times and statement; endpoints in text form.
fn record_json(record: &Record) -> Value {
    let c = record.claim();
    let body = match &c.body {
        Body::Address(endpoints) => {
            json!({"kind": "address", "endpoints": endpoints.iter().map(|e| match e.address() {
            Address::Dns(name) => format!("{name}:{}", e.port()),
            _ => e.socket().map(|s| s.to_string()).unwrap_or_default(),
        }).collect::<Vec<_>>()})
        }
        Body::Share {
            share_id,
            available,
        } => json!({"kind": "share", "shareId": hex(&share_id.0), "available": available}),
        Body::Trust { subject, score } => {
            json!({"kind": "trust", "subject": text::format(*subject), "score": score})
        }
    };
    json!({
        "signer": text::format(record.signer()), "recordId": hex(&record.id().0), "sequence": c.sequence,
        "issuedAt": c.issued_at, "expiresAt": c.expires_at, "statement": body,
    })
}

// One visit of a lookup as JSON.
fn visit_json(identity: IdentityId, visit: &Visit) -> Value {
    let (result, price) = match visit {
        Visit::Answered { price, .. } => ("answered", *price),
        Visit::Rejected { price } => ("rejected", *price),
        Visit::Failed(_) => ("failed", 0),
    };
    json!({"indexer": text::format(identity), "result": result, "price": price})
}

// A Discovery failure as a control error that names no value.
fn discovery_error(error: discovery::Error) -> ControlError {
    match error {
        discovery::Error::Limit => ControlError::new(
            Code::Limit,
            "the request exceeds a bound of the indexer's offering",
        ),
        discovery::Error::Invalid => {
            ControlError::new(Code::Invalid, "the request or reply is not valid")
        }
        _ => ControlError::new(Code::Refused, "the Discovery operation was refused"),
    }
}
