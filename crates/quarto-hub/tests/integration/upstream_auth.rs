//! A hub mirroring an upstream that requires a bearer token, as Connect's
//! quartohub satellite does (`q2 hub --upstream … --token-command …`).
//!
//! The upstream is a project-mode hub whose router refuses any request
//! without `Authorization: Bearer <the current token>` with HTTP 401, the
//! way Connect refuses an expired token on the websocket handshake. A TCP
//! proxy in front of it lets a test drop the live connection, so the mirror
//! has to redial with whatever token it can get then.

use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use automerge::{ROOT, ReadDoc, transaction::Transactable};
use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use quarto_hub::context::{HubConfig, HubContext, SharedContext};
use quarto_hub::dialer::{BearerFuture, StaticTokenSource, TokenSource};
use quarto_hub::server::build_router_with_state;
use quarto_hub::storage::StorageManager;
use quarto_hub::upstream::UpstreamConfig;
use samod::{DocHandle, DocumentId, Repo};
use tempfile::TempDir;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

const TIMEOUT: Duration = Duration::from_secs(15);

/// A project-mode upstream hub behind a bearer check and a severable proxy.
struct GatedUpstream {
    ctx: SharedContext,
    /// The token the upstream currently accepts.
    valid: Arc<RwLock<String>>,
    /// The proxy's `ws://…/ws` URL, which the mirror dials.
    url: String,
    /// The proxy's live connections.
    links: Arc<Mutex<Vec<JoinHandle<()>>>>,
    _project: TempDir,
    _data: TempDir,
}

impl GatedUpstream {
    async fn start(files: &[(&str, &str)], token: &str) -> Self {
        let project = TempDir::new().unwrap();
        for (name, text) in files {
            std::fs::write(project.path().join(name), text).unwrap();
        }
        let data = TempDir::new().unwrap();
        let storage = StorageManager::new_with_data_dir(project.path(), data.path()).unwrap();
        let config = HubConfig {
            port: 0,
            sync_interval_secs: None,
            watch_enabled: false,
            register_root_ws: false,
            ..HubConfig::default()
        };
        let ctx: SharedContext = Arc::new(HubContext::new(storage, config).await.unwrap());

        let valid = Arc::new(RwLock::new(token.to_string()));
        let gate_token = valid.clone();
        let router = build_router_with_state(ctx.clone())
            .await
            .unwrap()
            .with_state(ctx.clone())
            .layer(axum::middleware::from_fn(
                move |req: Request, next: Next| {
                    let gate_token = gate_token.clone();
                    async move { require_bearer(&gate_token, req, next).await }
                },
            ));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hub_addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });

        let links: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy.local_addr().unwrap();
        let proxy_links = links.clone();
        tokio::spawn(async move {
            while let Ok((mut inbound, _)) = proxy.accept().await {
                let link = tokio::spawn(async move {
                    if let Ok(mut outbound) = TcpStream::connect(hub_addr).await {
                        let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                    }
                });
                proxy_links.lock().unwrap().push(link);
            }
        });

        Self {
            ctx,
            valid,
            url: format!("ws://{proxy_addr}/ws"),
            links,
            _project: project,
            _data: data,
        }
    }

    /// Accept only `token` from now on. Open connections are unaffected,
    /// as on Connect, which checks the token only on the handshake.
    fn rotate(&self, token: &str) {
        *self.valid.write().unwrap() = token.to_string();
    }

    /// Drop every live connection through the proxy.
    fn sever(&self) {
        for link in self.links.lock().unwrap().drain(..) {
            link.abort();
        }
    }
}

async fn require_bearer(valid: &RwLock<String>, req: Request, next: Next) -> Response {
    let expected = format!("Bearer {}", valid.read().unwrap());
    let given = req
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if given == Some(expected.as_str()) {
        next.run(req).await
    } else {
        (StatusCode::UNAUTHORIZED, "<html>Unauthorized</html>").into_response()
    }
}

async fn start_mirror(
    url: String,
    index_doc_id: String,
    token_source: Arc<dyn TokenSource>,
) -> (quarto_hub::error::Result<HubContext>, TempDir) {
    let data = TempDir::new().unwrap();
    let storage = StorageManager::new_standalone_ephemeral(data.path()).unwrap();
    let config = HubConfig {
        port: 0,
        sync_interval_secs: None,
        watch_enabled: false,
        register_root_ws: false,
        upstream: Some(UpstreamConfig {
            url,
            index_doc_id,
            token_source: Some(token_source),
            record: Default::default(),
        }),
        ..HubConfig::default()
    };
    (HubContext::new(storage, config).await, data)
}

