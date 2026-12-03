//! Shared integration-test fixtures: in-process tracing capture, a mock
//! OIDC provider serving discovery + JWKS on a random localhost port, a
//! JWT claims builder, and a configurable test hub.
//!
//! Extracted from `auth_bearer.rs` (device-flow Phase 2) so the
//! sliding-session tests (epic `bd-ey6jg70f`) can reuse the same
//! provider/hub scaffolding with a **known session secret**.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use automerge::{Automerge, ROOT, ReadDoc, transaction::Transactable};
use axum::{Json, Router, extract::State, response::IntoResponse, routing::get};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use parking_lot::Mutex;
use rsa::{
    RsaPrivateKey, RsaPublicKey, pkcs1::EncodeRsaPrivateKey, pkcs8::LineEnding,
    traits::PublicKeyParts,
};
use serde_json::{Value as JsonValue, json};
use tokio::net::TcpListener;

use quarto_git_epochs::registry::doc as regdoc;
use quarto_git_epochs::registry::{self, Entry};
use quarto_hub::auth::{self, AuthConfig};
use quarto_hub::context::{HubConfig, HubContext, SharedContext};
use quarto_hub::git_epochs::{GitTracking, now_ms};
use quarto_hub::server::build_router_with_state;
use quarto_hub::storage::StorageManager;
use quarto_hub::sync::DiskWritePolicy;
use samod::{DocHandle, DocumentId, Repo};
use tempfile::TempDir;

// ── tracing capture: in-process subscriber that retains every event ──

#[derive(Debug, Clone, Default)]
pub struct CapturedEvent {
    /// `tracing::Event::metadata().target()` of the captured event,
    /// retained so tests can filter on `"quarto_hub::audit"`.
    #[allow(dead_code)]
    pub target: String,
    pub fields: HashMap<String, String>,
}

struct CaptureLayer;

impl<S> tracing_subscriber::layer::Layer<S> for CaptureLayer
where
    S: tracing::Subscriber,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut fields = HashMap::new();
        let mut visitor = FieldVisitor(&mut fields);
        event.record(&mut visitor);
        let captured = CapturedEvent {
            target: event.metadata().target().to_string(),
            fields,
        };
        captured_events().lock().push(captured);
    }
}

struct FieldVisitor<'a>(&'a mut HashMap<String, String>);
impl tracing::field::Visit for FieldVisitor<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0
            .insert(field.name().to_string(), format!("{value:?}"));
    }
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.insert(field.name().to_string(), value.to_string());
    }
    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.0.insert(field.name().to_string(), value.to_string());
    }
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.0.insert(field.name().to_string(), value.to_string());
    }
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.0.insert(field.name().to_string(), value.to_string());
    }
}

fn captured_events() -> &'static Mutex<Vec<CapturedEvent>> {
    static EVENTS: OnceLock<Mutex<Vec<CapturedEvent>>> = OnceLock::new();
    EVENTS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn snapshot_events() -> Vec<CapturedEvent> {
    captured_events().lock().clone()
}

pub fn install_tracing_once() {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let _ = tracing_subscriber::registry().with(CaptureLayer).try_init();
    });
}

// ── mock OIDC provider ────────────────────────────────────────────

pub struct MockOidcProvider {
    pub issuer: String,
    pub jwks_url: String,
    encoding_key: EncodingKey,
    kid: String,
}

#[derive(Clone)]
struct MockOidcState {
    jwks_body: Arc<JsonValue>,
    discovery_body: Arc<JsonValue>,
}

impl MockOidcProvider {
    pub async fn start() -> Self {
        // RSA-2048 keypair, one-shot per process via the global init below.
        let (private_pem, jwk, kid) = build_test_keypair();

        let encoding_key =
            EncodingKey::from_rsa_pem(private_pem.as_bytes()).expect("valid PEM for jsonwebtoken");

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let issuer = format!("http://{addr}");
        let jwks_url = format!("{issuer}/.well-known/jwks.json");

        let state = MockOidcState {
            jwks_body: Arc::new(json!({ "keys": [jwk] })),
            discovery_body: Arc::new(json!({
                "issuer": issuer.clone(),
                "jwks_uri": jwks_url.clone(),
            })),
        };

        let app = Router::new()
            .route("/.well-known/openid-configuration", get(serve_discovery))
            .route("/.well-known/jwks.json", get(serve_jwks))
            .with_state(state);

        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        Self {
            issuer,
            jwks_url,
            encoding_key,
            kid,
        }
    }

    fn header(&self) -> Header {
        let mut h = Header::new(Algorithm::RS256);
        h.kid = Some(self.kid.clone());
        h
    }

    pub fn sign(&self, claims: &JsonValue) -> String {
        jsonwebtoken::encode(&self.header(), claims, &self.encoding_key).expect("sign JWT")
    }
}

async fn serve_discovery(State(s): State<MockOidcState>) -> impl IntoResponse {
    Json((*s.discovery_body).clone())
}

