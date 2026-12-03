//! Thread-safe channel from local control workers to the single-threaded node loop.
//!
//! Callers: control command handlers. The loop owns Transport and the Peer Protocol
//! bridge, so workers never touch them: they send a [`Command`] and block on a bounded
//! reply. Every wait has a deadline, so a worker cannot hang the node on a lost reply.
use super::peers::Peers;
use crate::{
    composition::server::pump::Signal,
    modules::{
        identity::api::IdentityId,
        peer_protocol::{engine::bridge::Factory, engine::endpoint::cache::PeerCache},
        transport::handles::{ConnectionHandle, StreamHandle},
    },
};
use std::{
    collections::BTreeMap,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        mpsc::{Sender, SyncSender, channel, sync_channel},
    },
    time::Duration,
};

/// A request a worker asks the node loop to perform.
pub enum Command {
    /// Open an outgoing connection, pinned to the expected peer when one is given; the reply arrives after
    /// authentication.
    Connect {
        /// Remote endpoint.
        address: SocketAddr,
        /// Identity the handshake must prove, or `None` to learn it from the handshake.
        peer: Option<IdentityId>,
        /// Receives the authenticated connection or a failure description.
        reply: SyncSender<Result<ConnectionHandle, String>>,
    },
    /// Open one locally authorized exchange on an authenticated connection.
    Open {
        /// Authenticated connection to use.
        connection: ConnectionHandle,
        /// One consumed local intent bound to its completion channel.
        factory: Arc<dyn Factory>,
        /// Receives the admitted stream or a refusal; the exchange outcome arrives on the plan's own channel.
        reply: SyncSender<Result<StreamHandle, String>>,
    },
    /// Send Transport CANCEL for an exchange a local caller gave up on.
    Cancel {
        /// The stream `Open` admitted.
        stream: StreamHandle,
    },
    /// Start a graceful drain of a connection.
    Close {
        /// The connection to drain.
        connection: ConnectionHandle,
    },
    /// Ping a connection; the reply says whether its pong arrived in time.
    Ping {
        /// The connection to ping.
        connection: ConnectionHandle,
        /// How long the peer has to answer.
        timeout: Duration,
        /// Receives whether the matching pong arrived.
        reply: SyncSender<bool>,
    },
}

/// One authenticated outgoing connection and the direct metadata cache fetched over it.
#[derive(Clone)]
pub struct Session {
    /// Local authority over the connection instance.
    pub connection: ConnectionHandle,
    /// Direct-publisher cache for this peer's Board and definition; `None` until fetched.
    pub cache: Option<Arc<PeerCache>>,
}

/// Worker-side handle: command queue, loop wake-up and the reusable sessions per peer.
#[derive(Clone)]
pub struct Link {
    commands: Sender<Command>,
    signal: Signal,
    sessions: Arc<Mutex<BTreeMap<IdentityId, Session>>>,
    peers: Peers,
    pings: Arc<Mutex<Vec<Waiting>>>,
}

// A ping a worker waits for: the connection, the token and where its result goes.
type Waiting = (
    crate::modules::transport::handles::ConnectionId,
    [u8; 8],
    SyncSender<bool>,
);

impl Link {
    /// Create the link and the receiver the node loop drains.
    pub fn new(signal: Signal) -> (Self, std::sync::mpsc::Receiver<Command>) {
        tracing::trace!("Creating the node command link");
        let (commands, receiver) = channel();
        (
            Self {
                commands,
                signal,
                sessions: Arc::new(Mutex::new(BTreeMap::new())),
                peers: Peers::new(),
                pings: Arc::default(),
            },
            receiver,
        )
    }

    /// Return a live session for `peer`: an existing one, else the newest live authenticated connection
    /// to that peer whichever side opened it (so an outbound-only client can be called), else a new
    /// connection to `address` when one is given.
    /// # Errors
    /// The peer has no live connection and no address, the node is stopping, or the connection fails or
    /// does not authenticate within `timeout`.
    pub fn connect(
        &self,
        peer: IdentityId,
        address: Option<SocketAddr>,
        timeout: Duration,
    ) -> Result<Session, String> {
        tracing::trace!("Resolving a session to a peer");
        if let Some(session) = self.session(peer) {
            return Ok(session);
        }
        if let Some(connection) = self.peers.connection_to(peer) {
            return Ok(self.remember(
                peer,
                Session {
                    connection,
                    cache: None,
                },
            ));
        }
        let address =
            address.ok_or_else(|| "the peer has no live connection or address".to_string())?;
        let (reply, receiver) = sync_channel(1);
        self.send(Command::Connect {
            address,
            peer: Some(peer),
            reply,
        })?;
        let connection = receiver
            .recv_timeout(timeout)
            .map_err(|_| "connection did not authenticate in time".to_string())??;
        Ok(self.remember(
            peer,
            Session {
                connection,
                cache: None,
            },
        ))
    }

