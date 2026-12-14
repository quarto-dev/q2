//! Host side of the tunnel: iroh `Router` accept loop → token check →
//! TCP splice onto the local preview server.

use hashlink::LinkedHashMap;
use std::collections::HashMap;
use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::endpoint::{Accepting, Connection, RecvStream, SendStream, VarInt};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, SecretKey, Watcher};
use subtle::ConstantTimeEq;
use tokio::net::TcpStream;

use crate::{
    ALPN, ERROR_CODE_SESSION_ENDED, ERROR_CODE_UNAUTHORIZED, EndpointPreset, PreviewShareTicket,
    TOKEN_LEN, TunnelError,
};

/// How long a freshly accepted stream may take to present its token.
const TOKEN_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// How long to wait for the endpoint to come "online" (relay contact) with
/// the production preset before proceeding without one. Matches iroh's
/// (private) net-report budget; do NOT use `iroh::NET_REPORT_TIMEOUT`,
/// which is a bare `u64` docs constant, not a `Duration`.
const ONLINE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long to wait for a freshly bound endpoint to report at least one
/// dialable address.
const ADDR_TIMEOUT: Duration = Duration::from_secs(10);

/// QUIC application error code for "the local target refused a connection".
const ERROR_CODE_TARGET_UNAVAILABLE: u32 = 2;

/// Configuration for [`TunnelHost::spawn`].
///
/// The defaults are the production posture (n0 preset, random identity,
/// random token, default UDP binds). The overrides exist for hermetic tests
/// — a fixed identity + token + UDP port lets a test restart the host and
/// exercise the client's re-dial path against an unchanged ticket.
#[derive(Default)]
pub struct TunnelHostConfig {
    /// Endpoint environment (production n0 vs. hermetic loopback).
    pub preset: EndpointPreset,
    /// Fixed endpoint identity; `None` generates a fresh one.
    pub secret_key: Option<SecretKey>,
    /// Fixed session token; `None` generates a random one.
    pub token: Option<[u8; TOKEN_LEN]>,
    /// Fixed UDP bind address; `None` uses the preset's default binds.
    pub bind_addr: Option<SocketAddr>,
}

impl fmt::Debug for TunnelHostConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TunnelHostConfig")
            .field("preset", &self.preset)
            .field(
                "secret_key",
                &self.secret_key.as_ref().map(|_| "[redacted]"),
            )
            .field("token", &self.token.as_ref().map(|_| "[redacted]"))
            .field("bind_addr", &self.bind_addr)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelGuestEvent {
    Joined { label: String, connected: usize },
    Left { label: String, connected: usize },
}

#[derive(Debug)]
struct ConnectionRegistry {
    state: Mutex<ConnectionRegistryState>,
    events: tokio::sync::mpsc::UnboundedSender<TunnelGuestEvent>,
}

#[derive(Debug, Default)]
struct ConnectionRegistryState {
    closing: bool,
    connections: LinkedHashMap<usize, RegisteredConnection>,
    peers: HashMap<iroh::EndpointId, PeerState>,
    guest_count: usize,
}

#[derive(Debug)]
struct RegisteredConnection {
    connection: Connection,
    remote: iroh::EndpointId,
    authorized: bool,
}

#[derive(Debug)]
struct PeerState {
    label: String,
    authorized: usize,
}

impl ConnectionRegistry {
    fn new() -> (
        Arc<Self>,
        tokio::sync::mpsc::UnboundedReceiver<TunnelGuestEvent>,
    ) {
        let (events, receiver) = tokio::sync::mpsc::unbounded_channel();
        (
            Arc::new(Self {
                state: Mutex::new(ConnectionRegistryState::default()),
                events,
            }),
            receiver,
        )
    }

    fn register(&self, connection: Connection) {
        let id = connection.stable_id();
        let remote = connection.remote_id();
        let mut state = self.state.lock().expect("connection registry lock");
        if state.closing {
            close_session(&connection);
        }
        state
            .connections
            .entry(id)
            .or_insert_with(|| RegisteredConnection {
                connection,
                remote,
                authorized: false,
            });
    }

    fn registration(self: &Arc<Self>, connection: &Connection) -> ConnectionRegistration {
        ConnectionRegistration {
            id: connection.stable_id(),
            registry: self.clone(),
        }
    }