async fn serve_jwks(State(s): State<MockOidcState>) -> impl IntoResponse {
    Json((*s.jwks_body).clone())
}

fn build_test_keypair() -> (String, JsonValue, String) {
    static KEYPAIR: OnceLock<(String, JsonValue, String)> = OnceLock::new();
    KEYPAIR
        .get_or_init(|| {
            // OsRng from rsa's re-export — matches the rand_core 0.6 version
            // the rsa crate compiles against (workspace's `rand = 0.9` uses
            // a newer, incompatible rand_core).
            let mut rng = rsa::rand_core::OsRng;
            let private = RsaPrivateKey::new(&mut rng, 2048).expect("RSA-2048 generation");
            let public = RsaPublicKey::from(&private);

            let pem = private
                .to_pkcs1_pem(LineEnding::LF)
                .expect("PKCS#1 PEM encode")
                .to_string();

            let n_bytes = public.n().to_bytes_be();
            let e_bytes = public.e().to_bytes_be();
            let kid = "test-kid-1".to_string();
            let jwk = json!({
                "kty": "RSA",
                "use": "sig",
                "alg": "RS256",
                "kid": kid,
                "n": URL_SAFE_NO_PAD.encode(&n_bytes),
                "e": URL_SAFE_NO_PAD.encode(&e_bytes),
            });

            (pem, jwk, kid)
        })
        .clone()
}

// ── JWT claim helpers ─────────────────────────────────────────────

pub const SPA_CLIENT_ID: &str = "spa.apps.googleusercontent.com";
pub const MCP_CLIENT_ID: &str = "mcp.apps.googleusercontent.com";

#[derive(Clone)]
pub struct ClaimsBuilder {
    iss: String,
    sub: String,
    aud: JsonValue,
    azp: Option<String>,
    email: String,
    email_verified: bool,
    name: Option<String>,
    picture: Option<String>,
    iat: Option<i64>,
    nbf: Option<i64>,
    exp: i64,
    /// OIDC `nonce`, echoed by the IdP from the authorization request.
    /// Omitted from the payload when `None`, which is what a pre-H2
    /// client (or a replayed token from another login) looks like.
    nonce: Option<String>,
}

impl ClaimsBuilder {
    pub fn from_provider(provider: &MockOidcProvider) -> Self {
        let now = chrono::Utc::now().timestamp();
        Self {
            iss: provider.issuer.clone(),
            sub: "bearer-test-sub".to_string(),
            aud: JsonValue::String(SPA_CLIENT_ID.to_string()),
            azp: None,
            email: "user@posit.co".to_string(),
            email_verified: true,
            name: Some("Test User".to_string()),
            picture: None,
            iat: Some(now - 5),
            nbf: None,
            exp: now + 600,
            nonce: None,
        }
    }

    // Builder setter mirroring the JWT claim name; not std::ops::Sub.
    #[allow(clippy::should_implement_trait)]
    pub fn sub(mut self, sub: impl Into<String>) -> Self {
        self.sub = sub.into();
        self
    }
    pub fn aud(mut self, aud: JsonValue) -> Self {
        self.aud = aud;
        self
    }
    pub fn azp(mut self, azp: impl Into<String>) -> Self {
        self.azp = Some(azp.into());
        self
    }
    pub fn no_azp(mut self) -> Self {
        self.azp = None;
        self
    }
    pub fn email(mut self, email: impl Into<String>) -> Self {
        self.email = email.into();
        self
    }
    pub fn email_verified(mut self, v: bool) -> Self {
        self.email_verified = v;
        self
    }
    pub fn iss(mut self, iss: impl Into<String>) -> Self {
        self.iss = iss.into();
        self
    }
    pub fn iat(mut self, iat: i64) -> Self {
        self.iat = Some(iat);
        self
    }
    /// Omit the `iat` claim entirely — OIDC requires it and Google
    /// always sends it, but `OidcClaims.iat` is `Option<i64>`, so the
    /// fail-closed revocation anchor needs this shape covered.
    pub fn no_iat(mut self) -> Self {
        self.iat = None;
        self
    }
    pub fn exp(mut self, exp: i64) -> Self {
        self.exp = exp;
        self
    }
    /// Set the OIDC `nonce` claim (H2). Leave unset to model a token
    /// that carries none.
    pub fn nonce(mut self, nonce: impl Into<String>) -> Self {
        self.nonce = Some(nonce.into());
        self
    }
    pub fn to_value(&self) -> JsonValue {
        let mut v = json!({
            "iss": self.iss,
            "sub": self.sub,
            "aud": self.aud,
            "email": self.email,
            "email_verified": self.email_verified,
            "exp": self.exp,
        });
        let m = v.as_object_mut().unwrap();
        if let Some(azp) = &self.azp {
            m.insert("azp".into(), JsonValue::String(azp.clone()));
        }
        if let Some(name) = &self.name {
            m.insert("name".into(), JsonValue::String(name.clone()));
        }
        if let Some(picture) = &self.picture {
            m.insert("picture".into(), JsonValue::String(picture.clone()));
        }
        if let Some(iat) = self.iat {
            m.insert("iat".into(), JsonValue::Number(iat.into()));
        }
        if let Some(nbf) = self.nbf {
            m.insert("nbf".into(), JsonValue::Number(nbf.into()));
        }
        if let Some(nonce) = &self.nonce {
            m.insert("nonce".into(), JsonValue::String(nonce.clone()));
        }
        v
    }
}

