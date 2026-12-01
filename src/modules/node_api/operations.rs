//! The version 1 operations: blobs, connections, metadata, services, Ledger controls and cancellation.
//!
//! Callers: the session, once per admitted request. Each operation validates its fields, then calls the ports with
//! exact values. Spending operations reserve the request's maximum price in the client's budget before any quote can be
//! accepted and settle it from the outcome. Connection and blob handles are looked up only in the calling session, so
//! another session's handle is `invalid_handle` whether or not it exists. A request already cancelled before it reaches
//! a port ends `cancelled` without calling it.
use super::{
    budgets::Settled,
    envelope::Request,
    error::{ApiError, Code},
    limits::MAXIMUM_CHUNK_BYTES,
    ports::{Call, Endpoint, Invoked, Offer, Selection, Transfer},
    session::{Connection, Server, Session, lock},
    values,
};
use crate::modules::{identity::text, peer_protocol::base64};
use serde_json::{Value as Json, json};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

/// Bytes of a canonical unsigned transfer order.
pub const ORDER_BYTES: usize = 121;
/// Bytes of an encrypted claim-redemption envelope.
pub const ENVELOPE_BYTES: usize = crate::modules::ledger::redemption::ENVELOPE_BYTES;

/// Run one request and return its result.
/// # Errors
/// The operation's failure.
pub fn execute(
    server: &Server,
    session: &Session,
    request: &Request,
    cancelled: Arc<AtomicBool>,
) -> Result<Json, ApiError> {
    tracing::trace!(operation = %request.operation, "Running a Node API operation");
    let call = Call {
        cancelled,
        deadline: Instant::now() + server.request_timeout,
    };
    let r = request;
    match r.operation.as_str() {
        "blob.create" => {
            let handle = lock(&session.blobs).create(r.uint64("length")?)?;
            Ok(json!({"blob_id": handle}))
        }
        "blob.write" => {
            let data = r.base64("data", MAXIMUM_CHUNK_BYTES)?;
            let written =
                lock(&session.blobs).write(r.text("blob_id")?, r.uint64("offset")?, &data)?;
            Ok(json!({"written": written}))
        }
        "blob.finish" => {
            Ok(json!({"length": lock(&session.blobs).finish(r.text("blob_id")?)?.to_string()}))
        }
        "blob.read" => {
            let (data, eof) = lock(&session.blobs).read(
                r.text("blob_id")?,
                r.uint64("offset")?,
                r.uint32("length")?,
            )?;
            Ok(json!({"data": base64::encode(&data), "eof": eof}))
        }
        "blob.close" => lock(&session.blobs)
            .close(r.text("blob_id")?)
            .map(|()| json!({})),
        "connection.open" => connection_open(server, session, r, &call),
        "connections.list" => Ok(connections_list(server, session)),
        "connection.close" => {
            let handle = r.text("connection_id")?;
            let connection = lock(&session.connections)
                .remove(handle)
                .ok_or_else(invalid_handle)?;
            server.ports.close(connection.key);
            Ok(json!({}))
        }
        "connection.ping" => {
            let key = connection(session, r)?.key;
            Ok(json!({"reachable": server.ports.ping(key, &call)}))
        }
        "board.get" => {
            Ok(json!({"board": server.ports.board(connection(session, r)?.key, &call)?}))
        }
        "service.get" => {
            let key = connection(session, r)?.key;
            Ok(
                json!({"service_definition": server.ports.definition(key, r.text("offering_id")?, &call)?}),
            )
        }
        "service.invoke" => service_invoke(server, session, r, &call),
        "service.check" => service_check(server, session, r, &call),
        "service.offer" => service_offer(server, session, r, &call),
        "request.cancel" => Ok(json!({"cancel_requested": session.cancel(r.text("request_id")?)})),
        "ledger.balance" => {
            let key = connection(session, r)?.key;
            Ok(json!({"balance": server.ports.balance(key, &call)?.to_string()}))
        }
        "ledger.transfer" => {
            let key = connection(session, r)?.key;
            let transfer = Transfer {
                order: exact(r, "order", ORDER_BYTES)?,
                public_key: fixed(r, "owner_public_key")?,
                signature: fixed(r, "signature")?,
                maximum_fee: r.uint64("maximum_fee")?,
            };
            server.ports.transfer(key, &transfer, &call)
        }
        "ledger.transfer.get" => {
            let key = connection(session, r)?.key;
            let owner = identity(r, "owner_id")?;
            server
                .ports
                .transfer_get(key, owner, fixed(r, "transfer_id")?, &call)
        }
        "ledger.claim.redeem" => {
            let key = connection(session, r)?.key;
            let envelope = exact(r, "envelope", ENVELOPE_BYTES)?;
            let expected = match r.fields.get("claim_id") {
                Some(_) => Some(fixed(r, "claim_id")?),
                None => None,
            };
            let redeemed = server.ports.redeem(key, &envelope, expected, &call)?;
            Ok(
                json!({"claim_id": base64::encode(&redeemed.claim_id), "amount": redeemed.amount.to_string()}),
            )
        }
        "session.open" => Err(ApiError::invalid("the session is already open")),
        _ => Err(ApiError::new(
            Code::UnknownOperation,
            "the operation is not part of API version 1",
        )),
    }
}