    /// Connect to `address`, proving `expected` when given and otherwise accepting whichever identity authenticates,
    /// and return the authenticated peer with its session.
    /// # Errors
    /// As [`Link::connect`], and when the authenticated peer cannot be determined.
    pub fn connect_to(
        &self,
        address: SocketAddr,
        expected: Option<IdentityId>,
        timeout: Duration,
    ) -> Result<(IdentityId, Session), String> {
        tracing::trace!("Connecting to an endpoint for a local client");
        if let Some(peer) = expected {
            return self
                .connect(peer, Some(address), timeout)
                .map(|s| (peer, s));
        }
        let (reply, receiver) = sync_channel(1);
        self.send(Command::Connect {
            address,
            peer: None,
            reply,
        })?;
        let connection = receiver
            .recv_timeout(timeout)
            .map_err(|_| "connection did not authenticate in time".to_string())??;
        let peer = self
            .peers
            .peer_of(connection.id())
            .ok_or_else(|| "the authenticated peer is unknown".to_string())?;
        let session = Session {
            connection,
            cache: None,
        };
        Ok((peer, self.remember(peer, session)))
    }

    /// Start a graceful drain of `connection`; a stopping node ignores it.
    pub fn close(&self, connection: &ConnectionHandle) {
        tracing::trace!("Asking the node loop to drain a connection");
        let _ = self.send(Command::Close {
            connection: connection.clone(),
        });
    }

    /// Whether `connection` answers a ping within `timeout`; any failure or another connection's pong is `false`.
    pub fn ping(&self, connection: &ConnectionHandle, timeout: Duration) -> bool {
        tracing::trace!("Pinging a connection through the node loop");
        let (reply, receiver) = sync_channel(1);
        if self
            .send(Command::Ping {
                connection: connection.clone(),
                timeout,
                reply,
            })
            .is_err()
        {
            return false;
        }
        receiver
            .recv_timeout(timeout + Duration::from_secs(1))
            .unwrap_or(false)
    }

    /// Remember a ping the loop sent; called only by the node loop.
    pub fn ping_sent(
        &self,
        connection: crate::modules::transport::handles::ConnectionId,
        token: [u8; 8],
        reply: SyncSender<bool>,
    ) {
        if let Ok(mut pings) = self.pings.lock() {
            pings.push((connection, token, reply));
        }
    }

    /// Deliver a finished ping to the worker waiting for exactly that connection and token; whether one was.
    pub fn ping_finished(
        &self,
        connection: &crate::modules::transport::handles::ConnectionId,
        token: [u8; 8],
        answered: bool,
    ) -> bool {
        let Ok(mut pings) = self.pings.lock() else {
            return false;
        };
        let Some(index) = pings
            .iter()
            .position(|(c, t, _)| c == connection && *t == token)
        else {
            return false;
        };
        let (_, _, reply) = pings.remove(index);
        let _ = reply.send(answered);
        true
    }

    /// Open an exchange for a prepared plan on `connection` and return its stream, which `cancel` accepts.
    /// # Errors
    /// The node is stopping, the connection is gone or admission is refused.
    pub fn open(
        &self,
        connection: &ConnectionHandle,
        factory: Arc<dyn Factory>,
        timeout: Duration,
    ) -> Result<StreamHandle, String> {
        tracing::trace!("Opening a local exchange through the node loop");
        let (reply, receiver) = sync_channel(1);
        self.send(Command::Open {
            connection: connection.clone(),
            factory,
            reply,
        })?;
        receiver
            .recv_timeout(timeout)
            .map_err(|_| "the node did not admit the exchange in time".to_string())?
    }

    /// Ask the loop to send Transport CANCEL for an exchange `open` admitted.
    ///
    /// The exchange's handler still reports its completion on the plan's channel; a cancel
    /// does not undo work the peer already accepted. Nothing is returned beyond queueing.
    /// # Errors
    /// The node is stopping.
    pub fn cancel(&self, stream: &StreamHandle) -> Result<(), String> {
        tracing::trace!("Asking the node loop to cancel a local exchange");
        self.send(Command::Cancel {
            stream: stream.clone(),
        })
    }

    /// Retain the metadata cache fetched for a peer's current session.
    pub fn retain_cache(&self, peer: IdentityId, cache: Arc<PeerCache>) {
        tracing::trace!("Retaining a peer metadata cache on its session");
        if let Ok(mut sessions) = self.sessions.lock()
            && let Some(session) = sessions.get_mut(&peer)
        {
            session.cache = Some(cache);
        }
    }

    /// The registry of authenticated live connections, whichever side opened them.
    pub fn peers(&self) -> &Peers {
        tracing::trace!("Reading the live peer registry");
        &self.peers
    }

