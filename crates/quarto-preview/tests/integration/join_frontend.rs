//! Phase 3 tests (bd-tl2j8js8; plan
//! `claude-notes/plans/2026-08-13-live-share-local-spa-assets.md`,
//! design decisions 3 + 6): the L7 join frontend — per-connection
//! head-peek routing between the guest's embedded assets and the
//! tunnel.
//!
//! Harness:
//!
//! - Host side: a real preview hub on a fixture project (the
//!   `join_tunnel.rs` boot pattern) with a **request-logging TCP shim**
//!   between the tunnel host and the hub (read each request head,
//!   record method+path, forward verbatim) — that log is how the tests
//!   observe which requests traversed the tunnel.
//! - Guest side: the join frontend bound on a loopback port, fed the
//!   host ticket and a guest manifest state (matching / mismatched /
//!   absent — the fixture knob the frontend API takes so the mismatch
//!   cases are exercisable hermetically).
//! - "Served locally" assertions compare against what the host serves
//!   for the same path directly: byte-identical bodies and the same
//!   Content-Type / Content-Length / Content-Encoding / Cache-Control
//!   (the frontend shares `asset_response`; header logic is never
//!   forked).
//!
//! Placeholder trees (fresh clone, no built dist) ship no manifest;
//! the local-serving tests no-op there, matching the crate's
//! both-tree-states embed-test pattern.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use quarto_p2p::{EndpointPreset, TunnelClient, TunnelClientConfig, TunnelHost, TunnelHostConfig};
use quarto_preview::join_frontend::{JoinFrontendHandle, LocalServing};
use quarto_preview::{PreviewConfig, PreviewUi};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::boot_support::boot_preview;

fn any_loopback() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

// ─── Request-logging shim ────────────────────────────────────────────────────

/// Recorded request heads (method + path + raw head text) crossing
/// the shim. The head text lets tests assert on the exact headers the
/// host received (e.g. the frontend's `Connection: close` rewrite).
#[derive(Clone, Default)]
struct RequestLog(Arc<Mutex<Vec<(String, String, String)>>>);

impl RequestLog {
    fn record(&self, method: &str, path: &str, head: &str) {
        self.0
            .lock()
            .unwrap()
            .push((method.to_string(), path.to_string(), head.to_string()));
    }

    /// All recorded request lines as `"METHOD path"`.
    fn entries(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|(m, p, _)| format!("{m} {p}"))
            .collect()
    }

    /// The raw head text of the first recorded request for `path`.
    fn head_for(&self, path: &str) -> Option<String> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|(_, p, _)| p == path)
            .map(|(_, _, h)| h.clone())
    }
}

/// A TCP forwarder between the tunnel host and the hub: reads each
/// connection's request head (bounded), records method + path, then
/// forwards the consumed bytes verbatim and splices. The tests'
/// observation point for which requests traversed the tunnel.
async fn spawn_logging_shim(target: SocketAddr) -> (SocketAddr, RequestLog) {
    let listener = TcpListener::bind(any_loopback()).await.expect("bind shim");
    let addr = listener.local_addr().expect("shim addr");
    let log = RequestLog::default();
    let task_log = log.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut inbound, _)) = listener.accept().await else {
                break;
            };
            let log = task_log.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let head_end = loop {
                    if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break end + 4;
                    }
                    if buf.len() > 64 * 1024 {
                        return; // test traffic never approaches this
                    }
                    let mut chunk = [0u8; 8192];
                    match inbound.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                };
                if let Some(line) = buf[..head_end].split(|&b| b == b'\n').next() {
                    let line = String::from_utf8_lossy(line);
                    let mut parts = line.split_whitespace();
                    if let (Some(method), Some(path)) = (parts.next(), parts.next()) {
                        log.record(method, path, &String::from_utf8_lossy(&buf[..head_end]));
                    }
                }
                let Ok(mut outbound) = TcpStream::connect(target).await else {
                    return;
                };
                if outbound.write_all(&buf).await.is_err() {
                    return;
                }
                let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
            });
        }
    });
    (addr, log)
}

// ─── Raw HTTP client ─────────────────────────────────────────────────────────