// Validate the endpoint, connect and register the connection in this session.
fn connection_open(
    server: &Server,
    session: &Session,
    r: &Request,
    call: &Call,
) -> Result<Json, ApiError> {
    let address = r.text("address")?;
    let port = u16::try_from(r.uint32("port")?)
        .ok()
        .filter(|p| *p > 0)
        .ok_or(ApiError::invalid("the port must be 1 to 65535"))?;
    if !valid_address(address) {
        return Err(ApiError::invalid(
            "the address must be an IP literal or a canonical DNS name",
        ));
    }
    let expected = match r.fields.get("expected_peer_id") {
        Some(_) => Some(identity(r, "expected_peer_id")?),
        None => None,
    };
    if lock(&session.connections).len() >= server.limits.connections {
        return Err(ApiError::new(
            Code::ResourceLimit,
            "the session holds its most connections",
        ));
    }
    cancelled(call)?;
    let endpoint = Endpoint {
        address: address.to_string(),
        port,
    };
    let opened = server.ports.open(&endpoint, expected, call)?;
    let handle = random_handle().inspect_err(|_| server.ports.close(opened.key))?;
    let peer = text::format(opened.peer);
    lock(&session.connections).insert(
        handle.clone(),
        Connection {
            key: opened.key,
            peer: peer.clone(),
            address: address.to_string(),
            port,
        },
    );
    Ok(json!({"connection_id": handle, "peer_id": peer}))
}

// The session's connections that are still connected.
fn connections_list(server: &Server, session: &Session) -> Json {
    let connections: Vec<Json> = lock(&session.connections)
        .iter()
        .filter(|(_, c)| server.ports.connected(c.key))
        .map(|(handle, c)| {
            json!({"connection_id": handle, "peer_id": c.peer, "address": c.address, "port": c.port, "state": "connected"})
        })
        .collect();
    json!({"connections": connections})
}

// The selection fields shared by invoke and check.
fn selection(r: &Request) -> Result<Selection, ApiError> {
    Ok(Selection {
        offering_id: r.text("offering_id")?.to_string(),
        service: r.text("service")?.to_string(),
        version: r.uint32("service_version")?,
        issuer: identity(r, "credit_issuer")?,
    })
}

// The definition of the selected offering, which must be the service and version the client named.
fn definition(
    server: &Server,
    key: u64,
    selection: &Selection,
    call: &Call,
) -> Result<Json, ApiError> {
    let definition = server.ports.definition(key, &selection.offering_id, call)?;
    let same = definition["service"] == selection.service.as_str()
        && definition["serviceVersion"].as_u64() == Some(u64::from(selection.version));
    if !same {
        return Err(ApiError::new(
            Code::TermsChanged,
            "the offering is not the named service and version",
        ));
    }
    Ok(definition)
}

// Decode arguments against `schema`, run `work` within the client's budget and release pins at the end.
fn spend<T>(
    server: &Server,
    session: &Session,
    arguments: &Json,
    schema: &Json,
    maximum: u64,
    work: impl FnOnce(crate::modules::services::value::Value) -> Result<T, ApiError>,
    price: impl Fn(&T) -> u64,
) -> Result<T, ApiError> {
    let decoded = values::decode(arguments, schema, &mut lock(&session.blobs))?;
    let outcome = server
        .budgets
        .reserve(&session.client, maximum)
        .and_then(|()| {
            let result = work(decoded.value);
            let settled = match &result {
                Ok(done) => Settled::Charged(price(done)),
                Err(error) if error.code == Code::OutcomeUnknown => Settled::Unknown,
                Err(_) => Settled::Nothing,
            };
            server.budgets.settle(&session.client, maximum, settled)?;
            result
        });
    let mut blobs = lock(&session.blobs);
    for handle in &decoded.pinned {
        blobs.unpin(handle);
    }
    outcome
}

// Invoke a provided offering within the issuer, the bound and the client's budget.
fn service_invoke(
    server: &Server,
    session: &Session,
    r: &Request,
    call: &Call,
) -> Result<Json, ApiError> {
    let key = connection(session, r)?.key;
    let selection = selection(r)?;
    let maximum = r.uint64("maximum_price")?;
    let arguments = r.field("arguments")?;
    let definition = definition(server, key, &selection, call)?;
    cancelled(call)?;
    let invoked = spend(
        server,
        session,
        arguments,
        &definition["input"],
        maximum,
        |input| server.ports.invoke(key, &selection, input, maximum, call),
        |done: &Invoked| {
            done.final_price
                .saturating_add(done.third_party.map_or(0, |t| t.transfer_fee))
        },
    )?;
    invoked_json(session, &r.id, &invoked)
}