// ── test hub ──────────────────────────────────────────────────────

/// Known session-signing secret for fixture hubs — lets tests mint
/// session tokens out-of-band via `quarto_hub::session` and have the
/// hub accept them.
pub const TEST_SESSION_SECRET: [u8; 32] = [0x42; 32];

/// Session-cookie name in secure (TLS) mode — `__Host-` prefixed (H3).
pub const AUTH_COOKIE_NAME_SECURE: &str = "__Host-quarto_hub_token";

/// Session-cookie name under `--allow-insecure-auth`, and the
/// pre-H3 name everywhere. `__Host-` requires `Secure`, which requires
/// TLS, so insecure mode cannot use the prefixed form.
pub const AUTH_COOKIE_NAME_LEGACY: &str = "quarto_hub_token";

/// Sealed login-state cookie name in secure mode (H2). `__Secure-`
/// rather than `__Host-` because the cookie is scoped to `Path=/auth`,
/// which `__Host-` forbids.
pub const LOGIN_STATE_COOKIE_SECURE: &str = "__Secure-quarto_hub_login";

/// Sealed login-state cookie name under `--allow-insecure-auth`.
pub const LOGIN_STATE_COOKIE_LEGACY: &str = "quarto_hub_login";

/// Inbound transport for a fixture hub (UDS parity tests, bd-mfapk5yl).
/// `Tcp` binds `127.0.0.1:0` as always; `Unix` serves the same router
/// over a filesystem socket in a short-path tempdir. Building a Unix
/// fixture on a non-unix platform panics in `start()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Transport {
    #[default]
    Tcp,
    Unix,
}

pub struct TestHub {
    pub base_url: String,
    pub client: reqwest::Client,
    /// The hub's data dir (`hub.json`, `revocations.json`, …), kept
    /// alive by leaking the TempDir. Exposed so tests can assert
    /// on-disk effects (e.g. revocation persistence).
    pub data_dir: std::path::PathBuf,
    /// Which transport the hub is listening on.
    pub transport: Transport,
    /// The socket path in UDS mode (`None` for TCP). Clients pair it
    /// with the placeholder authority `ws://localhost/ws`.
    pub socket_path: Option<std::path::PathBuf>,
}

/// Configurable fixture hub. Defaults: standalone mode, two allowlisted
/// audiences (SPA + MCP), no email/domain allowlist,
/// `allow_insecure_auth = true`, no pinned session secret.
pub struct TestHubBuilder {
    allowed_domains: Option<Vec<String>>,
    allow_insecure_auth: bool,
    session_secret: Option<[u8; 32]>,
    previous_session_secret: Option<[u8; 32]>,
    google_provider: bool,
    auth_disabled: bool,
    banned_subs: Vec<String>,
    not_before_subs: Vec<(String, i64)>,
    transport: Transport,
}

impl Default for TestHubBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl TestHubBuilder {
    pub fn new() -> Self {
        Self {
            allowed_domains: None,
            allow_insecure_auth: true,
            session_secret: None,
            previous_session_secret: None,
            google_provider: false,
            auth_disabled: false,
            banned_subs: Vec::new(),
            not_before_subs: Vec::new(),
            transport: Transport::Tcp,
        }
    }

    /// Serve the fixture hub over a filesystem unix socket instead of
    /// TCP (`Transport::Unix`). The router is identical — only the
    /// listener changes, which is exactly the parity property the UDS
    /// transport tests assert.
    pub fn transport(mut self, transport: Transport) -> Self {
        self.transport = transport;
        self
    }

    /// Start the hub with `auth_config: None` — the no-auth deployment
    /// shape. Auth-conditional routes (`/auth/session`,
    /// `/auth/callback`) must not be registered.
    pub fn auth_disabled(mut self) -> Self {
        self.auth_disabled = true;
        self
    }

    pub fn allowed_domains(mut self, domains: &[&str]) -> Self {
        self.allowed_domains = Some(domains.iter().map(|d| d.to_string()).collect());
        self
    }

    /// `allow_insecure_auth = false` (enables e.g. the WS-Origin check).
    pub fn secure(mut self) -> Self {
        self.allow_insecure_auth = false;
        self
    }

    /// Pin the hub's session-signing secret by pre-writing `hub.json`
    /// into the data dir before `StorageManager` initializes.
    pub fn session_secret(mut self, secret: [u8; 32]) -> Self {
        self.session_secret = Some(secret);
        self
    }

