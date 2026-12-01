//! One client session: opening, concurrent dispatch, correlation and cleanup (CR2SE Node API sections on connection,
//! framing and lifecycle).
//!
//! Callers: the node's loopback listener, once per accepted connection, and tests over socket pairs. Nothing but
//! `session.open` is answered until it succeeds with version 1 and a token that matches a configured client; a wrong
//! version gets `unsupported_version` and a wrong token a generic `not_authorized`, and either closes the session.
//! Afterwards each valid request runs on its own thread, at most `in_flight` at once, and its single terminal response is
//! written whenever it finishes, so responses may come out of order. Framing failures, invalid envelopes and a duplicate
//! active ID close the session. When the session ends, every running request is told to cancel, the node waits for them
//! and then deletes the session's blobs; committed effects stay.
use super::{
    blobs::{Blobs, NodeQuota},
    budgets::Budgets,
    envelope::{self, Request},
    error::Code,
    framing::{self, LineDecoder},
    limits::{Limits, MAXIMUM_CHUNK_BYTES, MAXIMUM_MESSAGE_BYTES, VERSION},
    operations,
    ports::Ports,
    tokens::{self, Attempts},
};
use serde_json::json;
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// What every session of one node shares.
pub struct Server {
    /// The node's ports.
    pub ports: Arc<dyn Ports>,
    /// Resource bounds.
    pub limits: Limits,
    /// The client list holding token hashes.
    pub clients: PathBuf,
    /// Client spending budgets.
    pub budgets: Arc<Budgets>,
    /// Directory under which each session gets its own blob directory.
    pub blob_root: PathBuf,
    /// Blob bytes reserved by every session.
    pub quota: Arc<NodeQuota>,
    /// How long a port call may take.
    pub request_timeout: Duration,
    attempts: Mutex<Attempts>,
    sessions: AtomicU64,
}

impl Server {
    /// Shared state for the sessions of one listener.
    pub fn new(
        ports: Arc<dyn Ports>,
        limits: Limits,
        clients: PathBuf,
        budgets: Arc<Budgets>,
        blob_root: PathBuf,
        request_timeout: Duration,
    ) -> Self {
        Self {
            ports,
            limits,
            clients,
            budgets,
            blob_root,
            quota: Arc::default(),
            request_timeout,
            attempts: Mutex::new(Attempts::new()),
            sessions: AtomicU64::new(0),
        }
    }

    /// Serve one session until the client leaves or it must close. `reader` and `writer` are the two halves of the
    /// client's connection.
    pub fn serve(self: &Arc<Self>, mut reader: impl Read, writer: impl Write + Send + 'static) {
        tracing::debug!("A Node API client connected");
        let writer = Arc::new(Mutex::new(writer));
        let mut decoder = LineDecoder::new();
        let mut buffer = vec![0u8; 16 * 1024];
        let mut session: Option<Arc<Session>> = None;
        let mut workers = Vec::new();
        'read: loop {
            let count = match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(count) => count,
            };
            let Ok(lines) = decoder.push(&buffer[..count]) else {
                tracing::debug!("A Node API message exceeded the size limit; the session closes");
                break;
            };
            for line in lines {
                let Some(request) = framing::parse(&line).ok().and_then(Request::parse) else {
                    tracing::debug!("A malformed Node API message closes the session");
                    break 'read;
                };
                let Some(open) = &session else {
                    match self.open(&request, &writer) {
                        Some(opened) => {
                            session = Some(opened);
                            continue;
                        }
                        None => break 'read,
                    }
                };
                match open.admit(&request) {
                    Admission::Duplicate => {
                        tracing::debug!(
                            "A duplicate active Node API request ID closes the session"
                        );
                        break 'read;
                    }
                    Admission::Busy => {
                        let refusal = super::ApiError::new(
                            Code::ResourceLimit,
                            "too many requests are in flight",
                        );
                        open.send(&envelope::error(&request.id, refusal));
                    }
                    Admission::Admitted(cancelled) => {
                        let (server, open) = (self.clone(), open.clone());
                        workers.push(std::thread::spawn(move || {
                            open.run(&server, &request, cancelled)
                        }));
                    }
                }
                workers.retain(|w| !w.is_finished());
            }
        }
        // From here on nothing more is written: a session that closes owes no further response.
        if let Some(open) = &session {
            open.closed.store(true, Ordering::SeqCst);
            open.cancel_all();
        }
        for worker in workers {
            let _ = worker.join();
        }
        // Connections the session opened end with it; its blobs are deleted when the last reference goes.
        if let Some(open) = &session {
            for connection in lock(&open.connections).values() {
                self.ports.close(connection.key);
            }
        }
        tracing::debug!("A Node API session ended");
    }

    // Answer the first request: only a version 1 `session.open` with a matching token opens the session.
    fn open<W: Write + Send + 'static>(
        self: &Arc<Self>,
        request: &Request,
        writer: &Arc<Mutex<W>>,
    ) -> Option<Arc<Session>> {
        let refuse = |code| {
            let _ = lock(writer).write_all(&envelope::refusal(Some(&request.id), code));
            None
        };
        if request.operation != "session.open" {
            return refuse(Code::NotAuthorized);
        }
        if request.fields.get("version").and_then(|v| v.as_u64()) != Some(VERSION) {
            return refuse(Code::UnsupportedVersion);
        }
        let wait = lock(&self.attempts).wait(Instant::now());
        std::thread::sleep(wait);
        let client = request
            .fields
            .get("token")
            .and_then(|t| t.as_str())
            .and_then(|t| tokens::match_token(&self.clients, t));
        let Some(client) = client else {
            lock(&self.attempts).failed(Instant::now());
            tracing::warn!("A Node API session was refused: the token matches no client");
            return refuse(Code::NotAuthorized);
        };
        lock(&self.attempts).succeeded();
        let number = self.sessions.fetch_add(1, Ordering::SeqCst);
        let directory = self
            .blob_root
            .join(format!("{}-{number}", std::process::id()));
        let Ok(blobs) = Blobs::new(&directory, self.limits, self.quota.clone()) else {
            return refuse(Code::NotAuthorized);
        };
        let writer: Arc<Mutex<dyn Write + Send>> = writer.clone();
        let session = Arc::new(Session {
            client: client.clone(),
            writer,
            blobs: Mutex::new(blobs),
            active: Mutex::new(HashMap::new()),
            connections: Mutex::new(HashMap::new()),
            in_flight: self.limits.in_flight,
            closed: AtomicBool::new(false),
        });
        tracing::info!(client = %client, "A Node API session opened");
        session.send(&envelope::ok(
            &request.id,
            json!({
                "version": VERSION, "maximum_message_bytes": MAXIMUM_MESSAGE_BYTES,
                "maximum_chunk_bytes": MAXIMUM_CHUNK_BYTES,
                "maximum_blob_bytes": self.limits.maximum_blob_bytes.to_string(),
            }),
        ));
        Some(session)
    }
}

