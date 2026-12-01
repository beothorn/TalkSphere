//! The Node API's loopback TCP listener.
//!
//! Callers: [`super::start`], once the node is ready. It accepts connections on the configured loopback address and
//! serves each as one session on its own thread, at most `sessions` at once; an extra connection is closed at once.
//! Loopback alone authorizes nothing: every session must still present a client token. Dropping the listener stops
//! accepting, shuts down every open session's socket so its reads end, and waits for the sessions to finish; durable
//! effects of their requests stay.
use crate::modules::node_api::session::Server;
use std::{
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

/// Delay between accept polls, bounding how quickly a stop is noticed.
const ACCEPT_POLL: Duration = Duration::from_millis(20);

/// A running listener; dropping it stops every session.
pub struct Listener {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    open: Arc<Mutex<Vec<TcpStream>>>,
    acceptor: Option<JoinHandle<()>>,
}

impl Listener {
    /// Listen on `address` and serve sessions through `server`, at most `sessions` at once.
    /// # Errors
    /// A message when the address cannot be bound.
    pub fn start(
        address: SocketAddr,
        server: Arc<Server>,
        sessions: usize,
    ) -> Result<Self, String> {
        tracing::trace!("Starting the Node API listener");
        let listener = TcpListener::bind(address)
            .map_err(|_| "the Node API address could not be bound".to_string())?;
        let address = listener
            .local_addr()
            .map_err(|_| "the Node API address is unknown".to_string())?;
        listener
            .set_nonblocking(true)
            .map_err(|_| "the Node API listener could not be configured".to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let open: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
        let acceptor = {
            let (stop, open) = (stop.clone(), open.clone());
            std::thread::Builder::new()
                .name("node-api-accept".into())
                .spawn(move || accept(&listener, &server, sessions, &stop, &open))
                .map_err(|_| "the Node API listener could not be started".to_string())?
        };
        tracing::info!(%address, "The Node API is listening on loopback");
        Ok(Self {
            address,
            stop,
            open,
            acceptor: Some(acceptor),
        })
    }

    /// The bound address.
    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Listener {
    // Stop accepting, end every session's reads and wait for the sessions.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for stream in self.open.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }
    }
}

// Accept until stopped, serving each connection on its own thread.
fn accept(
    listener: &TcpListener,
    server: &Arc<Server>,
    sessions: usize,
    stop: &AtomicBool,
    open: &Arc<Mutex<Vec<TcpStream>>>,
) {
    let mut workers: Vec<JoinHandle<()>> = Vec::new();
    while !stop.load(Ordering::SeqCst) {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(ACCEPT_POLL);
            continue;
        };
        workers.retain(|w| !w.is_finished());
        let (Ok(reader), Ok(writer), Ok(handle)) =
            (stream.try_clone(), stream.try_clone(), stream.try_clone())
        else {
            continue;
        };
        if workers.len() >= sessions || stream.set_nonblocking(false).is_err() {
            tracing::debug!("A Node API connection was closed: the session limit is reached");
            let _ = stream.shutdown(Shutdown::Both);
            continue;
        }
        open.lock().unwrap_or_else(|e| e.into_inner()).push(handle);
        let (server, open) = (server.clone(), open.clone());
        let peer = stream.peer_addr().ok();
        workers.push(std::thread::spawn(move || {
            server.serve(reader, writer);
            open.lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|s| s.peer_addr().ok() != peer);
            drop(stream);
        }));
    }
    for worker in workers {
        let _ = worker.join();
    }
}
