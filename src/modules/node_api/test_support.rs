//! A scripted fake of the node's ports and a harness that runs a real session over a socket pair.
use super::{
    budgets::{Allowance, Budgets},
    error::{ApiError, Code},
    limits::Limits,
    ports::*,
    session::Server,
    tokens,
};
use crate::modules::{identity::api::IdentityId, services::value::Value};
use serde_json::{Value as Json, json};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

/// The provider peer the fake connects to.
pub(crate) const PEER: IdentityId = IdentityId([2; 32]);

/// What the fake recorded.
#[derive(Default)]
pub(crate) struct Record {
    pub opened: Vec<Endpoint>,
    pub closed: Vec<u64>,
    pub invoked: Vec<(Selection, Value, u64)>,
    pub checked: Vec<(Value, u64)>,
    pub transfers: Vec<Transfer>,
    pub redeemed: Vec<(Vec<u8>, Option<[u8; 32]>)>,
}

/// Fake ports: an `echo` service whose input `{"text","delay","price","outcome"}` controls the reply.
#[derive(Default)]
pub(crate) struct Fake {
    pub record: Mutex<Record>,
}

/// The definition the fake serves for offering `echo`.
pub(crate) fn definition() -> Json {
    json!({"id":"echo","service":"org.example.echo","serviceVersion":1,"description":"Echo.",
        "input":{"type":"object","fields":{"text":{"type":"string"},"data":{"type":"bytes","optional":true},
            "delay":{"type":"uint32","optional":true},"price":{"type":"uint64","optional":true},
            "outcome":{"type":"string","optional":true}}},
        "output":{"type":"object","fields":{"text":{"type":"string"}}},
        "check":{"description":"Compare.","input":{"type":"object","fields":{"text":{"type":"string"}}},
            "output":{"type":"object","fields":{"outcome":{"type":"string"}}}}})
}

// A field of the fake's input object.
fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(fields) => fields.iter().find(|(n, _)| n == name).map(|(_, v)| v),
        _ => None,
    }
}