fn text_of(handle: &DocHandle) -> Option<String> {
    handle.with_document(|doc| {
        let (_, obj) = doc.get(ROOT, "text").ok().flatten()?;
        doc.text(&obj).ok()
    })
}

async fn find(repo: &Repo, doc_id: &str) -> Option<DocHandle> {
    let bare = doc_id.strip_prefix("automerge:").unwrap_or(doc_id);
    repo.find(DocumentId::from_str(bare).unwrap())
        .await
        .unwrap()
}

/// Poll `check` until it returns `Some`, or panic after [`TIMEOUT`].
async fn eventually<T, F, Fut>(what: &str, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    loop {
        if let Some(v) = check().await {
            return v;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Replace the whole text of `handle`.
fn set_text(handle: &DocHandle, text: &str) {
    handle.with_document(|doc| {
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            let (_, obj) = tx.get(ROOT, "text")?.unwrap();
            tx.update_text(&obj, text)?;
            Ok(())
        })
        .unwrap();
    });
}

#[tokio::test]
async fn mirror_syncs_through_an_upstream_that_requires_a_bearer_token() {
    let upstream = GatedUpstream::start(&[("a.qmd", "# gated\n")], "good").await;
    let (mirror, _m) = start_mirror(
        upstream.url.clone(),
        upstream.ctx.index().document_id(),
        Arc::new(StaticTokenSource::new("good")),
    )
    .await;
    let mirror = mirror.expect("the mirror should connect with a valid token");

    let doc_id = mirror.index().get_file("a.qmd").expect("index lists a.qmd");
    let repo = mirror.repo().clone();
    let text = eventually("a.qmd text on the mirror", || {
        let repo = repo.clone();
        let doc_id = doc_id.clone();
        async move { find(&repo, &doc_id).await.and_then(|h| text_of(&h)) }
    })
    .await;
    assert_eq!(text, "# gated\n");
}

#[tokio::test]
async fn a_refused_token_on_the_first_connect_is_a_clear_error() {
    let upstream = GatedUpstream::start(&[("a.qmd", "x\n")], "good").await;
    let started = Instant::now();
    let (mirror, _m) = start_mirror(
        upstream.url.clone(),
        upstream.ctx.index().document_id(),
        Arc::new(StaticTokenSource::strict("bad")),
    )
    .await;
    let err = mirror.err().expect("a refused token must fail startup");
    let msg = err.to_string();
    assert!(msg.contains("refused"), "{msg}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "a refusal should not wait for the connect timeout"
    );
}

#[tokio::test]
async fn a_token_that_keeps_being_refused_times_out_naming_the_refusal() {
    let upstream = GatedUpstream::start(&[("a.qmd", "x\n")], "good").await;
    // Not strict: retried until the connect timeout runs out.
    let (mirror, _m) = start_mirror(
        upstream.url.clone(),
        upstream.ctx.index().document_id(),
        Arc::new(StaticTokenSource::new("bad")),
    )
    .await;
    let msg = mirror.err().expect("must fail").to_string();
    assert!(msg.contains("401"), "{msg}");
}

/// Hands out `stale` until the server refuses it, then `fresh`, like
/// `posit connect token` followed by `posit connect token --refresh`.
struct RefreshingTokenSource {
    stale: String,
    fresh: String,
    refused: AtomicUsize,
}

impl TokenSource for RefreshingTokenSource {
    fn fresh_bearer(&self) -> BearerFuture {
        let token = if self.refused.load(Ordering::SeqCst) == 0 {
            self.stale.clone()
        } else {
            self.fresh.clone()
        };
        Box::pin(async move { Ok(token) })
    }

    fn note_unauthorized(&self) {
        self.refused.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn a_401_on_reconnect_fetches_a_new_token_and_recovers() {
    let upstream = GatedUpstream::start(&[("a.qmd", "one\n")], "t1").await;
    let source = Arc::new(RefreshingTokenSource {
        stale: "t1".to_string(),
        fresh: "t2".to_string(),
        refused: AtomicUsize::new(0),
    });
    let (mirror, _m) = start_mirror(
        upstream.url.clone(),
        upstream.ctx.index().document_id(),
        source.clone(),
    )
    .await;
    let mirror = mirror.expect("the first token is valid");
    let a_id = mirror.index().get_file("a.qmd").unwrap();
    let mirror_repo = mirror.repo().clone();
    eventually("a.qmd on the mirror", || {
        let repo = mirror_repo.clone();
        let a_id = a_id.clone();
        async move { find(&repo, &a_id).await.and_then(|h| text_of(&h)) }
    })
    .await;

    // The token expires, and the connection drops.
    upstream.rotate("t2");
    upstream.sever();

    // An edit on the upstream reaches the mirror only over a new
    // connection, which needs the new token.
    let up_a = find(upstream.ctx.repo(), &a_id).await.unwrap();
    set_text(&up_a, "two\n");
    let text = eventually("the upstream edit on the mirror", || {
        let repo = mirror_repo.clone();
        let a_id = a_id.clone();
        async move {
            find(&repo, &a_id)
                .await
                .and_then(|h| text_of(&h))
                .filter(|t| t == "two\n")
        }
    })
    .await;
    assert_eq!(text, "two\n");
    assert!(
        source.refused.load(Ordering::SeqCst) >= 1,
        "the reconnect should have been refused once before the refresh"
    );
}

// ── The local listener of a hub with an authenticated upstream ─────────
//
// Such a hub fetches any document a client asks for with the user's
// token, so its unauthenticated listener serves this machine's own
// clients only.

/// Serve `ctx`'s router on a free loopback port.
async fn serve_local(ctx: SharedContext) -> std::net::SocketAddr {
    let router = build_router_with_state(ctx.clone())
        .await
        .unwrap()
        .with_state(ctx);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    addr
}

/// The status of `GET path` with the given `Host` and `Origin` headers
/// (`None` leaves the client's own).
async fn status_of(
    addr: std::net::SocketAddr,
    path: &str,
    host: Option<&str>,
    origin: Option<&str>,
) -> StatusCode {
    let mut request = reqwest::Client::new().get(format!("http://{addr}{path}"));
    if let Some(host) = host {
        request = request.header("host", host);
    }
    if let Some(origin) = origin {
        request = request.header("origin", origin);
    }
    request.send().await.unwrap().status()
}

#[tokio::test]
async fn an_authenticated_mirror_refuses_web_pages_and_rebound_hosts() {
    let upstream = GatedUpstream::start(&[("a.qmd", "x\n")], "good").await;
    let (mirror, _m) = start_mirror(
        upstream.url.clone(),
        upstream.ctx.index().document_id(),
        Arc::new(StaticTokenSource::new("good")),
    )
    .await;
    let addr = serve_local(Arc::new(mirror.unwrap())).await;

    // A local client: its own loopback Host, no Origin.
    assert_eq!(status_of(addr, "/health", None, None).await, StatusCode::OK);
    // A page served from this machine, such as a dev server's.
    let local_page = Some("http://localhost:5173");
    assert_eq!(
        status_of(addr, "/health", None, local_page).await,
        StatusCode::OK
    );
    // DNS rebinding: the browser sends the attacker's name as Host.
    let rebound = Some("evil.example.com");
    assert_eq!(
        status_of(addr, "/health", rebound, None).await,
        StatusCode::FORBIDDEN
    );
    // A web page: its origin is not this machine. The WebSocket upgrade
    // goes through the same check before any handshake.
    let web = Some("https://evil.example.com");
    for path in ["/health", "/ws", "/api/documents"] {
        assert_eq!(
            status_of(addr, path, None, web).await,
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }
    assert_eq!(
        status_of(addr, "/health", None, Some("null")).await,
        StatusCode::FORBIDDEN
    );
}

/// A hub without an authenticated upstream is not changed.
#[tokio::test]
async fn a_hub_without_an_authenticated_upstream_keeps_its_open_listener() {
    let upstream = GatedUpstream::start(&[("a.qmd", "x\n")], "good").await;
    let addr = serve_local(upstream.ctx.clone()).await;
    let web = Some("https://elsewhere.example.com");
    assert_eq!(status_of(addr, "/health", None, web).await, StatusCode::OK);
}

#[tokio::test]
async fn an_authenticated_upstream_refuses_a_listener_beyond_loopback() {
    let data = TempDir::new().unwrap();
    let storage = StorageManager::new_standalone_ephemeral(data.path()).unwrap();
    let config = HubConfig {
        host: "0.0.0.0".to_string(),
        port: 0,
        sync_interval_secs: None,
        watch_enabled: false,
        register_root_ws: false,
        upstream: Some(UpstreamConfig {
            // Never dialed: the listener is refused first.
            url: "wss://upstream.invalid/ws".to_string(),
            index_doc_id: "abc".to_string(),
            token_source: Some(Arc::new(StaticTokenSource::new("tok"))),
            record: Default::default(),
        }),
        ..HubConfig::default()
    };
    let started = Instant::now();
    let err = HubContext::new(storage, config)
        .await
        .err()
        .expect("0.0.0.0 with an authenticated upstream");
    assert!(err.to_string().contains("--socket"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(5));
}