    /// Configure a graceful-rotation overlap: `previous_session_secret`
    /// + `session_secret_rotated_at = now` in the pre-written
    /// `hub.json`. Combine with [`Self::session_secret`] (the new
    /// current secret).
    pub fn previous_session_secret(mut self, secret: [u8; 32]) -> Self {
        self.previous_session_secret = Some(secret);
        self
    }

    /// Mark the provider as Google so provider-specific surface (the
    /// `POST /auth/callback` form-post route, double-submit CSRF) is
    /// registered. The issuer still points at the mock provider.
    pub fn google_provider(mut self) -> Self {
        self.google_provider = true;
        self
    }

    /// Pre-write `revocations.json` with ban entries before the hub
    /// starts — exactly the documented operator ban procedure (edit the
    /// file with the hub stopped; enforced after startup).
    pub fn banned_subs(mut self, subs: &[&str]) -> Self {
        self.banned_subs = subs.iter().map(|s| s.to_string()).collect();
        self
    }

    /// Pre-write `revocations.json` `not_before` entries (the on-disk
    /// shape a `logout-everywhere` leaves behind) before the hub starts.
    pub fn not_before_subs(mut self, entries: &[(&str, i64)]) -> Self {
        self.not_before_subs = entries.iter().map(|(s, t)| (s.to_string(), *t)).collect();
        self
    }

    pub async fn start(self, provider: &MockOidcProvider) -> TestHub {
        // Auth config carries TWO audiences: SPA primary + MCP additional.
        // Construct directly (bypassing AuthConfig::new) so we can use the
        // mock provider's http:// issuer URL.
        let auth_config = AuthConfig {
            client_id: SPA_CLIENT_ID.to_string(),
            additional_audiences: vec![MCP_CLIENT_ID.to_string()],
            issuer: provider.issuer.clone(),
            image_domains: vec!["lh3.googleusercontent.com".to_string()],
            allowed_emails: None,
            allowed_domains: self.allowed_domains,
            provider: if self.google_provider {
                auth::OidcProvider::Google
            } else {
                auth::OidcProvider::Generic
            },
        };

        // Standalone HubContext so we don't need a project on disk.
        let temp = tempfile::TempDir::new().unwrap();

        // Pre-write hub.json with the pinned session secret; the
        // StorageManager loads (and preserves) it at init.
        if let Some(secret) = self.session_secret {
            let mut config = serde_json::json!({
                "version": 1,
                "created_at": "0",
                "session_secret": hex::encode(secret),
            });
            if let Some(previous) = self.previous_session_secret {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
                let map = config.as_object_mut().unwrap();
                map.insert(
                    "previous_session_secret".into(),
                    serde_json::json!(hex::encode(previous)),
                );
                map.insert("session_secret_rotated_at".into(), serde_json::json!(now));
            }
            std::fs::write(temp.path().join("hub.json"), config.to_string()).unwrap();
        }

        // Pre-write revocations.json with ban / not_before entries (the
        // documented stopped-hub operator procedure).
        if !self.banned_subs.is_empty() || !self.not_before_subs.is_empty() {
            let not_before: serde_json::Map<String, serde_json::Value> = self
                .not_before_subs
                .iter()
                .map(|(sub, ts)| (sub.clone(), serde_json::json!(ts)))
                .collect();
            let revocations = serde_json::json!({
                "version": 1,
                "not_before": not_before,
                "banned": self.banned_subs,
            });
            std::fs::write(
                temp.path().join("revocations.json"),
                revocations.to_string(),
            )
            .unwrap();
        }

        let data_dir = temp.path().to_path_buf();
        let storage = StorageManager::new_standalone(temp.path()).unwrap();
        // Keep the TempDir alive for the hub's lifetime by leaking it —
        // tests are short-lived; the TempDir would otherwise drop before
        // the hub finishes.
        Box::leak(Box::new(temp));

        let config = HubConfig {
            port: 0,
            host: "127.0.0.1".to_string(),
            sync_interval_secs: None,
            watch_enabled: false,
            auth_config: (!self.auth_disabled).then_some(auth_config),
            allow_insecure_auth: self.allow_insecure_auth,
            register_root_ws: false,
            ..HubConfig::default()
        };

        let ctx = HubContext::new(storage, config).await.unwrap();
        let ctx: SharedContext = Arc::new(ctx);

        // Inject the auth state ourselves, bypassing OIDC discovery so the
        // mock provider's http:// URLs are usable in tests. Skipped for a
        // no-auth hub, which has no JWKS decoder to install.
        if !self.auth_disabled {
            let audiences = vec![SPA_CLIENT_ID.to_string(), MCP_CLIENT_ID.to_string()];
            let auth_state = auth::build_auth_state_from_parts(
                provider.jwks_url.clone(),
                vec![Algorithm::RS256],
                audiences,
                provider.issuer.clone(),
            )
            .await
            .expect("build auth state");
            ctx.set_auth_state(auth_state).expect("set auth state");
        }

        let router = build_router_with_state(ctx.clone()).await.unwrap();
        let router = router.with_state(ctx);

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();

        match self.transport {
            Transport::Tcp => {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = listener.local_addr().unwrap();
                let base_url = format!("http://{addr}");

                tokio::spawn(async move {
                    axum::serve(listener, router).await.unwrap();
                });

                TestHub {
                    base_url,
                    client,
                    data_dir,
                    transport: Transport::Tcp,
                    socket_path: None,
                }
            }
            #[cfg(unix)]
            Transport::Unix => {
                // Short path: `sun_path` is 104 bytes on macOS.
                let sock_dir = tempfile::Builder::new().prefix("q2h").tempdir().unwrap();
                let socket_path = sock_dir.path().join("h.sock");
                // Leak like the data dir: fixture lifetime == test process.
                Box::leak(Box::new(sock_dir));

                let listener = tokio::net::UnixListener::bind(&socket_path).unwrap();
                tokio::spawn(async move {
                    axum::serve(listener, router).await.unwrap();
                });

                TestHub {
                    base_url: "http://localhost".to_string(),
                    client,
                    data_dir,
                    transport: Transport::Unix,
                    socket_path: Some(socket_path),
                }
            }
            #[cfg(not(unix))]
            Transport::Unix => panic!("Transport::Unix is only available on unix platforms"),
        }
    }
}