    fn authorize(&self, id: usize) {
        let mut state = self.state.lock().expect("connection registry lock");
        if state.closing {
            return;
        }
        let Some(connection) = state.connections.get_mut(&id) else {
            return;
        };
        if connection.connection.close_reason().is_some() {
            return;
        }
        if connection.authorized {
            return;
        }
        connection.authorized = true;
        let remote = connection.remote;
        if !state.peers.contains_key(&remote) {
            let label = format!("Guest {}", state.peers.len() + 1);
            state.peers.insert(
                remote,
                PeerState {
                    label,
                    authorized: 0,
                },
            );
        }
        let peer = state.peers.get_mut(&remote).expect("registered peer");
        let first = peer.authorized == 0;
        peer.authorized += 1;
        let label = first.then(|| peer.label.clone());
        if let Some(label) = label {
            state.guest_count += 1;
            let _ = self.events.send(TunnelGuestEvent::Joined {
                label,
                connected: state.guest_count,
            });
        }
    }

    fn close_all(&self, error_code: u32, reason: &[u8]) {
        let mut state = self.state.lock().expect("connection registry lock");
        state.closing = true;
        for connection in state.connections.values() {
            connection
                .connection
                .close(VarInt::from_u32(error_code), reason);
        }
    }

    fn shutdown(&self) {
        self.close_all(ERROR_CODE_SESSION_ENDED, b"session ended");
    }

    fn remove(&self, id: usize) {
        let mut state = self.state.lock().expect("connection registry lock");
        let Some(connection) = state.connections.remove(&id) else {
            return;
        };
        if !connection.authorized {
            return;
        }
        let peer = state
            .peers
            .get_mut(&connection.remote)
            .expect("authorized connection has a peer");
        peer.authorized -= 1;
        let label = (peer.authorized == 0).then(|| peer.label.clone());
        if let Some(label) = label {
            state.guest_count -= 1;
            let _ = self.events.send(TunnelGuestEvent::Left {
                label,
                connected: state.guest_count,
            });
        }
    }
}

#[derive(Debug)]
struct ConnectionRegistration {
    id: usize,
    registry: Arc<ConnectionRegistry>,
}

impl Drop for ConnectionRegistration {
    fn drop(&mut self) {
        self.registry.remove(self.id);
    }
}

fn close_session(connection: &Connection) {
    connection.close(VarInt::from_u32(ERROR_CODE_SESSION_ENDED), b"session ended");
}

/// Host side of the tunnel: an iroh `Router` whose accept loop verifies the
/// per-stream token prefix, then splices the stream onto a fresh TCP
/// connection to the local preview server.
pub struct TunnelHost;

impl TunnelHost {
    /// Bind an iroh endpoint, start the accept loop targeting `target`
    /// (the loopback-bound preview server), and return the join ticket
    /// plus a shutdown handle.
    pub async fn spawn(
        cfg: TunnelHostConfig,
        target: SocketAddr,
    ) -> Result<(PreviewShareTicket, TunnelHostHandle), TunnelError> {
        let token = cfg.token.unwrap_or_else(rand::random);
        let endpoint =
            crate::bind_endpoint(cfg.preset, cfg.secret_key, cfg.bind_addr, |b| b).await?;

        // With relays in play, only a completed net-report makes the relay
        // URL part of `endpoint.addr()`. `online()` pends forever with no
        // relay reachable, so cap it and degrade to direct/LAN-only.
        if cfg.preset == EndpointPreset::N0
            && tokio::time::timeout(ONLINE_TIMEOUT, endpoint.online())
                .await
                .is_err()
        {
            tracing::warn!(
                "iroh relay unreachable after {}s — ticket will carry direct/LAN addresses only",
                ONLINE_TIMEOUT.as_secs()
            );
        }

        let addr = dialable_addr(&endpoint).await?;
        let (connections, event_rx) = ConnectionRegistry::new();
        let router = Router::builder(endpoint)
            .accept(
                ALPN,
                TunnelProtocol {
                    token,
                    target,
                    connections: connections.clone(),
                },
            )
            .spawn();

        let ticket = PreviewShareTicket { addr, token };
        Ok((
            ticket,
            TunnelHostHandle {
                router,
                connections,
                event_rx: Some(event_rx),
            },
        ))
    }
}

/// Waits until the endpoint reports at least one dialable transport addr.
async fn dialable_addr(endpoint: &Endpoint) -> Result<EndpointAddr, TunnelError> {
    let mut watcher = endpoint.watch_addr();
    let deadline = tokio::time::Instant::now() + ADDR_TIMEOUT;
    loop {
        let addr = watcher.get();
        if !addr.addrs.is_empty() {
            return Ok(addr);
        }
        let Some(remaining) = deadline.checked_duration_since(tokio::time::Instant::now()) else {
            return Err(TunnelError::NoAddress);
        };
        match tokio::time::timeout(remaining, watcher.updated()).await {
            Ok(Ok(_)) => continue,
            Ok(Err(_)) | Err(_) => return Err(TunnelError::NoAddress),
        }
    }
}

/// Handle to a running [`TunnelHost`].
#[derive(Debug)]
pub struct TunnelHostHandle {
    router: Router,
    connections: Arc<ConnectionRegistry>,
    event_rx: Option<tokio::sync::mpsc::UnboundedReceiver<TunnelGuestEvent>>,
}