// Check under a provided offering's remote check contract.
fn service_check(
    server: &Server,
    session: &Session,
    r: &Request,
    call: &Call,
) -> Result<Json, ApiError> {
    let key = connection(session, r)?.key;
    let selection = selection(r)?;
    let maximum = r.uint64("maximum_price")?;
    let definition = definition(server, key, &selection, call)?;
    let schema = definition
        .get("check")
        .map(|c| &c["input"])
        .filter(|s| s.is_object());
    let schema = schema.ok_or(ApiError::new(
        Code::Unsupported,
        "the service defines no remote check",
    ))?;
    cancelled(call)?;
    let checked = spend(
        server,
        session,
        r.field("arguments")?,
        schema,
        maximum,
        |arguments| {
            server
                .ports
                .check(key, &selection, arguments, maximum, call)
        },
        |done| done.final_price,
    )?;
    let check_result = values::encode(&checked.check_result, &mut lock(&session.blobs))?;
    Ok(json!({"check_result": check_result, "final_price": checked.final_price.to_string()}))
}

// Fulfil a wanted offering with an installed provider; this node earns, so no budget is spent.
fn service_offer(
    server: &Server,
    session: &Session,
    r: &Request,
    call: &Call,
) -> Result<Json, ApiError> {
    let key = connection(session, r)?.key;
    let offer = Offer {
        selection: selection(r)?,
        maximum_resource_price: r.uint64("maximum_resource_price")?,
    };
    cancelled(call)?;
    let invoked = server.ports.offer(key, &offer, call)?;
    invoked_json(session, &r.id, &invoked)
}

// The result of an invocation, with large values as blobs; a progress event reports the bytes they hold before the
// terminal response.
fn invoked_json(session: &Session, id: &str, invoked: &Invoked) -> Result<Json, ApiError> {
    let service_result = values::encode(&invoked.output, &mut lock(&session.blobs))?;
    let blob_bytes = blob_bytes(&service_result);
    if blob_bytes > 0 {
        session.send(&super::envelope::progress(id, "result", blob_bytes));
    }
    let mut result =
        json!({"service_result": service_result, "final_price": invoked.final_price.to_string()});
    if let Some(third) = invoked.third_party {
        result["transfer_fee"] = third.transfer_fee.to_string().into();
        result["settlement_state"] = if third.settled {
            "settled"
        } else {
            "unsettled"
        }
        .into();
    }
    Ok(result)
}

// The bytes held by the blob references in a result.
fn blob_bytes(value: &Json) -> u64 {
    match value {
        Json::Object(map) if map.contains_key("$blob") || map.contains_key("$textBlob") => map
            .get("length")
            .and_then(Json::as_str)
            .and_then(|n| n.parse().ok())
            .unwrap_or(0),
        Json::Object(map) => map.values().map(blob_bytes).sum(),
        Json::Array(items) => items.iter().map(blob_bytes).sum(),
        _ => 0,
    }
}

// The connection a request names in this session.
fn connection(session: &Session, r: &Request) -> Result<Connection, ApiError> {
    lock(&session.connections)
        .get(r.text("connection_id")?)
        .cloned()
        .ok_or_else(invalid_handle)
}

// `cancelled` when the client cancelled before the request reached a port.
fn cancelled(call: &Call) -> Result<(), ApiError> {
    if call.is_cancelled() {
        return Err(ApiError::new(
            Code::Cancelled,
            "the request was cancelled before any effect",
        ));
    }
    Ok(())
}

// A CR2SE ID field.
fn identity(
    r: &Request,
    name: &str,
) -> Result<crate::modules::identity::api::IdentityId, ApiError> {
    text::parse(r.text(name)?)
        .map_err(|_| ApiError::invalid("an identity field must be a canonical CR2SE ID"))
}

// A Base64 field of exactly `length` bytes.
fn exact(r: &Request, name: &str, length: usize) -> Result<Vec<u8>, ApiError> {
    let bytes = r.base64(name, length)?;
    if bytes.len() != length {
        return Err(ApiError::invalid("a bytes field has the wrong length"));
    }
    Ok(bytes)
}

// A Base64 field of exactly `N` bytes.
fn fixed<const N: usize>(r: &Request, name: &str) -> Result<[u8; N], ApiError> {
    exact(r, name, N)?
        .try_into()
        .map_err(|_| ApiError::invalid("a bytes field has the wrong length"))
}

// Whether `address` is an IP literal or a canonical DNS name (CR2SE Discovery section 4).
fn valid_address(address: &str) -> bool {
    if address.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    (1..=253).contains(&address.len()) && address.split('.').all(label)
}

// The error of a connection this session does not hold.
fn invalid_handle() -> ApiError {
    ApiError::new(
        Code::InvalidHandle,
        "the handle is not valid in this session",
    )
}

// A fresh opaque connection handle; without randomness none is made.
fn random_handle() -> Result<String, ApiError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| ApiError::new(Code::InternalError, "no randomness is available"))?;
    Ok(crate::modules::messaging::file_io::hex(&bytes))
}

#[cfg(test)]
#[path = "operations_tests.rs"]
mod tests;