/// A raw HTTP/1.1 response, as read off the wire.
struct RawResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl RawResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// One HTTP/1.1 request with `Connection: close` on a fresh TCP
/// connection; reads the response to EOF. Raw so the assertions see
/// the exact wire behavior (reqwest would hide `Connection` and
/// content negotiation).
async fn raw_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    extra: &[(&str, &str)],
) -> RawResponse {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: join-frontend-test\r\n");
    for (name, value) in extra {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("Connection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read response");
    parse_response(&raw)
}

fn parse_response(raw: &[u8]) -> RawResponse {
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response head terminator")
        + 4;
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next().expect("status line");
    let status: u16 = status_line
        .split(' ')
        .nth(1)
        .expect("status code")
        .parse()
        .expect("numeric status");
    let headers = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    RawResponse {
        status,
        headers,
        body: raw[head_end..].to_vec(),
    }
}

/// The headers the shared `asset_response` builder owns — the set the
/// plan requires to be identical between a locally served response and
/// the host's.
const SHARED_ASSET_HEADERS: [&str; 4] = [
    "content-type",
    "content-length",
    "content-encoding",
    "cache-control",
];

/// Assert the guest's response matches the host's direct response:
/// byte-identical body plus the shared-builder headers.
fn assert_same_response(guest: &RawResponse, host: &RawResponse, what: &str) {
    assert_eq!(guest.status, host.status, "{what}: status");
    assert_eq!(guest.body, host.body, "{what}: body must be byte-identical");
    for name in SHARED_ASSET_HEADERS {
        assert_eq!(guest.header(name), host.header(name), "{what}: {name}");
    }
}

// ─── The rig ─────────────────────────────────────────────────────────────────

/// The full hermetic rig: fixture project → hub → logging shim →
/// tunnel host → tunnel connection → join frontend on the guest port.
/// `hub` is the hub's own port — direct fetches there bypass the shim,
/// so comparison fetches never pollute the request log.
struct Rig {
    guest: SocketAddr,
    hub: SocketAddr,
    log: RequestLog,
    frontend: JoinFrontendHandle,
    tunnel_host: quarto_p2p::TunnelHostHandle,
    server: tokio::task::JoinHandle<anyhow::Result<()>>,
    _project: tempfile::TempDir,
    _data: tempfile::TempDir,
}

async fn boot_rig(ui: PreviewUi, serving: LocalServing) -> Rig {
    boot_rig_with(ui, serving, Default::default()).await
}

async fn boot_rig_with(
    ui: PreviewUi,
    serving: LocalServing,
    render: quarto_preview::RenderFlags,
) -> Rig {
    let project = tempfile::TempDir::with_prefix("q2-join-frontend-proj-").unwrap();
    std::fs::write(
        project.path().join("_quarto.yml"),
        "project:\n  type: website\n",
    )
    .unwrap();
    std::fs::write(project.path().join("index.qmd"), "# Index\n\nHello.\n").unwrap();
    std::fs::write(project.path().join("about.qmd"), "# About\n").unwrap();
    let data = tempfile::TempDir::with_prefix("q2-join-frontend-data-").unwrap();

    let config = PreviewConfig {
        render,
        upstream: None,
        host: "127.0.0.1".to_string(),
        port: 0,
        project_root: Some(project.path().to_path_buf()),
        single_file: None,
        initial_page: None,
        data_dir: data.path().to_path_buf(),
        spa_dir_override: None,
        engine_registry: None,
        engine_policy: Default::default(),
        record_sources: quarto_core::record::RecordSources::preview_default(),
        tex_deadline: Some(quarto_preview::DEFAULT_TEX_DEADLINE),
        resource_html_files: Vec::new(),
        cache_dir: None,
        allow_edit: false,
        share: false,
        ui,
    };
    // The real hub, exactly as `q2 preview` runs it. It runs until
    // shutdown; the task dies with the test process (nextest
    // isolates).
    let booted = boot_preview(config, Duration::from_secs(20)).await;
    let (port, server) = (booted.port, booted.handle);
    let hub: SocketAddr = ([127, 0, 0, 1], port).into();

    let (shim, log) = spawn_logging_shim(hub).await;
    let (ticket, tunnel_host) = TunnelHost::spawn(
        TunnelHostConfig {
            preset: EndpointPreset::HermeticLoopback,
            ..Default::default()
        },
        shim,
    )
    .await
    .expect("spawn tunnel host");
    let conn = TunnelClient::connect(
        TunnelClientConfig {
            preset: EndpointPreset::HermeticLoopback,
            ..Default::default()
        },
        ticket,
    )
    .await
    .expect("connect");
    let (guest, frontend) = quarto_preview::join_frontend::bind(conn, any_loopback(), serving)
        .await
        .expect("bind join frontend");

    Rig {
        guest,
        hub,
        log,
        frontend,
        tunnel_host,
        server,
        _project: project,
        _data: data,
    }
}

impl Rig {
    async fn shutdown(self) {
        self.frontend.shutdown().await.expect("frontend shutdown");
        self.tunnel_host
            .shutdown()
            .await
            .expect("tunnel host shutdown");
        self.server.abort();
    }
}

/// The guest's own embedded manifest for `ui` — the "matching" fixture
/// state (host and guest are the same binary in-process, so the hashes
/// match by construction). `None` on a placeholder tree.
fn matching_manifest(ui: PreviewUi) -> Option<spa_manifest::Manifest> {
    quarto_preview::embedded_manifest(ui)
}

/// A real content-hashed JS asset path from the manifest (the dist's
/// hashed filenames change every build, so tests discover one).
fn discover_js_asset(manifest: &spa_manifest::Manifest) -> String {
    manifest
        .entries
        .iter()
        .find(|e| e.path.starts_with("assets/") && e.path.ends_with(".js"))
        .expect("a built dist has a JS asset")
        .path
        .clone()
}

// ─── Tests ───────────────────────────────────────────────────────────────────

/// Routing rule (design decision 3): a GET/HEAD whose path — after
/// `spa_handler`'s exact normalization (query stripped, leading `/`
/// trimmed, empty → `index.html`, raw percent-encoded path, no
/// decoding) — hits the manifest exactly is served from the embedded
/// bundle; everything else tunnels.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn matching_manifest_serves_assets_locally() {
    let Some(manifest) = matching_manifest(PreviewUi::Viewer) else {
        eprintln!("placeholder embed (no built dist); nothing to serve locally");
        return;
    };
    let asset = discover_js_asset(&manifest);
    let rig = boot_rig(
        PreviewUi::Viewer,
        LocalServing::Embedded {
            ui: PreviewUi::Viewer,
            manifest,
        },
    )
    .await;

    // GET / (→ exact `index.html` manifest hit) is served locally:
    // byte-identical body and the same shared-builder headers as the
    // host's direct answer, plus `Connection: close` (the
    // mixed-keep-alive mitigation).
    let guest_index = raw_http(rig.guest, "GET", "/", &[("Accept-Encoding", "gzip")]).await;
    let host_index = raw_http(rig.hub, "GET", "/", &[("Accept-Encoding", "gzip")]).await;
    assert_same_response(&guest_index, &host_index, "GET /");
    let guest_boot = raw_http(
        rig.guest,
        "GET",
        "/?page=posts/intro.qmd&role=guest",
        &[("Accept-Encoding", "gzip")],
    )
    .await;
    assert_same_response(&guest_boot, &host_index, "GET / with boot query");
    assert_eq!(
        guest_index.header("connection"),
        Some("close"),
        "local responses carry Connection: close; headers: {:?}",
        guest_index.headers
    );

    // A real `/assets/*` path: same, with the immutable cache contract.
    let asset_path = format!("/{asset}");
    let guest_asset = raw_http(
        rig.guest,
        "GET",
        &asset_path,
        &[("Accept-Encoding", "gzip")],
    )
    .await;
    let host_asset = raw_http(rig.hub, "GET", &asset_path, &[("Accept-Encoding", "gzip")]).await;
    assert_same_response(&guest_asset, &host_asset, "GET /assets/*");
    assert_eq!(
        guest_asset.header("cache-control"),
        Some("public, max-age=31536000, immutable"),
        "content-hashed assets are immutable"
    );
    assert_eq!(
        guest_asset.header("connection"),
        Some("close"),
        "local responses carry Connection: close"
    );

    // The dynamic traffic tunnels: `/health`, `/api/preview/config`,
    // `/auth/me` all reach the host and answer as the host would.
    // (`/api/preview/status` is plan 8.3's TeX progress poll: it crosses like the other
    // `/api/*` routes, and the host answers it.)
    for path in [
        "/health",
        "/api/preview/config",
        "/api/preview/status?path=index.qmd",
        "/auth/me",
    ] {
        let guest = raw_http(rig.guest, "GET", path, &[]).await;
        let host = raw_http(rig.hub, "GET", path, &[]).await;
        assert_eq!(guest.status, host.status, "{path}: status");
        assert_eq!(guest.body, host.body, "{path}: body");
    }

    // A `/ws` upgrade flows through the fallback splice.
    let (mut ws, response) = tokio_tungstenite::connect_async(format!("ws://{}/ws", rig.guest))
        .await
        .expect("ws upgrade through the guest port");
    assert_eq!(response.status(), 101, "the /ws upgrade must complete");
    ws.close(None).await.expect("ws close");

    // The host saw the dynamic requests — and ZERO asset requests.
    let entries = rig.log.entries();
    for path in [
        "/health",
        "/api/preview/config",
        "/api/preview/status?path=index.qmd",
        "/auth/me",
        "/ws",
    ] {
        assert!(
            entries.iter().any(|e| e == &format!("GET {path}")),
            "the host must have seen GET {path}; log: {entries:?}"
        );
    }
    assert!(
        !entries.iter().any(|e| e == "GET /"),
        "the index must be served locally, never tunneled; log: {entries:?}"
    );
    assert!(
        !entries.iter().any(|e| e.starts_with("GET /?page=")),
        "the boot query must not become a tunneled filesystem path; log: {entries:?}"
    );
    assert!(
        !entries.iter().any(|e| e == &format!("GET /{asset}")),
        "assets must be served locally, never tunneled; log: {entries:?}"
    );

    rig.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mismatched_manifest_tunnels_everything() {
    // The mismatch fixture knob: the mode decision's Tunnel outcome,
    // fed straight to the frontend.
    let rig = boot_rig(PreviewUi::Viewer, LocalServing::Tunnel).await;

    // The full boot request set — asset requests included — reaches
    // the host, and the guest's responses are the host's responses.
    let mut paths = vec![
        "/".to_string(),
        "/health".to_string(),
        "/api/preview/config".to_string(),
    ];
    if let Some(manifest) = matching_manifest(PreviewUi::Viewer) {
        paths.push(format!("/{}", discover_js_asset(&manifest)));
    }
    for path in &paths {
        let guest = raw_http(rig.guest, "GET", path, &[("Accept-Encoding", "gzip")]).await;
        let host = raw_http(rig.hub, "GET", path, &[("Accept-Encoding", "gzip")]).await;
        assert_same_response(&guest, &host, &format!("GET {path}"));
    }

    let entries = rig.log.entries();
    for path in &paths {
        assert!(
            entries.iter().any(|e| e == &format!("GET {path}")),
            "mismatched guest must tunnel GET {path}; log: {entries:?}"
        );
    }

    rig.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unknown_path_tunnels_and_receives_host_index() {
    let Some(manifest) = matching_manifest(PreviewUi::Viewer) else {
        eprintln!("placeholder embed (no built dist); nothing to serve locally");
        return;
    };
    let rig = boot_rig(
        PreviewUi::Viewer,
        LocalServing::Embedded {
            ui: PreviewUi::Viewer,
            manifest,
        },
    )
    .await;

    // No manifest hit for `/no-such-path`: it tunnels, and the answer
    // is the host's own SPA-fallback `index.html` — never a locally
    // synthesized one. There is deliberately no local index fallback:
    // the host stays the single authority on what is dynamic, so a
    // present-or-future host route can never be shadowed.
    let guest = raw_http(rig.guest, "GET", "/no-such-path", &[]).await;
    let host = raw_http(rig.hub, "GET", "/no-such-path", &[]).await;
    assert_same_response(&guest, &host, "GET /no-such-path");
    let host_index = raw_http(rig.hub, "GET", "/", &[]).await;
    assert_eq!(
        guest.body, host_index.body,
        "an unknown path gets the host's index.html, byte-identical"
    );

    let entries = rig.log.entries();
    assert!(
        entries.iter().any(|e| e == "GET /no-such-path"),
        "the unknown path must have reached the host; log: {entries:?}"
    );

    rig.shutdown().await;
}

/// Phase 4 e2e finding (bd-2mpka14m): `Connection: close` on *local*
/// responses is only half of the mixed-connection mitigation — a real
/// browser also reuses an idle *tunneled* keep-alive connection for
/// later requests, and per-connection routing then tunnels whatever
/// arrives as a follow-up, manifest-hit assets included (a Chromium
/// boot through the real `--share`/`--join` pair crossed ~8.7 MB of
/// the ~10 MB gz payload this way). The frontend must force
/// `Connection: close` into every tunneled head — a hop-by-hop header
/// a proxy owns — so the host closes the connection after one response
/// and every follow-up request gets its own routing decision.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tunneled_head_carries_connection_close() {
    let rig = boot_rig(PreviewUi::Viewer, LocalServing::Tunnel).await;

    // A browser-style keep-alive request for a dynamic path.
    let mut stream = TcpStream::connect(rig.guest).await.expect("connect");
    stream
        .write_all(
            b"GET /health HTTP/1.1\r\nHost: join-frontend-test\r\nConnection: keep-alive\r\n\r\n",
        )
        .await
        .expect("write request");

    // The host answers, then closes: with the rewrite in place the
    // connection cannot be reused for a follow-up request. Without it
    // this read hangs on the keep-alive connection.
    let raw = tokio::time::timeout(Duration::from_secs(10), async {
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.map(|_| raw)
    })
    .await
    .expect("a tunneled connection must close after its response")
    .expect("read response");
    let resp = parse_response(&raw);
    assert_eq!(resp.status, 200, "the tunneled exchange is intact");
    let host = raw_http(rig.hub, "GET", "/health", &[]).await;
    assert_eq!(resp.body, host.body, "body must be the host's own");

    // The wire contract, observed at the host side of the tunnel.
    let head = rig
        .log
        .head_for("/health")
        .expect("the host saw GET /health");
    assert!(
        head.lines()
            .any(|l| l.eq_ignore_ascii_case("connection: close")),
        "the tunneled head must carry Connection: close; head: {head:?}"
    );
    assert!(
        !head.to_ascii_lowercase().contains("keep-alive"),
        "keep-alive must not survive the rewrite; head: {head:?}"
    );

    rig.shutdown().await;
}

/// The flip side of the rewrite (bd-2mpka14m): upgrade heads pass
/// through byte-identical — a WebSocket handshake must keep its
/// `Connection: Upgrade`, or the rewrite kills the upgrade.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn upgrade_head_passes_verbatim() {
    let Some(manifest) = matching_manifest(PreviewUi::Viewer) else {
        eprintln!("placeholder embed (no built dist); nothing to serve locally");
        return;
    };
    let rig = boot_rig(
        PreviewUi::Viewer,
        LocalServing::Embedded {
            ui: PreviewUi::Viewer,
            manifest,
        },
    )
    .await;

    let (mut ws, response) = tokio_tungstenite::connect_async(format!("ws://{}/ws", rig.guest))
        .await
        .expect("ws upgrade through the guest port");
    assert_eq!(response.status(), 101, "the /ws upgrade must complete");
    ws.close(None).await.expect("ws close");

    let head = rig
        .log
        .head_for("/ws")
        .expect("the host saw the /ws upgrade");
    let lower = head.to_ascii_lowercase();
    assert!(
        lower.contains("upgrade: websocket"),
        "the upgrade header must survive verbatim; head: {head:?}"
    );
    assert!(
        !lower.contains("connection: close"),
        "no Connection: close may be injected into an upgrade; head: {head:?}"
    );

    rig.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn websocket_survives_fallback_splice() {
    // No hub needed: the splice is transport-level. A ws echo target
    // behind the tunnel (the `tunnel::websocket_frames_survive` shape)
    // proves the head-peek didn't eat or corrupt the upgrade.
    use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
    use axum::routing::get;
    use futures::{SinkExt, StreamExt};

    async fn ws_echo(ws: WebSocketUpgrade) -> axum::response::Response {
        ws.on_upgrade(|mut socket: WebSocket| async move {
            while let Some(Ok(msg)) = socket.recv().await {
                if matches!(msg, Message::Close(_)) {
                    break;
                }
                if socket.send(msg).await.is_err() {
                    break;
                }
            }
        })
    }

    let listener = TcpListener::bind(any_loopback())
        .await
        .expect("bind echo target");
    let target = listener.local_addr().expect("echo addr");
    tokio::spawn(async move {
        axum::serve(listener, axum::Router::new().route("/ws", get(ws_echo)))
            .await
            .expect("axum serve");
    });

    let (ticket, tunnel_host) = TunnelHost::spawn(
        TunnelHostConfig {
            preset: EndpointPreset::HermeticLoopback,
            ..Default::default()
        },
        target,
    )
    .await
    .expect("spawn tunnel host");
    let conn = TunnelClient::connect(
        TunnelClientConfig {
            preset: EndpointPreset::HermeticLoopback,
            ..Default::default()
        },
        ticket,
    )
    .await
    .expect("connect");
    // The matching-manifest state is the point of the test (the splice
    // is the *fallback within* local serving), so skip on placeholder
    // trees where no manifest exists.
    let Some(manifest) = matching_manifest(PreviewUi::Viewer) else {
        eprintln!("placeholder embed (no built dist); nothing to serve locally");
        return;
    };
    let (guest, frontend) = quarto_preview::join_frontend::bind(
        conn,
        any_loopback(),
        LocalServing::Embedded {
            ui: PreviewUi::Viewer,
            manifest,
        },
    )
    .await
    .expect("bind join frontend");

    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{guest}/ws"))
        .await
        .expect("ws upgrade through the frontend");
    for i in 0..3 {
        let text = format!("frame-{i}");
        ws.send(tokio_tungstenite::tungstenite::Message::text(text.clone()))
            .await
            .expect("send text frame");
        let echoed = tokio::time::timeout(Duration::from_secs(30), ws.next())
            .await
            .expect("echo timed out")
            .expect("ws stream ended early")
            .expect("ws read failed");
        assert_eq!(
            echoed.into_text().expect("text frame").as_str(),
            text,
            "frames must round-trip through the fallback splice untouched"
        );
    }
    ws.close(None).await.expect("ws close");

    frontend.shutdown().await.expect("frontend shutdown");
    tunnel_host.shutdown().await.expect("tunnel host shutdown");
}

/// A TCP listener that counts accepted connections — the "nothing
/// tunneled" observation point for the oversize/timeout tests (no hub
/// needed: those paths never open a stream).
async fn spawn_counting_target() -> (SocketAddr, Arc<AtomicUsize>) {
    let accepts = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind(any_loopback())
        .await
        .expect("bind counting target");
    let addr = listener.local_addr().expect("target addr");
    {
        let accepts = accepts.clone();
        tokio::spawn(async move {
            loop {
                let _ = listener.accept().await;
                accepts.fetch_add(1, Ordering::SeqCst);
            }
        });
    }
    (addr, accepts)
}

/// A frontend in front of a counting target, for the tests that must
/// prove nothing tunneled.
async fn boot_counting_frontend() -> (
    SocketAddr,
    Arc<AtomicUsize>,
    JoinFrontendHandle,
    quarto_p2p::TunnelHostHandle,
) {
    let (target, accepts) = spawn_counting_target().await;
    let (ticket, tunnel_host) = TunnelHost::spawn(
        TunnelHostConfig {
            preset: EndpointPreset::HermeticLoopback,
            ..Default::default()
        },
        target,
    )
    .await
    .expect("spawn tunnel host");
    let conn = TunnelClient::connect(
        TunnelClientConfig {
            preset: EndpointPreset::HermeticLoopback,
            ..Default::default()
        },
        ticket,
    )
    .await
    .expect("connect");
    let (guest, frontend) =
        quarto_preview::join_frontend::bind(conn, any_loopback(), LocalServing::Tunnel)
            .await
            .expect("bind join frontend");
    (guest, accepts, frontend, tunnel_host)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn host_goodbye_closes_frontend_requests_promptly() {
    let (guest, accepts, frontend, tunnel_host) = boot_counting_frontend().await;
    let mut first = TcpStream::connect(guest)
        .await
        .expect("connect first guest");
    first
        .write_all(b"GET /health HTTP/1.1\r\nHost: join-test\r\nConnection: close\r\n\r\n")
        .await
        .expect("write first request");
    tokio::time::timeout(Duration::from_secs(5), async {
        while accepts.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("first request did not reach the target");

    let mut status = frontend.status();
    tunnel_host.shutdown().await.expect("tunnel host shutdown");
    tokio::time::timeout(
        Duration::from_secs(5),
        status.wait_for(|s| *s == quarto_p2p::TunnelStatus::Ended),
    )
    .await
    .expect("frontend never reported the host's goodbye")
    .expect("status channel closed");

    let mut second = TcpStream::connect(guest)
        .await
        .expect("connect second guest");
    second
        .write_all(b"GET /health HTTP/1.1\r\nHost: join-test\r\nConnection: close\r\n\r\n")
        .await
        .expect("write second request");
    for mut stream in [first, second] {
        let started = std::time::Instant::now();
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(1), stream.read_to_end(&mut response))
            .await
            .expect("frontend request did not close promptly")
            .expect("read frontend EOF");
        assert!(response.is_empty());
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    frontend.shutdown().await.expect("frontend shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn oversize_head_gets_431_and_close() {
    let (guest, accepts, frontend, tunnel_host) = boot_counting_frontend().await;

    // A request head larger than the 64 KiB peek bound. The head was
    // never fully read, so it cannot be replayed verbatim: 431 +
    // close, and nothing tunnels.
    let mut stream = TcpStream::connect(guest).await.expect("connect guest");
    let request = format!(
        "GET / HTTP/1.1\r\nX-Filler: {}\r\n\r\n",
        "A".repeat(128 * 1024)
    );
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write oversize head");
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .await
        .expect("read 431 response");
    let text = String::from_utf8_lossy(&raw);
    assert!(
        text.starts_with("HTTP/1.1 431"),
        "an oversize head must get 431 Request Header Fields Too Large; got: {text:?}"
    );
    assert_eq!(
        accepts.load(Ordering::SeqCst),
        0,
        "an oversize head must never tunnel"
    );

    frontend.shutdown().await.expect("frontend shutdown");
    tunnel_host.shutdown().await.expect("tunnel host shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn head_peek_timeout_closes() {
    let (guest, accepts, frontend, tunnel_host) = boot_counting_frontend().await;

    // An incomplete head (no `\r\n\r\n`) within the 5 s peek timeout:
    // the connection closes without any response and without the host
    // seeing a request.
    // Start the clock before connecting: the frontend's peek timer starts
    // when it accepts, which can be before `connect` returns here, so a
    // clock started after the write could see the close at 4.99999 s under
    // load (bd-n735u7ml). The frontend runs in-process, on the same
    // monotonic clock, and cannot accept before we begin to connect.
    let started = Instant::now();
    let mut stream = TcpStream::connect(guest).await.expect("connect guest");
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: join-frontend-test\r\n")
        .await
        .expect("write partial head");
    let mut raw = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(30), stream.read_to_end(&mut raw)).await;
    assert!(
        read.is_ok(),
        "the connection must close after the 5 s peek timeout, not hang"
    );
    assert!(raw.is_empty(), "a timed-out peek gets no response: {raw:?}");
    assert!(
        started.elapsed() >= Duration::from_secs(5),
        "the close must come from the 5 s peek timeout, not earlier; elapsed {:?}",
        started.elapsed()
    );
    assert_eq!(
        accepts.load(Ordering::SeqCst),
        0,
        "a stalled head must never tunnel"
    );

    frontend.shutdown().await.expect("frontend shutdown");
    tunnel_host.shutdown().await.expect("tunnel host shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn head_request_gets_headers_only_with_content_length() {
    let Some(manifest) = matching_manifest(PreviewUi::Viewer) else {
        eprintln!("placeholder embed (no built dist); nothing to serve locally");
        return;
    };
    let asset = discover_js_asset(&manifest);
    let rig = boot_rig(
        PreviewUi::Viewer,
        LocalServing::Embedded {
            ui: PreviewUi::Viewer,
            manifest,
        },
    )
    .await;

    // HEAD semantics live in the shared `asset_response` builder: same
    // status + headers as the GET (Content-Length describes the
    // representation), but an empty body.
    let asset_path = format!("/{asset}");
    let get = raw_http(
        rig.guest,
        "GET",
        &asset_path,
        &[("Accept-Encoding", "gzip")],
    )
    .await;
    let head = raw_http(
        rig.guest,
        "HEAD",
        &asset_path,
        &[("Accept-Encoding", "gzip")],
    )
    .await;
    assert_eq!(head.status, get.status, "HEAD status must match GET");
    for name in SHARED_ASSET_HEADERS {
        assert_eq!(
            head.header(name),
            get.header(name),
            "HEAD {name} must match GET"
        );
    }
    assert!(
        head.header("content-length")
            .is_some_and(|v| v.parse::<usize>().unwrap() > 0),
        "HEAD must carry the representation's Content-Length; headers: {:?}",
        head.headers
    );
    assert!(head.body.is_empty(), "HEAD body must be empty");

    // Served locally: the host saw neither request.
    let entries = rig.log.entries();
    assert!(
        !entries.iter().any(|e| e.ends_with(&asset_path)),
        "HEAD/GET on a manifest hit must not tunnel; log: {entries:?}"
    );

    rig.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn editor_ui_boots_from_local_editor_index() {
    let Some(manifest) = matching_manifest(PreviewUi::Editor) else {
        eprintln!("placeholder editor embed (dist-preview-embed not built); skipping");
        return;
    };
    let rig = boot_rig(
        PreviewUi::Editor,
        LocalServing::Embedded {
            ui: PreviewUi::Editor,
            manifest,
        },
    )
    .await;

    // GET `/` normalizes to an exact `index.html` manifest hit and is
    // served from the guest's *editor* embed — byte-identical to the
    // host's editor index. Pins the post-resolution editor manifest
    // view (design decision 4) end to end.
    let guest = raw_http(rig.guest, "GET", "/", &[]).await;
    let host = raw_http(rig.hub, "GET", "/", &[]).await;
    assert_same_response(&guest, &host, "GET / (editor)");
    let editor_index = quarto_preview::embedded_editor_index_html()
        .expect("the editor embed always has an index.html (real dist or placeholder)");
    assert_eq!(
        guest.body,
        editor_index.as_bytes(),
        "the guest must serve the *editor* embed's index, never the viewer's"
    );

    let entries = rig.log.entries();
    assert!(
        !entries.iter().any(|e| e == "GET /"),
        "the editor index must be served locally, never tunneled; log: {entries:?}"
    );

    rig.shutdown().await;
}

/// F8: the host's `--to` / `-M` reach a `--share` guest: the guest's
/// `/api/preview/config` is the host's, byte for byte, `render` block
/// included (the guest's browser then applies it).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_config_carries_the_hosts_render_block() {
    let rig = boot_rig_with(
        PreviewUi::Viewer,
        LocalServing::Tunnel,
        quarto_preview::RenderFlags {
            to: Some("typst".to_string()),
            metadata: Some(serde_json::json!({ "toc": true })),
            profile: Vec::new(),
        },
    )
    .await;
    let guest = raw_http(rig.guest, "GET", "/api/preview/config", &[]).await;
    let host = raw_http(rig.hub, "GET", "/api/preview/config", &[]).await;
    assert_eq!(guest.body, host.body);
    let body: serde_json::Value = serde_json::from_slice(&guest.body).unwrap();
    assert_eq!(
        body["render"],
        serde_json::json!({ "to": "typst", "metadata": { "toc": true } })
    );
}