impl Drop for TunnelHostHandle {
    fn drop(&mut self) {
        self.connections.close_all(0, b"host dropped");
        let endpoint = self.router.endpoint().clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { endpoint.close().await });
        }
    }
}

impl TunnelHostHandle {
    pub fn events(&mut self) -> tokio::sync::mpsc::UnboundedReceiver<TunnelGuestEvent> {
        self.event_rx
            .take()
            .expect("guest event receiver already taken")
    }

    /// Graceful shutdown: `Router::shutdown` closes the endpoint itself
    /// (a trailing `Endpoint::close` would be an idempotent no-op).
    pub async fn shutdown(self) -> Result<(), TunnelError> {
        self.router
            .shutdown()
            .await
            .map_err(|e| TunnelError::Shutdown(Box::new(e)))
    }
}

/// The `q2/preview-tunnel/0` protocol: per connection, accept bi-streams
/// forever; per stream, check the token prefix and splice onto the target.
#[derive(Debug, Clone)]
struct TunnelProtocol {
    token: [u8; TOKEN_LEN],
    target: SocketAddr,
    connections: Arc<ConnectionRegistry>,
}

impl ProtocolHandler for TunnelProtocol {
    async fn on_accepting(&self, accepting: Accepting) -> Result<Connection, AcceptError> {
        let connection = accepting.await?;
        self.connections.register(connection.clone());
        Ok(connection)
    }

    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        self.connections.register(connection.clone());
        let _registration = self.connections.registration(&connection);
        // Log joining peers for auditability (security model).
        let remote = connection.remote_id().fmt_short();
        tracing::info!(%remote, "preview tunnel: peer connected");
        // The loop ends when accept_bi errors: peer disconnected or we
        // shut down; either way this per-connection task is done.
        while let Ok((send, recv)) = connection.accept_bi().await {
            let proto = self.clone();
            let connection = connection.clone();
            tokio::spawn(async move { proto.handle_stream(connection, send, recv).await });
        }
        tracing::info!(%remote, "preview tunnel: peer disconnected");
        Ok(())
    }

    async fn shutdown(&self) {
        self.connections.shutdown();
    }
}