impl TestHub {
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    /// `GET /health` — `Authenticated` extractor required.
    pub fn get_health(&self) -> reqwest::RequestBuilder {
        self.client.get(self.url("/health"))
    }

    pub fn get_auth_me(&self) -> reqwest::RequestBuilder {
        self.client.get(self.url("/auth/me"))
    }

    pub fn post_auth_logout(&self) -> reqwest::RequestBuilder {
        self.client.post(self.url("/auth/logout"))
    }

    /// Extract the session-cookie value from a response's `Set-Cookie`
    /// headers, plus the full attribute string. Returns `None` when no
    /// auth cookie was set.
    ///
    /// The hub's cookie name is mode-dependent (H3): `__Host-`-prefixed
    /// under TLS, bare under `--allow-insecure-auth`. The prefixed name
    /// is checked **first** so a secure-mode mint — which also emits a
    /// legacy-name *clear* — yields the real token, not the clear.
    pub fn set_auth_cookie(resp: &reqwest::Response) -> Option<(String, String)> {
        Self::find_set_cookie(resp, AUTH_COOKIE_NAME_SECURE)
            .or_else(|| Self::find_set_cookie(resp, AUTH_COOKIE_NAME_LEGACY))
    }

    /// Extract a specific `Set-Cookie` by cookie name, as
    /// `(value, full_attribute_string)`.
    pub fn find_set_cookie(resp: &reqwest::Response, name: &str) -> Option<(String, String)> {
        let prefix = format!("{name}=");
        resp.headers()
            .get_all(http::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.starts_with(&prefix))
            .map(|v| {
                let value = v
                    .strip_prefix(&prefix)
                    .unwrap()
                    .split(';')
                    .next()
                    .unwrap()
                    .to_string();
                (value, v.to_string())
            })
    }

    /// WS upgrade — we drive it through reqwest as a plain GET with the
    /// upgrade headers, since axum decides 101 vs error status from
    /// inside the handler before the actual ws library kicks in.
    pub fn ws_upgrade(&self) -> reqwest::RequestBuilder {
        self.client
            .get(self.url("/ws"))
            .header("connection", "Upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGVzdHNvY2tleS0xMjM0NTY3OA==")
    }

    /// `ws://` URL of the sync endpoint (`/ws`). In UDS mode this is the
    /// placeholder authority `ws://localhost/ws` that clients pair with
    /// [`Self::socket_path`].
    #[cfg(unix)]
    pub fn ws_url(&self) -> String {
        let base = self.base_url.replacen("http", "ws", 1);
        format!("{base}/ws")
    }
}

// ── UDS-mode HTTP probing ─────────────────────────────────────────

/// Minimal HTTP/1.1 GET over a unix socket — reqwest cannot dial one.
/// Returns `(status, body)`. Sends `Connection: close` so the response
/// ends at EOF.
#[cfg(unix)]
pub async fn unix_http_get(socket_path: &std::path::Path, path: &str) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::net::UnixStream::connect(socket_path)
        .await
        .expect("connect unix socket");
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8_lossy(&buf);
    let status: u16 = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .expect("HTTP status line");
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, body)
}

/// A samod [`Dialer`](samod::Dialer) over a filesystem unix socket —
/// **test-only**. No shipped UDS client exists: the UDS plan descoped
/// its Phase-3 dialer (bd-9mpnaslv), and the trusted-proxy shape fronts
/// the socket with an operator proxy. The parity tests use this to
/// prove the UDS listener carries the full sync protocol.
#[cfg(unix)]
pub struct UnixWsDialer {
    path: std::path::PathBuf,
    url: url::Url,
}