    /// Forget sessions and the live record of a closed connection; called only by the node loop.
    pub fn closed(&self, connection: &crate::modules::transport::handles::ConnectionId) {
        tracing::trace!("Dropping sessions of a closed connection");
        self.peers.remove(connection);
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.retain(|_, session| session.connection.id() != connection);
        }
    }

    /// Forget one peer's session so the next request reconnects.
    pub fn forget(&self, peer: IdentityId) {
        tracing::trace!("Forgetting a peer session");
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(&peer);
        }
    }

    // Store a session for reuse and return it; a poisoned table still serves the caller this session.
    fn remember(&self, peer: IdentityId, session: Session) -> Session {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.insert(peer, session.clone());
        }
        session
    }

    // Read one stored session without holding the lock across a wait.
    fn session(&self, peer: IdentityId) -> Option<Session> {
        tracing::trace!("Reading a stored peer session");
        self.sessions.lock().ok()?.get(&peer).cloned()
    }

    // Queue a command and wake the loop; a stopped loop makes the receiver disappear.
    fn send(&self, command: Command) -> Result<(), String> {
        tracing::trace!("Queueing a node command");
        if self.signal.stopping() {
            return Err("the node is stopping".into());
        }
        self.commands
            .send(command)
            .map_err(|_| "the node is stopping".to_string())?;
        self.signal.notify();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // A command reaches the loop side and the reply it sends comes back to the waiting worker.
    #[test]
    fn open_is_answered_by_the_loop() {
        let signal = Signal::default();
        let (link, commands) = Link::new(signal.clone());
        let connection = ConnectionHandle::new();
        let thread = std::thread::spawn({
            let link = link.clone();
            let connection = connection.clone();
            move || {
                struct Never;
                impl Factory for Never {
                    fn open(
                        &self,
                        _: crate::modules::peer_protocol::engine::bridge::Scope,
                        _: crate::modules::peer_protocol::exchange::Direction,
                        _: &mut crate::modules::peer_protocol::engine::bridge::Output,
                    ) -> Result<
                        Box<dyn crate::modules::peer_protocol::engine::bridge::Handler>,
                        crate::modules::peer_protocol::Error,
                    > {
                        Err(crate::modules::peer_protocol::Error::Unavailable)
                    }
                }
                link.open(&connection, Arc::new(Never), Duration::from_secs(5))
            }
        });
        let Command::Open { reply, .. } = commands.recv_timeout(Duration::from_secs(5)).unwrap()
        else {
            panic!("expected an open command");
        };
        let stream = StreamHandle::new(
            &connection,
            &crate::modules::transport::handles::StreamOwner::new(),
            std::num::NonZeroU32::new(1).unwrap(),
        );
        reply.send(Ok(stream.clone())).unwrap();
        assert_eq!(thread.join().unwrap().unwrap(), stream);
        link.cancel(&stream).unwrap();
        let Command::Cancel { stream: cancelled } =
            commands.recv_timeout(Duration::from_secs(5)).unwrap()
        else {
            panic!("expected a cancel command");
        };
        assert_eq!(cancelled, stream);
    }
    // A worker gets a prompt error, not a hang, when the loop never answers or is stopping.
    #[test]
    fn unanswered_and_stopping_requests_fail_promptly() {
        let signal = Signal::default();
        let (link, _commands) = Link::new(signal.clone());
        let peer = IdentityId([1; 32]);
        let address: SocketAddr = "127.0.0.1:9".parse().unwrap();
        assert!(
            link.connect(peer, Some(address), Duration::from_millis(50))
                .is_err()
        );
        signal.shutdown();
        assert_eq!(
            link.connect(peer, Some(address), Duration::from_millis(50))
                .err()
                .unwrap(),
            "the node is stopping"
        );
        let (link, commands) = Link::new(Signal::default());
        drop(commands);
        assert!(
            link.connect(peer, Some(address), Duration::from_millis(50))
                .is_err()
        );
    }
    // Closing a connection forgets exactly its sessions.
    #[test]
    fn closed_connections_drop_their_sessions() {
        let (link, _commands) = Link::new(Signal::default());
        let connection = ConnectionHandle::new();
        link.sessions.lock().unwrap().insert(
            IdentityId([1; 32]),
            Session {
                connection: connection.clone(),
                cache: None,
            },
        );
        link.closed(connection.id());
        assert!(link.session(IdentityId([1; 32])).is_none());
    }

    // Closing a connection also removes it from the live registry, even without a session.
    #[test]
    fn closed_connections_leave_the_live_registry() {
        use crate::modules::transport::{
            api::{ConnectionRole, PeerContext},
            ports::identity::IdentityId as WireId,
        };
        let (link, _commands) = Link::new(Signal::default());
        let connection = ConnectionHandle::new();
        let context = PeerContext {
            connection: connection.id().clone(),
            role: ConnectionRole::Acceptor,
            local_identity: WireId([9; 32]),
            peer_identity: WireId([1; 32]),
        };
        assert!(link.peers().add(&context, connection.clone()));
        assert_eq!(link.peers().count_for(IdentityId([1; 32])), 1);
        link.closed(connection.id());
        assert_eq!(link.peers().count(), 0);
    }
}