impl TunnelProtocol {
    async fn handle_stream(
        &self,
        connection: Connection,
        mut send: SendStream,
        mut recv: RecvStream,
    ) {
        let remote = connection.remote_id().fmt_short();

        let mut presented = [0u8; TOKEN_LEN];
        let authorized =
            match tokio::time::timeout(TOKEN_READ_TIMEOUT, recv.read_exact(&mut presented)).await {
                Ok(Ok(())) => bool::from(presented.ct_eq(&self.token)),
                // Short read (stream finished early) or timeout: unauthorized.
                Ok(Err(_)) | Err(_) => false,
            };
        if !authorized {
            tracing::warn!(%remote, "preview tunnel: bad or missing token; dropping connection");
            let _ = send.reset(VarInt::from_u32(ERROR_CODE_UNAUTHORIZED));
            connection.close(VarInt::from_u32(ERROR_CODE_UNAUTHORIZED), b"unauthorized");
            return;
        }
        self.connections.authorize(connection.stable_id());

        let mut tcp = match TcpStream::connect(self.target).await {
            Ok(tcp) => tcp,
            Err(err) => {
                tracing::warn!(
                    %remote, target = %self.target, %err,
                    "preview tunnel: local target refused connection"
                );
                let _ = send.reset(VarInt::from_u32(ERROR_CODE_TARGET_UNAVAILABLE));
                return;
            }
        };

        // Terminated splice. `copy_bidirectional` propagates read-EOF as a
        // write-shutdown on the opposite side: QUIC FIN → TCP FIN via
        // `TcpStream::poll_shutdown`, TCP FIN → QUIC FIN via
        // `SendStream::poll_shutdown` (which calls `finish()`).
        let mut quic = tokio::io::join(recv, send);
        match tokio::io::copy_bidirectional(&mut quic, &mut tcp).await {
            Ok((to_target, from_target)) => {
                tracing::debug!(%remote, to_target, from_target, "preview tunnel: stream closed");
            }
            Err(err) => {
                tracing::debug!(%remote, %err, "preview tunnel: stream ended with error");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EndpointPreset, bind_endpoint};
    use iroh::endpoint::ConnectionError;

    #[tokio::test(flavor = "multi_thread")]
    async fn shutdown_closes_connections_registered_before_and_after_it() {
        let target = "127.0.0.1:9".parse().expect("target address");
        let (ticket, host) = TunnelHost::spawn(
            TunnelHostConfig {
                preset: EndpointPreset::HermeticLoopback,
                ..Default::default()
            },
            target,
        )
        .await
        .expect("spawn host");
        let dialer = bind_endpoint(EndpointPreset::HermeticLoopback, None, None, |b| b)
            .await
            .expect("bind dialer");

        let first = dialer
            .connect(ticket.addr.clone(), ALPN)
            .await
            .expect("dial first connection");
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let registered = !host
                    .connections
                    .state
                    .lock()
                    .expect("connection registry lock")
                    .connections
                    .is_empty();
                if registered {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("first connection was not registered");

        host.connections.shutdown();
        assert_session_ended(&first).await;

        let second = dialer
            .connect(ticket.addr.clone(), ALPN)
            .await
            .expect("dial connection after registry shutdown");
        assert_session_ended(&second).await;

        dialer.close().await;
        host.shutdown().await.expect("host shutdown");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn authorization_after_removal_cannot_invert_events() {
        let target = "127.0.0.1:9".parse().expect("target address");
        let (ticket, mut host) = TunnelHost::spawn(
            TunnelHostConfig {
                preset: EndpointPreset::HermeticLoopback,
                ..Default::default()
            },
            target,
        )
        .await
        .expect("spawn host");
        let mut events = host.events();
        let dialer = bind_endpoint(EndpointPreset::HermeticLoopback, None, None, |b| b)
            .await
            .expect("bind dialer");

        let first = dialer
            .connect(ticket.addr.clone(), ALPN)
            .await
            .expect("dial first connection");
        let first_id = registered_id(&host).await;
        host.connections.remove(first_id);
        host.connections.authorize(first_id);
        assert!(events.try_recv().is_err());
        first.close(VarInt::from_u32(0), b"done");

        let second = dialer
            .connect(ticket.addr.clone(), ALPN)
            .await
            .expect("dial second connection");
        let second_id = registered_id(&host).await;
        host.connections.authorize(second_id);
        assert_eq!(
            events.recv().await,
            Some(TunnelGuestEvent::Joined {
                label: "Guest 1".to_string(),
                connected: 1,
            })
        );
        host.connections.remove(second_id);
        assert_eq!(
            events.recv().await,
            Some(TunnelGuestEvent::Left {
                label: "Guest 1".to_string(),
                connected: 0,
            })
        );
        second.close(VarInt::from_u32(0), b"done");

        let third = dialer
            .connect(ticket.addr.clone(), ALPN)
            .await
            .expect("dial third connection");
        let third_id = registered_id(&host).await;
        host.connections.shutdown();
        host.connections.authorize(third_id);
        assert!(
            events.try_recv().is_err(),
            "authorization after shutdown must not emit a join"
        );
        third.close(VarInt::from_u32(0), b"done");

        dialer.close().await;
        host.shutdown().await.expect("host shutdown");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn authorization_after_connection_close_emits_nothing() {
        let target = "127.0.0.1:9".parse().expect("target address");
        let (ticket, host) = TunnelHost::spawn(
            TunnelHostConfig {
                preset: EndpointPreset::HermeticLoopback,
                ..Default::default()
            },
            target,
        )
        .await
        .expect("spawn host");
        let dialer = bind_endpoint(EndpointPreset::HermeticLoopback, None, None, |b| b)
            .await
            .expect("bind dialer");
        let connection = dialer
            .connect(ticket.addr.clone(), ALPN)
            .await
            .expect("dial connection");
        let (registry, mut events) = ConnectionRegistry::new();
        registry.register(connection.clone());
        let id = connection.stable_id();
        registry
            .state
            .lock()
            .expect("connection registry lock")
            .connections
            .get(&id)
            .expect("registered connection")
            .connection
            .close(VarInt::from_u32(0), b"done");

        registry.authorize(id);
        assert!(
            events.try_recv().is_err(),
            "authorization after connection close must not emit a join"
        );
        registry.remove(id);
        drop(registry);
        drop(events);

        dialer.close().await;
        host.shutdown().await.expect("host shutdown");
    }

    async fn registered_id(host: &TunnelHostHandle) -> usize {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let id = host
                    .connections
                    .state
                    .lock()
                    .expect("connection registry lock")
                    .connections
                    .keys()
                    .next()
                    .copied();
                if let Some(id) = id {
                    return id;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("connection was not registered")
    }

    async fn assert_session_ended(connection: &Connection) {
        let reason = tokio::time::timeout(Duration::from_secs(5), connection.closed())
            .await
            .expect("connection did not close");
        match reason {
            ConnectionError::ApplicationClosed(close) => {
                assert_eq!(close.error_code, VarInt::from_u32(ERROR_CODE_SESSION_ENDED))
            }
            other => panic!("expected session-ended application close, got {other:?}"),
        }
    }
}