#[cfg(unix)]
impl UnixWsDialer {
    pub fn new(path: std::path::PathBuf) -> Self {
        Self {
            path,
            // Placeholder authority — the UDS listener serves the same
            // router, so the request line is the usual `GET /ws`.
            url: url::Url::parse("ws://localhost/ws").unwrap(),
        }
    }
}

#[cfg(unix)]
impl samod::Dialer for UnixWsDialer {
    type Error = std::convert::Infallible;

    fn url(&self) -> url::Url {
        self.url.clone()
    }

    fn connect(
        &self,
    ) -> futures::future::BoxFuture<'static, Result<samod::Transport, samod::DialError<Self::Error>>>
    {
        let path = self.path.clone();
        let url = self.url.clone();
        Box::pin(async move {
            use futures::{SinkExt, StreamExt};
            use tungstenite::client::IntoClientRequest as _;

            let stream = tokio::net::UnixStream::connect(&path)
                .await
                .map_err(samod::DialError::transient)?;
            let request = url
                .as_str()
                .into_client_request()
                .map_err(samod::DialError::transient)?;
            let (ws, _) = tokio_tungstenite::client_async(request, stream)
                .await
                .map_err(samod::DialError::transient)?;
            let (write, read) = ws.split();

            // Mirrors samod's private ws_to_bytes: binary frames carry
            // sync bytes, control frames drop, text is a protocol error.
            let msg_stream = read
                .filter_map(|res| async move {
                    match res {
                        Ok(tungstenite::Message::Binary(data)) => Some(Ok(data.to_vec())),
                        Ok(tungstenite::Message::Text(_)) => Some(Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "unexpected text message on sync websocket",
                        ))),
                        Ok(_) => None,
                        Err(e) => {
                            Some(Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))
                        }
                    }
                })
                .boxed();
            let msg_sink = write
                .sink_map_err(|e| std::io::Error::new(std::io::ErrorKind::BrokenPipe, e))
                .with(|bytes: Vec<u8>| {
                    futures::future::ready(Ok::<tungstenite::Message, std::io::Error>(
                        tungstenite::Message::Binary(bytes.into()),
                    ))
                });

            Ok(samod::Transport::new(msg_stream, msg_sink))
        })
    }
}

// ── subprocess fixtures (real `hub` binary, UDS server tests) ─────

/// Path to the `hub` binary under test, built by cargo alongside the
/// integration binary.
pub const HUB_BIN: &str = env!("CARGO_BIN_EXE_hub");

/// A short-lived tempdir for socket + data-dir paths. Component names
/// stay tiny: `sun_path` is 104 bytes on macOS.
pub struct SockDir(std::path::PathBuf);