impl Ports for Fake {
    fn open(
        &self,
        endpoint: &Endpoint,
        expected: Option<IdentityId>,
        _: &Call,
    ) -> Result<Opened, ApiError> {
        if endpoint.address == "10.9.9.9" {
            return Err(ApiError::new(
                Code::NotAuthorized,
                "the destination is not allowed",
            ));
        }
        if expected.is_some_and(|e| e != PEER) {
            return Err(ApiError::new(
                Code::NotAuthorized,
                "the peer is another identity",
            ));
        }
        let mut record = self.record.lock().unwrap();
        record.opened.push(endpoint.clone());
        Ok(Opened {
            key: record.opened.len() as u64,
            peer: PEER,
        })
    }
    fn close(&self, key: u64) {
        self.record.lock().unwrap().closed.push(key);
    }
    fn connected(&self, key: u64) -> bool {
        !self.record.lock().unwrap().closed.contains(&key)
    }
    fn ping(&self, key: u64, _: &Call) -> bool {
        self.connected(key)
    }
    fn board(&self, _: u64, _: &Call) -> Result<Json, ApiError> {
        Ok(serde_json::from_str(
            r#"{"version":1,"providedServices":[{"id":"echo","price":18446744073709551615}]}"#,
        )
        .unwrap())
    }
    fn definition(&self, _: u64, offering: &str, _: &Call) -> Result<Json, ApiError> {
        if offering == "echo" {
            Ok(definition())
        } else {
            Err(ApiError::new(Code::NotAvailable, "no such offering"))
        }
    }
    fn invoke(
        &self,
        _: u64,
        selection: &Selection,
        input: Value,
        maximum: u64,
        call: &Call,
    ) -> Result<Invoked, ApiError> {
        self.record
            .lock()
            .unwrap()
            .invoked
            .push((selection.clone(), input.clone(), maximum));
        if let Some(Value::Uint32(ms)) = field(&input, "delay") {
            let until = std::time::Instant::now() + Duration::from_millis(u64::from(*ms));
            while std::time::Instant::now() < until {
                if call.is_cancelled() {
                    return Err(ApiError::new(Code::Cancelled, "cancelled"));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let price = match field(&input, "price") {
            Some(Value::Uint64(p)) => *p,
            _ => 1,
        };
        if price > maximum {
            return Err(ApiError::new(
                Code::PriceRejected,
                "the quote is above the bound",
            ));
        }
        let third_party = match field(&input, "outcome") {
            Some(Value::String(o)) if o == "unknown" => {
                return Err(ApiError::new(Code::OutcomeUnknown, "unknown"));
            }
            Some(Value::String(o)) if o == "unsettled" => Some(ThirdParty {
                transfer_fee: 2,
                settled: false,
            }),
            Some(Value::String(o)) if o == "settled" => Some(ThirdParty {
                transfer_fee: 2,
                settled: true,
            }),
            _ => None,
        };
        let text = field(&input, "text")
            .cloned()
            .unwrap_or(Value::String(String::new()));
        Ok(Invoked {
            output: Value::Object(vec![("text".into(), text)]),
            final_price: price,
            third_party,
        })
    }
    fn check(
        &self,
        _: u64,
        _: &Selection,
        arguments: Value,
        maximum: u64,
        _: &Call,
    ) -> Result<Checked, ApiError> {
        self.record
            .lock()
            .unwrap()
            .checked
            .push((arguments, maximum));
        Ok(Checked {
            check_result: Value::Object(vec![("outcome".into(), Value::String("pass".into()))]),
            final_price: 0,
        })
    }
    fn offer(&self, _: u64, offer: &Offer, _: &Call) -> Result<Invoked, ApiError> {
        if offer.selection.service != "org.example.echo" {
            return Err(ApiError::new(Code::Unsupported, "no installed provider"));
        }
        Ok(Invoked {
            output: Value::Object(vec![]),
            final_price: offer.maximum_resource_price,
            third_party: None,
        })
    }
    fn balance(&self, _: u64, _: &Call) -> Result<u64, ApiError> {
        Ok(u64::MAX)
    }
    fn transfer(&self, _: u64, transfer: &Transfer, _: &Call) -> Result<Json, ApiError> {
        self.record.lock().unwrap().transfers.push(transfer.clone());
        Ok(json!({"transfer_id": "AAAAAAAAAAAAAAAAAAAAAA==", "fee": "1"}))
    }
    fn transfer_get(&self, _: u64, _: IdentityId, _: [u8; 16], _: &Call) -> Result<Json, ApiError> {
        Ok(json!({"state": "completed"}))
    }
    fn redeem(
        &self,
        _: u64,
        envelope: &[u8],
        expected: Option<[u8; 32]>,
        _: &Call,
    ) -> Result<Redeemed, ApiError> {
        self.record
            .lock()
            .unwrap()
            .redeemed
            .push((envelope.to_vec(), expected));
        Ok(Redeemed {
            claim_id: expected.unwrap_or([5; 32]),
            amount: 9,
        })
    }
}

/// A server over the fake with one client `ui` (allowance 10, at most 6 per request) and its token.
pub(crate) struct Harness {
    pub server: Arc<Server>,
    pub fake: Arc<Fake>,
    pub token: String,
    pub dir: PathBuf,
}

impl Harness {
    /// A fresh harness named `name` with `limits`.
    pub(crate) fn new(name: &str, limits: Limits) -> Self {
        let dir =
            std::env::temp_dir().join(format!("talksphere-api-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clients = dir.join("clients.json");
        tokens::create(&clients, "ui", &dir.join("ui.token")).unwrap();
        let token = std::fs::read_to_string(dir.join("ui.token"))
            .unwrap()
            .trim_end()
            .to_string();
        let fake = Arc::new(Fake::default());
        let budgets = Budgets::volatile(BTreeMap::from([(
            "ui".into(),
            Allowance {
                spending: 10,
                per_request: 6,
            },
        )]));
        let server = Arc::new(Server::new(
            fake.clone(),
            limits,
            clients,
            Arc::new(budgets),
            dir.join("blobs"),
            Duration::from_secs(10),
        ));
        Self {
            server,
            fake,
            token,
            dir,
        }
    }

    /// Connect a client whose session is served on its own thread.
    pub(crate) fn connect(&self) -> Client {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = self.server.clone();
        let writer = theirs.try_clone().unwrap();
        let worker = std::thread::spawn(move || server.serve(theirs, writer));
        ours.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        Client {
            reader: BufReader::new(ours.try_clone().unwrap()),
            stream: ours,
            worker: Some(worker),
        }
    }

    /// Connect and open a session with the right token.
    pub(crate) fn open(&self) -> Client {
        let mut client = self.connect();
        let opened = client
            .call(&json!({"id":"open","operation":"session.open","version":1,"token":self.token}));
        assert_eq!(opened["ok"], true, "{opened}");
        client
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The client end of a session.
pub(crate) struct Client {
    pub stream: UnixStream,
    reader: BufReader<UnixStream>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Client {
    /// Send raw bytes.
    pub(crate) fn send_raw(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    /// Send one message.
    pub(crate) fn send(&mut self, message: &Json) {
        let mut line = message.to_string().into_bytes();
        line.push(b'\n');
        self.send_raw(&line);
    }

    /// The next line, or `None` when the session closed.
    pub(crate) fn next(&mut self) -> Option<Json> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(serde_json::from_str(&line).unwrap()),
        }
    }

    /// Send one request and return its terminal response, skipping progress events.
    pub(crate) fn call(&mut self, message: &Json) -> Json {
        self.send(message);
        loop {
            let line = self.next().expect("the session closed");
            if line.get("event").is_none() {
                return line;
            }
        }
    }

    /// Close the client side and wait until the session has ended.
    pub(crate) fn hang_up(mut self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }

    /// Whether the session closed: the next read finds the end of the stream.
    pub(crate) fn closed(&mut self) -> bool {
        self.next().is_none()
    }
}