/// A connection one session opened.
#[derive(Debug, Clone)]
pub struct Connection {
    /// The port's key.
    pub key: u64,
    /// The authenticated peer, as its CR2SE ID text.
    pub peer: String,
    /// The address the client gave.
    pub address: String,
    /// The port the client gave.
    pub port: u16,
}

/// The state of one open session.
pub struct Session {
    /// The client the session belongs to.
    pub client: String,
    writer: Arc<Mutex<dyn Write + Send>>,
    /// The session's blobs.
    pub blobs: Mutex<Blobs>,
    active: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// The session's connections, by handle.
    pub connections: Mutex<HashMap<String, Connection>>,
    in_flight: usize,
    closed: AtomicBool,
}

enum Admission {
    Admitted(Arc<AtomicBool>),
    Duplicate,
    Busy,
}

impl Session {
    /// Write one complete line unless the session is closing; a client that is gone is ignored, because its session is
    /// ending anyway.
    pub fn send(&self, line: &[u8]) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let mut writer = lock(&self.writer);
        let _ = writer.write_all(line).and_then(|()| writer.flush());
    }

    /// Ask the active request `id` to cancel; whether it was active.
    pub fn cancel(&self, id: &str) -> bool {
        lock(&self.active)
            .get(id)
            .inspect(|flag| flag.store(true, Ordering::SeqCst))
            .is_some()
    }

    // Register a request as active.
    fn admit(&self, request: &Request) -> Admission {
        let mut active = lock(&self.active);
        if active.contains_key(&request.id) {
            return Admission::Duplicate;
        }
        if active.len() >= self.in_flight {
            return Admission::Busy;
        }
        let flag = Arc::new(AtomicBool::new(false));
        active.insert(request.id.clone(), flag.clone());
        Admission::Admitted(flag)
    }

    // Run one request and send its terminal response.
    fn run(self: &Arc<Self>, server: &Arc<Server>, request: &Request, cancelled: Arc<AtomicBool>) {
        let line = match operations::execute(server, self, request, cancelled) {
            Ok(result) => envelope::ok(&request.id, result),
            Err(error) => envelope::error(&request.id, error),
        };
        // The ID is released before the response is written: a client may reuse it as soon as it reads the response.
        lock(&self.active).remove(&request.id);
        self.send(&line);
    }

    // Tell every running request to cancel.
    fn cancel_all(&self) {
        for flag in lock(&self.active).values() {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

/// Lock a mutex even after a panic elsewhere; every state change here is complete before it is visible.
pub fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