impl SockDir {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("q2u-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// `h.sock` directly inside the dir.
    pub fn sock(&self) -> std::path::PathBuf {
        self.0.join("h.sock")
    }

    /// A data-dir path (not yet created — the hub creates it).
    pub fn data(&self, tag: &str) -> std::path::PathBuf {
        self.0.join(tag)
    }

    /// A child path (not yet created).
    pub fn child(&self, name: &str) -> std::path::PathBuf {
        self.0.join(name)
    }
}

impl Drop for SockDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run the hub to completion expecting an immediate validation failure;
/// returns `(status, stderr)`.
pub fn run_hub_expect_failure(args: &[&str]) -> (std::process::ExitStatus, String) {
    let out = std::process::Command::new(HUB_BIN)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("run hub");
    assert!(
        !out.status.success(),
        "hub unexpectedly succeeded: args {args:?}"
    );
    (
        out.status,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// A spawned hub with its stderr captured for diagnostics. SIGKILLs the
/// child on drop so a failed assertion can't leak a running hub.
#[cfg(unix)]
pub struct HubChild {
    child: std::process::Child,
    stderr: std::sync::Arc<std::sync::Mutex<String>>,
}

#[cfg(unix)]
impl HubChild {
    pub fn spawn(args: &[&str]) -> Self {
        use std::io::Read as _;
        use std::process::{Command, Stdio};

        let mut child = Command::new(HUB_BIN)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn hub");
        let mut pipe = child.stderr.take().unwrap();
        let stderr = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let sink = std::sync::Arc::clone(&stderr);
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            *sink.lock().unwrap() = String::from_utf8_lossy(&buf).into_owned();
        });
        Self { child, stderr }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn exited(&mut self) -> bool {
        self.child.try_wait().unwrap().is_some()
    }

    pub fn stderr_text(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }

    pub fn wait_for_exit(&mut self, timeout: std::time::Duration) -> std::process::ExitStatus {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "hub did not exit within {timeout:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

#[cfg(unix)]
impl Drop for HubChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Wait until the hub answers connections on `sock`, panicking early if
/// the child exits first (with its captured stderr in the message).
#[cfg(unix)]
pub async fn wait_for_hub(
    child: &mut HubChild,
    sock: &std::path::Path,
    timeout: std::time::Duration,
) {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if child.exited() {
            panic!(
                "hub exited before listening on {}; stderr:\n{}",
                sock.display(),
                child.stderr_text()
            );
        }
        if tokio::net::UnixStream::connect(sock).await.is_ok() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!(
        "hub did not listen on {} within {timeout:?}; stderr:\n{}",
        sock.display(),
        child.stderr_text()
    );
}

/// SIGTERM a child process (graceful-shutdown tests).
#[cfg(unix)]
pub fn sigterm(pid: u32) {
    unsafe { libc::kill(pid as i32, libc::SIGTERM) };
}

/// An ephemeral TCP port that is free right now.
#[cfg(unix)]
pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// First line of a command's stdout, trimmed (uid/gid resolution).
#[cfg(unix)]
pub fn command_stdout(program: &str, args: &[&str]) -> String {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("spawn {program}: {e}"));
    assert!(
        out.status.success(),
        "{program} {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

// ── git-epochs rig: a real in-process hub over a temporary git repository ──
// Moved from `git_epochs.rs` (GS-5) so the scenario interpreter can share it.

pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub struct Rig {
    pub ctx: Arc<HubContext>,
    pub dir: PathBuf,
    pub data: PathBuf,
    pub policy: DiskWritePolicy,
    pub _project: TempDir,
    pub _data: TempDir,
}

pub fn config(policy: DiskWritePolicy, tracking: GitTracking) -> HubConfig {
    HubConfig {
        port: 0,
        sync_interval_secs: None,
        watch_enabled: false,
        register_root_ws: false,
        disk_write_policy: policy,
        git_tracking: tracking,
        ..HubConfig::default()
    }
}

impl Rig {
    pub async fn new(policy: DiskWritePolicy, files: &[(&str, &[u8])]) -> Rig {
        Self::build(policy, files, GitTracking::Track, true).await
    }

    pub async fn build(
        policy: DiskWritePolicy,
        files: &[(&str, &[u8])],
        tracking: GitTracking,
        commit: bool,
    ) -> Rig {
        let project = TempDir::new().unwrap();
        let dir = project.path().canonicalize().unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["config", "user.email", "t@example.com"]);
        git(&dir, &["config", "user.name", "T"]);
        git(&dir, &["config", "core.autocrlf", "false"]);
        for (name, bytes) in files {
            let p = dir.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        }
        if commit {
            git(&dir, &["add", "-A"]);
            git(&dir, &["commit", "-q", "-m", "init"]);
        }
        Self::adopt_with(project, policy, tracking).await
    }

    /// Starts a hub over a repository that already exists (the scenario interpreter builds it with plain git
    /// first: an unborn repository is off, and files get documents at startup, so the hub starts after the
    /// first commit). `project` keeps the directory alive.
    pub async fn adopt(project: TempDir, policy: DiskWritePolicy) -> Rig {
        Self::adopt_with(project, policy, GitTracking::Track).await
    }

    async fn adopt_with(project: TempDir, policy: DiskWritePolicy, tracking: GitTracking) -> Rig {
        let dir = project.path().canonicalize().unwrap();
        let data = TempDir::new().unwrap();
        let data_path = data.path().canonicalize().unwrap();
        let rig = Rig {
            ctx: Self::start(&dir, &data_path, policy, tracking).await,
            dir,
            data: data_path,
            policy,
            _project: project,
            _data: data,
        };
        rig.ctx.sync_all().await;
        rig
    }

    pub async fn start(
        dir: &Path,
        data: &Path,
        policy: DiskWritePolicy,
        tracking: GitTracking,
    ) -> Arc<HubContext> {
        let storage = StorageManager::new_with_data_dir(dir, data).unwrap();
        Arc::new(
            HubContext::new(storage, config(policy, tracking))
                .await
                .unwrap(),
        )
    }

    /// Stops the hub and starts a new one over the same project and data directories.
    pub async fn restart(&mut self) {
        self.restart_with(GitTracking::Track).await;
    }

    pub async fn restart_with(&mut self, tracking: GitTracking) {
        self.restart_inner(tracking, |_| {}).await;
    }

    /// Like `restart`, but runs `edit` on the data directory after the old hub has stopped and before the new one
    /// starts, so a test can plant persisted state (`sync-state.json`) the new hub reads at startup.
    pub async fn restart_after(&mut self, edit: impl FnOnce(&Path)) {
        self.restart_inner(GitTracking::Track, edit).await;
    }

    async fn restart_inner(&mut self, tracking: GitTracking, edit: impl FnOnce(&Path)) {
        self.ctx.shutdown().await;
        // The data directory is locked until the old context is dropped, so park a throwaway context in its
        // place first.
        let scratch = TempDir::new().unwrap();
        let scratch_data = TempDir::new().unwrap();
        let parked = Self::start(
            scratch.path(),
            scratch_data.path(),
            self.policy,
            GitTracking::Ignore,
        )
        .await;
        drop(std::mem::replace(&mut self.ctx, parked));
        edit(&self.data);
        self.ctx = Self::start(&self.dir, &self.data, self.policy, tracking).await;
    }

    pub fn git(&self, args: &[&str]) -> String {
        git(&self.dir, args)
    }

    pub fn write(&self, rel: &str, content: &str) {
        let p = self.dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.dir.join(rel)).unwrap()
    }

    /// Two ticks a quiet window apart: the first sees the change, the second decides.
    pub async fn settle(&self) {
        let t = now_ms();
        self.ctx.git_tick_at(t).await;
        self.ctx.git_tick_at(t + 1_100).await;
    }

    pub fn doc_id(&self, rel: &str) -> String {
        self.ctx
            .index()
            .get_file(rel)
            .unwrap_or_else(|| panic!("{rel} not in index"))
    }

    pub async fn handle(&self, doc_id: &str) -> DocHandle {
        find(self.ctx.repo(), doc_id).await
    }

    pub async fn text(&self, rel: &str) -> String {
        text_of(&self.handle(&self.doc_id(rel)).await)
    }

    /// A browser-style edit: replaces the doc's text.
    pub async fn edit_doc(&self, doc_id: &str, new_text: &str) {
        let h = self.handle(doc_id).await;
        h.with_document(|d| {
            d.transact::<_, _, automerge::AutomergeError>(|tx| {
                let (_, obj) = tx.get(ROOT, "text")?.unwrap();
                tx.update_text(&obj, new_text)?;
                Ok(())
            })
            .unwrap();
        });
    }

    pub fn sidecar(&self) -> DocHandle {
        self.ctx
            .git_epochs()
            .expect("tracking")
            .sidecar_doc()
            .expect("sidecar exists")
    }

    pub fn view(&self) -> registry::RegistryView {
        self.sidecar().with_document(|d| regdoc::view_of(&*d))
    }

    pub fn entry_for(&self, rel: &str, blob: &str) -> Vec<Entry> {
        self.view()
            .entries
            .into_iter()
            .filter(|e| e.path == rel && e.blob == blob)
            .collect()
    }

    pub fn index_changes_since(&self, heads: &[automerge::ChangeHash]) -> usize {
        self.ctx
            .index()
            .handle()
            .with_document(|d| d.get_changes(heads).len())
    }

    pub fn index_heads(&self) -> Vec<automerge::ChangeHash> {
        self.ctx.index().handle().with_document(|d| d.get_heads())
    }

    pub fn blob_of(&self, rev: &str, rel: &str) -> String {
        self.git(&["rev-parse", &format!("{rev}:{rel}")])
    }
}

pub fn text_of(handle: &DocHandle) -> String {
    handle.with_document(|doc| {
        let (_, obj) = doc.get(ROOT, "text").unwrap().unwrap();
        doc.text(&obj).unwrap()
    })
}

pub async fn find(repo: &Repo, doc_id: &str) -> DocHandle {
    let bare = doc_id.strip_prefix("automerge:").unwrap_or(doc_id);
    repo.find(DocumentId::from_str(bare).unwrap())
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("doc {doc_id} not found"))
}

/// A doc id this hub can never fetch: the doc lives in another repo.
pub async fn unreachable_doc_id(text: &str) -> String {
    let other = Repo::build_tokio()
        .with_storage(samod::storage::InMemoryStorage::new())
        .load()
        .await;
    let mut doc = Automerge::new();
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        let obj = tx.put_object(ROOT, "text", automerge::ObjType::Text)?;
        tx.update_text(&obj, text)?;
        Ok(())
    })
    .unwrap();
    let h = other.create(doc).await.unwrap();
    h.document_id().to_string()
}

/// A binary doc id this hub can never fetch (the twin of [`unreachable_doc_id`]).
pub async fn unreachable_binary_doc_id(bytes: &[u8]) -> String {
    let other = Repo::build_tokio()
        .with_storage(samod::storage::InMemoryStorage::new())
        .load()
        .await;
    let doc =
        quarto_hub::resource::create_binary_document(bytes, "application/octet-stream").unwrap();
    other.create(doc).await.unwrap().document_id().to_string()
}

/// Which kind of document `foreign_doc` builds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocKind {
    Text,
    Binary,
}

/// A document in `repo` that no index entry lists, holding `content` (a text document, or a binary one).
pub async fn foreign_doc(repo: &Repo, kind: DocKind, content: &[u8]) -> DocHandle {
    let doc = match kind {
        DocKind::Text => {
            let mut doc = Automerge::new();
            doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                let obj = tx.put_object(ROOT, "text", automerge::ObjType::Text)?;
                tx.update_text(&obj, String::from_utf8_lossy(content))?;
                Ok(())
            })
            .unwrap();
            doc
        }
        DocKind::Binary => {
            quarto_hub::resource::create_binary_document(content, "application/octet-stream")
                .unwrap()
        }
    };
    repo.create(doc).await.unwrap()
}
