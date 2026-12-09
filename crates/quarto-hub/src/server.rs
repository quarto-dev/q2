//! HTTP server setup and routing

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{
        Form, FromRef, FromRequestParts, Path, Query, State,
        ws::{WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, request::Parts},
    response::{IntoResponse, Redirect},
    routing::{get, post},
};
use cookie::SameSite;
use samod::DocumentId;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;
use tracing::{debug, info};

use crate::auth;
use crate::context::{HubConfig, HubContext, SharedContext};
use crate::error::Result;
use crate::storage::StorageManager;
use crate::watch::{FileWatcher, WatchConfig, WatchEvent};

/// Extract peer_id and storage_id as clean display strings from a `PeerInfo`.
pub(crate) fn format_peer_info(info: Option<&samod::PeerInfo>) -> (String, String) {
    match info {
        Some(info) => (
            info.peer_id.to_string(),
            info.storage_id
                .as_ref()
                .map_or_else(|| "-".to_string(), |s| s.to_string()),
        ),
        None => ("-".to_string(), "-".to_string()),
    }
}

/// Health check response
#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_root: Option<String>,
    qmd_file_count: usize,
    index_document_id: String,
}

/// List of discovered files (from filesystem)
#[derive(Serialize)]
struct FilesResponse {
    qmd_files: Vec<String>,
}

/// Document entry in the index
#[derive(Serialize)]
struct DocumentEntry {
    path: String,
    document_id: String,
}

/// List of documents (from index)
#[derive(Serialize)]
struct DocumentsResponse {
    documents: Vec<DocumentEntry>,
}

/// Single document response
#[derive(Serialize)]
struct DocumentResponse {
    document_id: String,
    path: Option<String>,
    // For now we just return metadata; actual content would require
    // serializing the automerge document which is a future task
}

/// Error response
#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

/// Update document request
#[derive(Deserialize)]
struct UpdateDocumentRequest {
    // For testing: just a simple key-value pair to put in the document
    key: String,
    value: String,
}

/// Build a Content-Security-Policy header value from the auth configuration.
///
/// Defense-in-depth against XSS: even with HttpOnly cookies eliminating
/// credential theft, XSS can still make authenticated requests from the
/// victim's browser. CSP limits what injected scripts can do.
///
/// The CSP is constructed dynamically from the OIDC issuer origin and
/// configured image domains (for profile pictures).
///
/// The issuer URL and image domains are validated at [`auth::AuthConfig`]
/// construction time, so this function cannot fail from invalid config.
/// The Typst package registry. The in-browser PDF compiler downloads `@preview`
/// package tarballs from it (`resources/typst-wasm.json`, `package_registry`); it
/// is the only origin besides the hub and the OIDC issuer that `connect-src` allows.
const TYPST_PACKAGE_REGISTRY: &str = "https://packages.typst.org";

fn build_csp(config: &auth::AuthConfig) -> String {
    let issuer_origin = config.issuer_origin();

    let img_src = config
        .image_domains
        .iter()
        .map(|d| format!("https://{d}"))
        .collect::<Vec<_>>()
        .join(" ");

    format!(
        "default-src 'self'; \
         script-src 'self' {issuer_origin}; \
         style-src 'self' 'unsafe-inline'; \
         font-src 'self'; \
         img-src 'self' data: {img_src}; \
         connect-src 'self' {issuer_origin} {TYPST_PACKAGE_REGISTRY}; \
         frame-src {issuer_origin}"
    )
}

/// Cookie name for the hub authentication token in secure (TLS) mode.
///
/// The `__Host-` prefix is a browser-enforced binding: a cookie with
/// this name is only accepted if it carries `Secure`, `Path=/`, and
/// **no** `Domain`. That makes it un-tossable — a sibling subdomain
/// (`evil.example.com` setting `Domain=example.com`) cannot plant one,
/// which is the session-fixation vector the bare name leaves open (H3).
const AUTH_COOKIE_NAME_SECURE: &str = "__Host-quarto_hub_token";

/// Cookie name under `--allow-insecure-auth`, and the pre-H3 name
/// everywhere. `__Host-` *requires* `Secure`, which requires TLS, so
/// plain-HTTP dev mode cannot use the prefixed form.
const AUTH_COOKIE_NAME_LEGACY: &str = "quarto_hub_token";

/// The session-cookie name for the current TLS mode.
///
/// Mint, extract, clear, and the sliding-re-issue layer all resolve the
/// name through here, so the two modes can never disagree about which
/// cookie is the credential.
fn auth_cookie_name(secure: bool) -> &'static str {
    if secure {
        AUTH_COOKIE_NAME_SECURE
    } else {
        AUTH_COOKIE_NAME_LEGACY
    }
}

/// Cookie carrying the sealed login-state blob in secure mode (H2).
///
/// `__Secure-` rather than `__Host-`: the cookie is scoped to
/// `Path=/auth`, which `__Host-` forbids. The cookie-tossing risk that
/// `__Host-` would cover is already covered here by the HMAC — a tossed
/// blob cannot be forged, and a *replayed* one is bounded by its `exp`.
const LOGIN_STATE_COOKIE_SECURE: &str = "__Secure-quarto_hub_login";

/// Login-state cookie name under `--allow-insecure-auth`, where neither
/// `__Secure-` nor `SameSite=None` can work (both require TLS).
const LOGIN_STATE_COOKIE_LEGACY: &str = "quarto_hub_login";

/// The login-state cookie name for the current TLS mode.
fn login_state_cookie_name(secure: bool) -> &'static str {
    if secure {
        LOGIN_STATE_COOKIE_SECURE
    } else {
        LOGIN_STATE_COOKIE_LEGACY
    }
}

/// Build the `Set-Cookie` carrying a sealed login-state blob.
///
/// `SameSite=None` in secure mode is **load-bearing, not laxity**:
/// Google delivers the credential by cross-site form POST to
/// `/auth/callback`, and a `Lax` cookie is not attached to that. (The
/// `g_csrf` cookie only survives it via Chrome's 2-minute
/// Lax-by-default grace period — not something to depend on.) Since
/// `SameSite=None` requires `Secure`, insecure mode falls back to `Lax`;
/// the callback skips enforcement there anyway.
///
/// `Path=/auth` scopes it to the two routes that use it: this cookie is
/// attached to a cross-site POST, so it should not ride along on
/// anything else.
fn build_login_state_cookie(blob: &str, secure: bool) -> String {
    let mut builder = cookie::Cookie::build((login_state_cookie_name(secure), blob))
        .http_only(true)
        .path("/auth")
        .max_age(time::Duration::seconds(
            crate::login_state::LOGIN_STATE_TTL_SECS,
        ));
    builder = if secure {
        builder.secure(true).same_site(SameSite::None)
    } else {
        builder.same_site(SameSite::Lax)
    };
    builder.build().to_string()
}

/// Build a `Set-Cookie` that clears the login-state cookie.
///
/// The blob is single-use: the callback clears it on **every** exit path,
/// so one pre-flight can complete at most one login.
fn build_clear_login_state_cookie(secure: bool) -> String {
    let mut builder = cookie::Cookie::build((login_state_cookie_name(secure), ""))
        .http_only(true)
        .path("/auth")
        .max_age(time::Duration::ZERO);
    builder = if secure {
        builder.secure(true).same_site(SameSite::None)
    } else {
        builder.same_site(SameSite::Lax)
    };
    builder.build().to_string()
}

/// Read the sealed login-state blob from the `Cookie` header.
fn login_state_cookie(headers: &HeaderMap, secure: bool) -> Option<String> {
    let name = login_state_cookie_name(secure);
    let cookies = headers.get("cookie")?.to_str().ok()?;
    cookies
        .split(';')
        .filter_map(|s| cookie::Cookie::parse(s.trim()).ok())
        .find(|c| c.name() == name)
        .map(|c| c.value().to_owned())
        .filter(|v| !v.is_empty())
}

/// JSON error body for auth failures, so clients can distinguish
/// 401 auth errors from other HTTP errors programmatically.
fn unauthorized() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({"error": "unauthorized"})),
    )
}

/// Source the credential was attached on. Cookie-authenticated
/// requests still require CSRF + WS-Origin checks (browsers attach
/// cookies automatically); Bearer-authenticated requests come from
/// non-browser clients (hub-mcp) which are not subject to either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialKind {
    Cookie,
    Bearer,
}

impl CredentialKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            CredentialKind::Cookie => "cookie",
            CredentialKind::Bearer => "bearer",
        }
    }
}

/// A request's auth credential, normalized to the JWT it carries.
#[derive(Debug, Clone)]
pub enum Credential {
    Cookie(String),
    Bearer(String),
}

impl Credential {
    pub fn token(&self) -> &str {
        match self {
            Credential::Cookie(t) | Credential::Bearer(t) => t,
        }
    }
    pub fn kind(&self) -> CredentialKind {
        match self {
            Credential::Cookie(_) => CredentialKind::Cookie,
            Credential::Bearer(_) => CredentialKind::Bearer,
        }
    }
}

/// Failure mode for [`extract_credential`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialError {
    /// Both `Cookie` and `Authorization: Bearer` were attached. We
    /// reject with HTTP 400 + body `{"error":"conflicting_credentials"}`
    /// rather than picking one — the auth-confusion CVE shape this
    /// rule blocks is what drove Phase 2 of the device-flow plan.
    Conflicting,
    /// `Authorization` header present but the scheme is not `Bearer`
    /// (we explicitly reject `Basic`, `Token`, etc.). 401, never 400.
    UnsupportedScheme,
}

/// Extract a Cookie/Bearer credential from request headers.
///
/// Returns:
///   * `Ok(Some(Credential::Cookie))` — cookie present, no Authorization.
///   * `Ok(Some(Credential::Bearer))` — Authorization: Bearer present,
///     no cookie.
///   * `Ok(None)` — neither attached (anonymous request).
///   * `Err(Conflicting)` — both attached. Caller maps to 400.
///   * `Err(UnsupportedScheme)` — non-Bearer Authorization. Caller maps
///     to 401.
///
/// The dual-credential 400 rule MUST run before CSRF / WS-Origin
/// checks: a request that smuggles a stolen Bearer with a same-origin
/// cookie must not be silently routed through one credential path or
/// the other.
///
/// `secure` selects which cookie name counts as the credential — see
/// [`auth_cookie_name`]. Callers pass `!ctx.allow_insecure_auth()`.
pub fn extract_credential(
    headers: &HeaderMap,
    secure: bool,
) -> std::result::Result<Option<Credential>, CredentialError> {
    let cookie = cookie_token(headers, secure);
    let auth_header = headers.get(http::header::AUTHORIZATION);

    let bearer = match auth_header {
        Some(value) => {
            let raw = value
                .to_str()
                .map_err(|_| CredentialError::UnsupportedScheme)?;
            let trimmed = raw.trim();
            // `Bearer <token>` (case-insensitive scheme per RFC 6750 §2.1).
            if let Some(token) = trimmed
                .strip_prefix("Bearer ")
                .or_else(|| trimmed.strip_prefix("bearer "))
            {
                let token = token.trim();
                if token.is_empty() {
                    return Err(CredentialError::UnsupportedScheme);
                }
                Some(token.to_string())
            } else {
                return Err(CredentialError::UnsupportedScheme);
            }
        }
        None => None,
    };

    match (cookie, bearer) {
        (Some(_), Some(_)) => Err(CredentialError::Conflicting),
        (Some(c), None) => Ok(Some(Credential::Cookie(c))),
        (None, Some(b)) => Ok(Some(Credential::Bearer(b))),
        (None, None) => Ok(None),
    }
}

/// JSON error body for dual-credential rejection. Stable shape — the
/// `error` discriminator is consumed by hub-mcp's connection manager
/// to detect the auth-confusion case without parsing free-form text.
fn conflicting_credentials() -> (StatusCode, Json<serde_json::Value>) {
    tracing::event!(
        target: "quarto_hub::audit",
        tracing::Level::WARN,
        action = "auth_fail",
        outcome = "deny",
        credential_kind = "bearer",
        detail = "conflicting_credentials",
    );
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({"error": "conflicting_credentials"})),
    )
}

/// Extract the auth token from the `Cookie` header.
///
/// Uses the `cookie` crate parser for RFC 6265 compliance (handles
/// quoted values and other edge cases). Returns `None` if the cookie
/// is absent, the header is not valid UTF-8, or the value is empty.
///
/// Only the name for the current mode is honoured. In secure mode a
/// token presented under the legacy (unprefixed) name is **not** a
/// credential: accepting both would forfeit the `__Host-` guarantee,
/// since a subdomain-tossed unprefixed cookie would still authenticate.
/// Sessions minted before the H3 rollout therefore die once, and the
/// user re-logs-in.
fn cookie_token(headers: &HeaderMap, secure: bool) -> Option<String> {
    let name = auth_cookie_name(secure);
    let cookies = headers.get("cookie")?.to_str().ok()?;
    cookies
        .split(';')
        .filter_map(|s| cookie::Cookie::parse(s.trim()).ok())
        .find(|c| c.name() == name)
        .map(|c| c.value().to_owned())
        .filter(|v| !v.is_empty())
}

/// Build a `Set-Cookie` header value for the auth token.
///
/// The cookie is `HttpOnly` (no JS access), `SameSite=Lax` (sent on
/// same-site requests and top-level navigations), scoped to `Path=/`,
/// and expires after `max_age_secs` — callers pass the session token's
/// remaining lifetime so cookie and token expire together. The `Secure`
/// flag is included unless `allow_insecure` is true (HTTP dev mode).
///
/// Uses the `cookie` crate for correct value encoding, preventing
/// injection of extra attributes via malformed token values.
fn build_auth_cookie(token: &str, secure: bool, max_age_secs: i64) -> String {
    if token.len() > 3800 {
        // Hub-minted session tokens are a few hundred bytes; this fires
        // only if something pathological slipped past the identity caps.
        tracing::warn!(
            token_len = token.len(),
            "session token exceeds 3800 bytes; browsers may silently drop the cookie \
             (4096 byte limit including cookie metadata)"
        );
    }
    let mut builder = cookie::Cookie::build((auth_cookie_name(secure), token))
        .http_only(true)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(time::Duration::seconds(max_age_secs));
    if secure {
        builder = builder.secure(true);
    }
    builder.build().to_string()
}

/// Which login endpoint minted a session — the `endpoint` field of the
/// `login_mint` audit event (H5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoginEndpoint {
    /// Form-post `/auth/callback` (Google).
    Callback,
    /// JSON `/auth/session` (Generic providers).
    Session,
}

impl LoginEndpoint {
    fn label(self) -> &'static str {
        match self {
            LoginEndpoint::Callback => "callback",
            LoginEndpoint::Session => "session",
        }
    }
}

/// Mint a fresh hub session cookie (§1) for Google-validated claims:
/// fresh random `sid`, identity stamped from the validated Google
/// claims, `auth_time = now` — bumped to the revocation ledger's
/// re-login floor when one exists, so a login in the same second as a
/// logout-everywhere doesn't die with the revoked family (clocks are
/// second-granular).
///
/// Returns every `Set-Cookie` value the login response must carry: the
/// session cookie, plus — in secure mode — a clear for the pre-H3
/// unprefixed name. Callers **append** these (a login sets more than
/// one cookie).
///
/// Emits the `login_mint` audit event (H5) on success. It lives here
/// rather than in the two handlers so a future third mint call site
/// cannot forget it; `endpoint` is what distinguishes them in the log.
async fn mint_session_cookie(
    ctx: &HubContext,
    claims: &auth::OidcClaims,
    endpoint: LoginEndpoint,
) -> std::result::Result<Vec<String>, jsonwebtoken::errors::Error> {
    let now = crate::session::unix_now();
    let lifetimes = ctx.session_lifetimes();
    let identity = crate::session::SessionIdentity::from_oidc(claims);
    let auth_time = ctx
        .revocations()
        .min_auth_time(&claims.sub)
        .await
        .map_or(now, |floor| floor.max(now));
    let minted =
        crate::session::mint_session_at(ctx.session_keys(), lifetimes, &identity, now, auth_time)?;
    let max_age = lifetimes.expiry(now, auth_time) - now;
    let secure = !ctx.allow_insecure_auth();

    // A mint is the birth of a session family, not just another
    // authenticated request — logged distinctly so "where did this
    // session come from?" is answerable from the audit trail alone.
    tracing::event!(
        target: "quarto_hub::audit",
        tracing::Level::INFO,
        action = "login_mint",
        outcome = "allow",
        credential_kind = "cookie",
        sub = %claims.sub,
        sid = %minted.sid,
        endpoint = endpoint.label(),
    );

    let mut cookies = vec![build_auth_cookie(&minted.token, secure, max_age)];
    if secure {
        cookies.push(build_clear_legacy_cookie());
    }
    Ok(cookies)
}

/// Attach `Set-Cookie` values to a response, appending so multiple
/// cookies survive (`insert` would keep only the last).
fn attach_cookies(response: &mut axum::response::Response, cookies: &[String]) {
    for cookie in cookies {
        match cookie.parse() {
            Ok(value) => {
                response
                    .headers_mut()
                    .append(http::header::SET_COOKIE, value);
            }
            Err(err) => {
                // Cookie values are built by the `cookie` crate from
                // hub-minted tokens, so this is unreachable short of a
                // bug — log rather than drop silently.
                tracing::error!(error = %err, "failed to encode Set-Cookie header");
            }
        }
    }
}

/// Build a `Set-Cookie` header value that clears the auth cookie.
///
/// Clearing a `__Host-` cookie requires re-stating the attributes the
/// prefix demands, or the browser rejects the clear and the cookie
/// survives — hence `Secure`/`Path=/` in secure mode.
fn build_clear_cookie(secure: bool) -> String {
    let mut builder = cookie::Cookie::build((auth_cookie_name(secure), ""))
        .http_only(true)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(time::Duration::ZERO);
    if secure {
        builder = builder.secure(true);
    }
    builder.build().to_string()
}

/// Build a `Set-Cookie` that clears the *pre-H3* unprefixed cookie.
///
/// Emitted alongside a secure-mode login mint so a session predating
/// the `__Host-` rollout doesn't linger in the jar — it is no longer a
/// credential (see [`cookie_token`]), just dead weight the user can't
/// remove themselves. Never emitted in insecure mode, where this *is*
/// the live cookie name.
fn build_clear_legacy_cookie() -> String {
    cookie::Cookie::build((AUTH_COOKIE_NAME_LEGACY, ""))
        .http_only(true)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(time::Duration::ZERO)
        .build()
        .to_string()
}

/// Verify that a state-mutating request includes the CSRF protection header.
///
/// Requires `X-Requested-With: XMLHttpRequest`. Browsers don't allow
/// cross-origin custom headers without a CORS preflight, so this blocks
/// cross-site form POSTs that auto-attach cookies. Same mechanism as
/// Django and Rails.
fn check_csrf(headers: &HeaderMap) -> std::result::Result<(), StatusCode> {
    let ok = headers
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("xmlhttprequest"));
    if ok {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

/// Whether a request to a hub that serves only this machine's own clients
/// ([`HubContext::local_clients_only`]) may proceed.
///
/// Such a hub has no client authentication, and a browser on this machine
/// can reach its loopback listener on behalf of any web page. Two headers
/// the page cannot forge tell those requests apart:
///
/// - `Host` (or the HTTP/2 authority) must name this machine. Under DNS
///   rebinding the browser sends the attacker's host name.
/// - `Origin`, when present, must be this machine too. Browsers send it on
///   every WebSocket upgrade and every cross-origin request that can
///   change state or read a response. A local page, such as a dev
///   server's, has a loopback origin; a client that is not a browser sends
///   none.
fn local_request_allowed(headers: &HeaderMap, uri_authority: Option<&str>) -> bool {
    let host = headers
        .get(http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .or(uri_authority);
    let host_is_local = host
        .and_then(|authority| url::Url::parse(&format!("http://{authority}/")).ok())
        .is_some_and(|url| crate::dialer::is_loopback_url(&url));
    if !host_is_local {
        return false;
    }
    match headers.get(http::header::ORIGIN) {
        None => true,
        Some(origin) => origin
            .to_str()
            .ok()
            .and_then(|origin| url::Url::parse(origin).ok())
            .is_some_and(|url| crate::dialer::is_loopback_url(&url)),
    }
}

/// Refuse requests that [`local_request_allowed`] does not allow.
async fn local_clients_guard(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let authority = request.uri().authority().map(|a| a.as_str().to_owned());
    if local_request_allowed(request.headers(), authority.as_deref()) {
        return next.run(request).await;
    }
    tracing::warn!(
        host = ?request.headers().get(http::header::HOST),
        origin = ?request.headers().get(http::header::ORIGIN),
        "Refused a request that did not come from this machine: this hub syncs with an \
         authenticated upstream, so its listener serves local clients only"
    );
    StatusCode::FORBIDDEN.into_response()
}

/// Verify that the WebSocket upgrade `Origin` matches the request `Host`.
///
/// Browsers send cookies on WebSocket upgrades but don't enforce CORS
/// preflight, so a cross-origin page could open an authenticated
/// WebSocket. Comparing `Origin` against `Host` blocks this.
fn check_ws_origin(headers: &HeaderMap) -> std::result::Result<(), StatusCode> {
    let origin = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .ok_or(StatusCode::FORBIDDEN)?;

    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .ok_or(StatusCode::FORBIDDEN)?;

    // Strip scheme from Origin to get host:port (e.g. "https://example.com:3000" → "example.com:3000")
    let origin_host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .unwrap_or(origin);

    if origin_host == host {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

/// Log request method and path only — never the query string.
/// Auth tokens are now in HttpOnly cookies (not query strings), but
/// redacting query strings is still good practice for defense-in-depth.
#[derive(Clone)]
struct RedactedMakeSpan;

impl<B> tower_http::trace::MakeSpan<B> for RedactedMakeSpan {
    fn make_span(&mut self, request: &http::Request<B>) -> tracing::Span {
        tracing::info_span!(
            "request",
            method = %request.method(),
            path = request.uri().path(),
        )
    }
}

/// Axum extractor that validates the request's auth credential before
/// the handler runs.
///
/// Accepts either an `Authorization: Bearer <jwt>` header (used by
/// quarto-hub-mcp) or the `quarto_hub_token` HttpOnly cookie (used by
/// the SPA). A request that carries BOTH is rejected with HTTP 400 —
/// see [`extract_credential`]. The `credential_kind` field on this
/// extractor is what mutating handlers gate CSRF / WS-Origin checks
/// on: cookie auth still requires them; Bearer auth does not.
///
/// When auth is disabled (`auth_config: None`), the extractor still
/// returns successfully so handlers don't need separate code paths —
/// the credential kind defaults to `Cookie` (preserving the existing
/// CSRF-applies-always semantic for no-auth deployments).
pub struct Authenticated {
    pub credential_kind: CredentialKind,
}

impl<S> FromRequestParts<S> for Authenticated
where
    SharedContext: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = (StatusCode, Json<serde_json::Value>);

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        let ctx = SharedContext::from_ref(state);
        let credential = match extract_credential(&parts.headers, !ctx.allow_insecure_auth()) {
            Ok(c) => c,
            Err(CredentialError::Conflicting) => {
                return Err(conflicting_credentials());
            }
            Err(CredentialError::UnsupportedScheme) => {
                return Err(unauthorized());
            }
        };

        // Auth disabled — no credential to validate, default kind to Cookie
        // so CSRF still applies (no behavior change for no-auth setups).
        if ctx.auth_config().is_none() {
            return Ok(Authenticated {
                credential_kind: CredentialKind::Cookie,
            });
        }

        let credential = credential.ok_or_else(unauthorized)?;
        let kind = credential.kind();
        // Central dispatch (§5): Cookie → hub-session verify, Bearer →
        // JWKS. Preserve the original status code: 401 for invalid
        // credentials but 403 for valid credentials whose user is not
        // allowlisted — the allowlist-parity tests assert the
        // distinction.
        ctx.authenticate_credential(&credential)
            .await
            .map_err(|status| {
                let body = if status == StatusCode::FORBIDDEN {
                    serde_json::json!({"error": "forbidden"})
                } else {
                    serde_json::json!({"error": "unauthorized"})
                };
                (status, Json(body))
            })?;
        Ok(Authenticated {
            credential_kind: kind,
        })
    }
}

/// Health check endpoint
async fn health(_auth: Authenticated, State(ctx): State<SharedContext>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        project_root: ctx
            .storage()
            .project_root()
            .map(|p| p.display().to_string()),
        qmd_file_count: ctx.project_files().map_or(0, |pf| pf.qmd_files.len()),
        index_document_id: ctx.index().document_id(),
    })
}

/// List discovered files (from filesystem)
async fn list_files(_auth: Authenticated, State(ctx): State<SharedContext>) -> Json<FilesResponse> {
    Json(FilesResponse {
        qmd_files: ctx
            .project_files()
            .map(|pf| {
                pf.qmd_files
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// List all documents from the index
async fn list_documents(
    _auth: Authenticated,
    State(ctx): State<SharedContext>,
) -> Json<DocumentsResponse> {
    let files = ctx.index().get_all_files();

    let documents: Vec<DocumentEntry> = files
        .into_iter()
        .map(|(path, document_id)| DocumentEntry { path, document_id })
        .collect();

    Json(DocumentsResponse { documents })
}

/// Get a single document by ID
async fn get_document(
    _auth: Authenticated,
    State(ctx): State<SharedContext>,
    Path(doc_id_str): Path<String>,
) -> impl IntoResponse {
    // Validate the document ID format
    let doc_id = match DocumentId::from_str(&doc_id_str) {
        Ok(id) => id,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "Invalid document ID format".to_string(),
                }),
            )
                .into_response();
        }
    };

    // Try to find the document
    match ctx.repo().find(doc_id).await {
        Ok(Some(_handle)) => {
            // Find the path for this document ID (reverse lookup)
            let path = ctx
                .index()
                .get_all_files()
                .into_iter()
                .find(|(_, id)| id == &doc_id_str)
                .map(|(p, _)| p);

            Json(DocumentResponse {
                document_id: doc_id_str,
                path,
            })
            .into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "Document not found".to_string(),
            }),
        )
            .into_response(),
        Err(_stopped) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse {
                error: "Repository is stopped".to_string(),
            }),
        )
            .into_response(),
    }
}

/// Update a document (for testing)
///
/// This is a simple endpoint that puts a key-value pair into the document.
/// In a real implementation, the document schema would be more structured.
async fn update_document(
    auth: Authenticated,
    headers: HeaderMap,
    State(ctx): State<SharedContext>,
    Path(doc_id_str): Path<String>,
    Json(request): Json<UpdateDocumentRequest>,
) -> impl IntoResponse {
    use automerge::{ROOT, transaction::Transactable};

    // CSRF protection applies to cookie-authenticated requests only.
    // Browsers attach cookies automatically across origins; Bearer
    // tokens are explicit, so cross-site form posts can't smuggle them.
    if auth.credential_kind == CredentialKind::Cookie
        && let Err(status) = check_csrf(&headers)
    {
        return (
            status,
            Json(ErrorResponse {
                error: "csrf check failed".to_string(),
            }),
        )
            .into_response();
    }

    // Validate the document ID format
    let doc_id = match DocumentId::from_str(&doc_id_str) {
        Ok(id) => id,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "Invalid document ID format".to_string(),
                }),
            )
                .into_response();
        }
    };

    // Try to find the document
    match ctx.repo().find(doc_id).await {
        Ok(Some(handle)) => {
            // Update the document
            let result = handle.with_document(|doc| {
                doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                    tx.put(ROOT, &request.key, &request.value)?;
                    Ok(())
                })
            });

            match result {
                Ok(_) => Json(serde_json::json!({
                    "status": "updated",
                    "document_id": doc_id_str,
                    "key": request.key,
                    "value": request.value
                }))
                .into_response(),
                Err(e) => (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: format!("Failed to update document: {:?}", e),
                    }),
                )
                    .into_response(),
            }
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "Document not found".to_string(),
            }),
        )
            .into_response(),
        Err(_stopped) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse {
                error: "Repository is stopped".to_string(),
            }),
        )
            .into_response(),
    }
}

/// Form data for `POST /auth/callback`.
///
/// Providers that use `response_mode=form_post` (or equivalent) POST a
/// credential JWT plus a provider-specific CSRF field. Fields are optional at
/// the struct level; `validate_callback_csrf` enforces which ones are required
/// for the active provider.
#[derive(Deserialize)]
struct AuthCallbackForm {
    credential: String,
    /// Google double-submit CSRF token (GIS `ux_mode=redirect`). Present only
    /// for Google providers.
    g_csrf_token: Option<String>,
}

/// Validate the CSRF token for `POST /auth/callback`.
///
/// Dispatches to the provider-specific check determined by `mode`:
///
/// - `GoogleDoubleSubmit`: the `g_csrf_token` form value must equal the
///   `g_csrf_token` cookie set by GIS on the hub origin before navigation.
/// - `OidcState`: not yet implemented; returns `false` so the callback fails
///   safe until the pre-flight endpoint and signing key are in place.
fn validate_callback_csrf(
    mode: &auth::CallbackCsrfMode,
    form: &AuthCallbackForm,
    headers: &HeaderMap,
) -> bool {
    match mode {
        auth::CallbackCsrfMode::GoogleDoubleSubmit => {
            let Some(token) = form.g_csrf_token.as_deref().filter(|t| !t.is_empty()) else {
                return false;
            };
            let cookie_csrf = headers
                .get("cookie")
                .and_then(|v| v.to_str().ok())
                .and_then(|cookies| {
                    cookies
                        .split(';')
                        .filter_map(|s| cookie::Cookie::parse(s.trim()).ok())
                        .find(|c| c.name() == "g_csrf_token")
                        .map(|c| c.value().to_owned())
                });
            cookie_csrf.as_deref() == Some(token)
        }
        auth::CallbackCsrfMode::OidcState { .. } => {
            // Stateful validation requires a hub-set signed cookie from a
            // pre-flight endpoint that does not yet exist. Fail safe.
            false
        }
    }
}

/// Response for `GET /auth/nonce`.
#[derive(Serialize)]
struct AuthNonceResponse {
    nonce: String,
}

/// Handle `GET /auth/nonce` — the login pre-flight (H2).
///
/// Mints a random nonce, returns it to the SPA (which passes it to the
/// IdP), and seals a copy into an HttpOnly cookie so the callback can
/// verify the IdP echoed *this* login attempt's value back. No
/// server-side state: the cookie is the state, and the HMAC is what
/// makes trusting it safe.
///
/// Unauthenticated by necessity — it runs before there is a session. It
/// is a GET, so no CSRF gate applies; it reveals nothing and its only
/// side effect is a cookie on the caller's own jar.
async fn auth_nonce(State(ctx): State<SharedContext>) -> impl IntoResponse {
    let secure = !ctx.allow_insecure_auth();
    let nonce = crate::login_state::generate_login_nonce();
    let blob = match crate::login_state::seal_login_state(
        ctx.session_keys(),
        &nonce,
        crate::session::unix_now(),
        crate::login_state::LOGIN_STATE_TTL_SECS,
    ) {
        Ok(blob) => blob,
        Err(err) => {
            tracing::error!(error = %err, "failed to seal login state");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": "login_state_seal_failed"})),
            )
                .into_response();
        }
    };

    let mut response = Json(AuthNonceResponse { nonce }).into_response();
    attach_cookies(&mut response, &[build_login_state_cookie(&blob, secure)]);
    response
}

/// Login-state failure class for a callback that presented no cookie
/// **and** a nonce-less token. Named because the user-facing reason
/// mapping keys off it; every other class maps to `restart`.
const LOGIN_STATE_STALE_CLIENT: &str = "stale_client";

/// Outcome of the callback's nonce check.
enum NonceCheck {
    Ok,
    /// Enforcement was skipped — insecure mode only.
    Skipped,
    /// The **bare** failure class, e.g. `expired`. The emit site adds
    /// the `login_state_` prefix, so carrying one here would double it.
    Failed(&'static str),
}

/// Verify that the ID token's `nonce` matches the sealed login-state
/// cookie (H2).
///
/// This is what makes a captured ID token useless: without it, the hub
/// validates signature, `iss`, `aud`, and `exp` — all of which still hold
/// for a stolen token — and has no way to ask "did *this* browser start
/// *this* login?".
///
/// Returns [`NonceCheck::Skipped`] under `--allow-insecure-auth`: the
/// flow needs a `SameSite=None; Secure` cookie, which cannot function
/// over plain HTTP. That is consistent with the flag's existing "never in
/// production" contract, and the skip is logged at WARN.
fn check_login_nonce(
    ctx: &HubContext,
    claims: &auth::OidcClaims,
    headers: &HeaderMap,
) -> NonceCheck {
    if ctx.allow_insecure_auth() {
        tracing::warn!(
            "nonce verification skipped: --allow-insecure-auth cannot carry the \
             SameSite=None; Secure login-state cookie. Never use this in production."
        );
        return NonceCheck::Skipped;
    }

    let Some(blob) = login_state_cookie(headers, true) else {
        // Two readings, opposite remedies — and the token's own `nonce`
        // claim separates them. Reading it here is safe: the callback
        // has already signature-validated these claims.
        //
        // No nonce means no current client produced this (the SPA
        // renders no button until it holds one), so the fix is a reload
        // — or nothing, if something is driving GIS outside the app.
        // A nonce with no cookie means the pre-flight *did* happen and
        // the cookie was lost in transit (fix the configuration), or a
        // captured token is being replayed from a browser that never
        // ran one. Per-event those two are indistinguishable.
        return NonceCheck::Failed(if claims.nonce.is_none() {
            LOGIN_STATE_STALE_CLIENT
        } else {
            "missing"
        });
    };
    let sealed = match crate::login_state::open_login_state(
        ctx.session_keys(),
        &blob,
        crate::session::unix_now(),
    ) {
        Ok(sealed) => sealed,
        Err(err) => return NonceCheck::Failed(err.audit_class()),
    };
    let Some(presented) = claims.nonce.as_deref() else {
        return NonceCheck::Failed("token_nonce_missing");
    };
    // Both values are hub-generated hex of fixed length, so a plain
    // comparison leaks nothing useful about timing.
    if presented != sealed.nonce {
        return NonceCheck::Failed("nonce_mismatch");
    }
    NonceCheck::Ok
}

/// Why `POST /auth/callback` failed, as told to the *user*.
///
/// Deliberately coarse. These values land in a URL the user can read and
/// anyone can craft, so the fine distinctions — tampered blob, `kid`
/// mismatch, nonce mismatch, which JWT claim was wrong — stay in the
/// audit log, where they cost an attacker nothing to learn and an
/// operator everything to lose. The mapping from cause to reason is
/// many-to-one by design; a dozen causes collapse into these four.
///
/// The distinction that matters most is `Denied` vs `Restart`: `Denied`
/// sends the user to an administrator, so it is reserved for the two
/// causes where an identity really was established and then refused (a
/// ban, and an allowlist miss). Everything else is a retry.
#[derive(Clone, Copy)]
enum AuthErrorReason {
    /// The client predates a protocol step the hub now requires — the
    /// general slot for "your bundle is old". Map a future callback-time
    /// break here, not to `Restart`: a client cannot render a reason
    /// invented after it shipped.
    StaleClient,
    /// The attempt broke down without establishing an identity.
    Restart,
    /// An identity was established, then refused on policy.
    Denied,
    /// The hub itself failed.
    Server,
}

impl AuthErrorReason {
    /// The query-parameter value. Server-controlled constants only —
    /// nothing user-supplied is ever reflected into the redirect.
    fn as_str(self) -> &'static str {
        match self {
            Self::StaleClient => "stale_client",
            Self::Restart => "restart",
            Self::Denied => "denied",
            Self::Server => "server",
        }
    }
}

/// Handle `POST /auth/callback` — credential delivery via form POST.
///
/// Registered for providers where [`AuthConfig::uses_form_post_callback()`]
/// returns `true`. Validates the provider-specific CSRF token, then validates
/// the credential JWT and sets an HttpOnly cookie.
///
/// **CSRF**: excluded from the `X-Requested-With` check because the POST
/// originates from the IdP (cross-origin). Provider-specific CSRF is handled
/// by [`validate_callback_csrf`] instead.
async fn auth_callback(
    State(ctx): State<SharedContext>,
    headers: HeaderMap,
    Form(form): Form<AuthCallbackForm>,
) -> impl IntoResponse {
    let secure = !ctx.allow_insecure_auth();
    // The sealed login-state blob is single-use: every exit path from
    // here clears it, so one pre-flight can complete at most one login.
    // Building the failure response through a closure is what keeps that
    // true as paths are added. The reason is a required parameter for the
    // same reason — a new path cannot silently inherit someone else's.
    let auth_error = |reason: AuthErrorReason| {
        let mut response =
            Redirect::to(&format!("/?auth_error={}", reason.as_str())).into_response();
        attach_cookies(&mut response, &[build_clear_login_state_cookie(secure)]);
        response
    };

    let mode = ctx
        .auth_config()
        .map_or(auth::CallbackCsrfMode::GoogleDoubleSubmit, |c| {
            c.callback_csrf_mode()
        });

    if !validate_callback_csrf(&mode, &form, &headers) {
        // No `sub`: this runs before the token is parsed, so no subject
        // has been validated — and an unvalidated one in the audit log
        // would be worse than an absent one. Emittable by
        // unauthenticated callers, so WARN volume here is
        // attacker-influenceable (as it already is on the nonce path).
        tracing::event!(
            target: "quarto_hub::audit",
            tracing::Level::WARN,
            action = "auth_fail",
            outcome = "deny",
            credential_kind = "cookie",
            detail = "callback_csrf",
        );
        return auth_error(AuthErrorReason::Restart);
    }

    // Validate the Google ID token once, then mint the hub session
    // cookie (§1) — the Google token itself is never cookie'd.
    let claims = match ctx.authenticate_claims(Some(&form.credential)).await {
        Ok(claims) => claims,
        // The status is the whole point here: `check_allowlists_for`
        // answers 403 for "good credentials, wrong user" and 401 for
        // everything else, which is exactly the denied/restart line.
        // Discarding it is what made an allowlist denial indistinguish-
        // able from a broken login.
        Err(status) => {
            return auth_error(if status == StatusCode::FORBIDDEN {
                // An identity was established, then refused on policy;
                // retrying will never help.
                AuthErrorReason::Denied
            } else {
                // No identity was established, so "not authorized" would
                // be false. On client-ID drift this fires for every user
                // at once — telling them all their accounts were refused
                // would be indistinguishable from a mass de-allowlisting.
                AuthErrorReason::Restart
            });
        }
    };

    // Bind the token to this login attempt (H2). Runs after signature
    // validation — there is no point comparing claims from a token we
    // have not authenticated — but before the ban check and the mint.
    if let NonceCheck::Failed(detail) = check_login_nonce(&ctx, &claims, &headers) {
        tracing::event!(
            target: "quarto_hub::audit",
            tracing::Level::WARN,
            action = "auth_fail",
            outcome = "deny",
            credential_kind = "cookie",
            sub = %claims.sub,
            detail = %format!("login_state_{detail}"),
        );
        // Only the nonce-less-token-without-a-cookie class is worth a
        // distinct user-facing reason — it is the one a reload fixes.
        // Every other class (and any added later) is a plain retry.
        return auth_error(if detail == LOGIN_STATE_STALE_CLIENT {
            AuthErrorReason::StaleClient
        } else {
            AuthErrorReason::Restart
        });
    }

    // Bans gate mint too (§3) — otherwise a banned user just
    // re-logs-in via Google.
    if ctx.revocations().is_banned(&claims.sub).await {
        tracing::event!(
            target: "quarto_hub::audit",
            tracing::Level::INFO,
            action = "auth_fail",
            outcome = "deny",
            credential_kind = "cookie",
            sub = %claims.sub,
            detail = "user_banned",
        );
        // The other genuine denial: this identity is refused until an
        // operator says otherwise.
        return auth_error(AuthErrorReason::Denied);
    }

    let cookies = match mint_session_cookie(&ctx, &claims, LoginEndpoint::Callback).await {
        Ok(cookies) => cookies,
        Err(err) => {
            tracing::error!(error = %err, "failed to mint session token");
            return auth_error(AuthErrorReason::Server);
        }
    };
    let mut response = Redirect::to("/").into_response();
    attach_cookies(&mut response, &cookies);
    attach_cookies(&mut response, &[build_clear_login_state_cookie(secure)]);
    response
}

/// Response for GET /auth/me.
#[derive(Serialize)]
struct AuthMeResponse {
    email: String,
    name: Option<String>,
    picture: Option<String>,
    /// Expiry (epoch seconds) **of the presented credential** — the
    /// semantics depend on `credential`: a *sliding* session expiry on
    /// the cookie path (authenticated activity extends it; the SPA
    /// schedules its expiry re-check from it), but the Google token's
    /// *fixed* expiry on the Bearer path (nothing slides; the client
    /// refreshes at the IdP). `credential` is the discriminator
    /// (bd-aw8f3sp8).
    exp: i64,
    /// Which verification path authenticated this request: `"session"`
    /// (hub-minted cookie) or `"bearer"` (Google ID token). Mirrors the
    /// [`crate::context::AuthenticatedUser`] variants.
    credential: &'static str,
}

/// Query parameters for GET /auth/actor and GET /auth/author.
#[derive(Deserialize)]
struct AuthActorQuery {
    project: String,
}

/// Response for GET /auth/actor.
#[derive(Serialize)]
struct AuthActorResponse {
    actor_id: String,
}

/// Response for GET /auth/author.
#[derive(Serialize)]
struct AuthAuthorResponse {
    author_id: String,
}

/// Request body for POST /auth/session.
#[derive(Deserialize)]
struct SessionRequest {
    credential: String,
}

/// Shared credential extraction + validation for `/auth/me` and
/// `/auth/actor`: applies the dual-credential 400 rule (these handlers
/// used to read the cookie directly, bypassing it) and accepts Bearer
/// alongside the session cookie (bd-3g0aijb3).
async fn authenticate_request(
    ctx: &HubContext,
    headers: &HeaderMap,
) -> std::result::Result<crate::context::AuthenticatedUser, (StatusCode, Json<serde_json::Value>)> {
    let credential = match extract_credential(headers, !ctx.allow_insecure_auth()) {
        Ok(Some(c)) => c,
        Ok(None) => return Err(unauthorized()),
        Err(CredentialError::Conflicting) => return Err(conflicting_credentials()),
        Err(CredentialError::UnsupportedScheme) => return Err(unauthorized()),
    };
    ctx.authenticate_credential(&credential)
        .await
        .map_err(|status| {
            let body = if status == StatusCode::FORBIDDEN {
                serde_json::json!({"error": "forbidden"})
            } else {
                serde_json::json!({"error": "unauthorized"})
            };
            (status, Json(body))
        })
}

/// Return user info for a valid credential. 401 if missing/expired.
///
/// The client calls this on mount to check if the user is authenticated
/// without needing to decode a token client-side. `exp` is the session
/// token's **sliding** expiry on the cookie path (the SPA schedules its
/// keep-alive probe from it), or the Google token expiry on the Bearer
/// path.
async fn auth_me(
    headers: HeaderMap,
    State(ctx): State<SharedContext>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let user = authenticate_request(&ctx, &headers).await?;
    let response = match user {
        crate::context::AuthenticatedUser::Session(v) => AuthMeResponse {
            email: v.claims.email,
            name: v.claims.name,
            picture: v.claims.picture,
            exp: v.claims.exp,
            credential: "session",
        },
        crate::context::AuthenticatedUser::Google(claims) => AuthMeResponse {
            email: claims.email,
            name: claims.name,
            picture: claims.picture,
            exp: claims.exp,
            credential: "bearer",
        },
    };
    Ok(Json(response))
}

/// Return a per-project actor ID for the authenticated user.
///
/// The actor ID is `HMAC-SHA256(server_secret, sub || "\0" || project_id)`,
/// so the same user gets a different actor ID in each project. Cross-project
/// correlation is impossible without the server secret.
///
/// **Deprecated** (author-ID transition, bd-o1yn1fqy): superseded by
/// `GET /auth/author`. Kept untouched for older clients until no released
/// client calls it; removal is a Phase 5 follow-up strand.
///
/// - Returns 401 if the credential is missing or invalid.
/// - Returns 400 if the `project` query parameter is missing (Axum extractor).
/// - No server-side project validation: an unknown `project_id` just yields an
///   actor ID that will never match any document content.
async fn auth_actor(
    headers: HeaderMap,
    State(ctx): State<SharedContext>,
    Query(query): Query<AuthActorQuery>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let user = authenticate_request(&ctx, &headers).await?;
    let actor_id = crate::auth::sub_to_actor_id_for_project(
        ctx.server_secret_bytes(),
        user.subject(),
        &query.project,
    );
    Ok(Json(AuthActorResponse { actor_id }))
}

/// Return a per-project author ID for the authenticated user.
///
/// The author ID is served for automerge's change-level author metadata:
/// it carries the stable per-user identity, while actor IDs return to
/// automerge's random per-document default (author-ID transition,
/// bd-o1yn1fqy). It is minted with the same HMAC construction as the
/// legacy actor ID, so the value is byte-identical to what
/// `GET /auth/actor` returns for the same credential+project (D5) and
/// attribution keys are continuous across the transition.
///
/// Same contract as `auth_actor`: 401 missing/invalid credential, 400
/// missing `project`, 403 disallowed user; no server-side project
/// validation.
async fn auth_author(
    headers: HeaderMap,
    State(ctx): State<SharedContext>,
    Query(query): Query<AuthActorQuery>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let user = authenticate_request(&ctx, &headers).await?;
    let author_id = crate::auth::sub_to_actor_id_for_project(
        ctx.server_secret_bytes(),
        user.subject(),
        &query.project,
    );
    Ok(Json(AuthAuthorResponse { author_id }))
}

/// Clear the auth cookie.
///
/// Sets `Max-Age=0` so the browser deletes the cookie immediately.
/// Requires `X-Requested-With: XMLHttpRequest` for CSRF protection
/// when the caller authenticated via cookie. Bearer callers (hub-mcp)
/// are not subject to CSRF — the header is a no-op cookie-clear for
/// them, kept symmetric for tooling.
async fn auth_logout(
    auth: Authenticated,
    State(ctx): State<SharedContext>,
    headers: HeaderMap,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if auth.credential_kind == CredentialKind::Cookie {
        check_csrf(&headers)
            .map_err(|s| (s, Json(serde_json::json!({"error": "csrf check failed"}))))?;
    }

    let cookie = build_clear_cookie(!ctx.allow_insecure_auth());
    let mut response = Json(serde_json::json!({"status": "ok"})).into_response();
    response
        .headers_mut()
        .insert(http::header::SET_COOKIE, cookie.parse().unwrap());
    Ok(response)
}

/// Revoke every session of the calling user (`POST /auth/logout-everywhere`).
///
/// Self-service revocation (§3): records `not_before[sub] = now` in the
/// revocation store, killing the user's entire token family — including
/// re-issued siblings on other devices, which plain logout (a
/// client-side cookie clear) cannot reach. Immediate re-login works
/// (`auth_time ≥ not_before`).
///
/// Cookie-kind only (a browser-session self-service action; Bearer/MCP
/// callers are rejected) and CSRF-gated. The caller's cookie is cleared
/// in the response.
async fn auth_logout_everywhere(
    headers: HeaderMap,
    State(ctx): State<SharedContext>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let credential = match extract_credential(&headers, !ctx.allow_insecure_auth()) {
        Ok(Some(c)) => c,
        Ok(None) => return Err(unauthorized()),
        Err(CredentialError::Conflicting) => return Err(conflicting_credentials()),
        Err(CredentialError::UnsupportedScheme) => return Err(unauthorized()),
    };
    if credential.kind() != CredentialKind::Cookie {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error": "cookie_session_required"})),
        ));
    }
    check_csrf(&headers)
        .map_err(|s| (s, Json(serde_json::json!({"error": "csrf check failed"}))))?;

    let verified = ctx
        .authenticate_session(credential.token())
        .await
        .map_err(|status| {
            let body = if status == StatusCode::FORBIDDEN {
                serde_json::json!({"error": "forbidden"})
            } else {
                serde_json::json!({"error": "unauthorized"})
            };
            (status, Json(body))
        })?;

    let now = crate::session::unix_now();
    ctx.revocations()
        .revoke_all_for(&verified.claims.sub, now)
        .await
        .map_err(|err| {
            // The in-memory revocation is already effective for this
            // process; the error reports that it may not survive a
            // restart.
            tracing::error!(error = %err, "failed to persist revocation");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": "revocation_persist_failed"})),
            )
        })?;

    tracing::event!(
        target: "quarto_hub::audit",
        tracing::Level::INFO,
        action = "revoke_all_sessions",
        outcome = "allow",
        credential_kind = "cookie",
        sub = %verified.claims.sub,
    );

    let cookie = build_clear_cookie(!ctx.allow_insecure_auth());
    let mut response = Json(serde_json::json!({"status": "ok"})).into_response();
    response
        .headers_mut()
        .insert(http::header::SET_COOKIE, cookie.parse().unwrap());
    Ok(response)
}

/// Validate a submitted OIDC ID token and mint a fresh session cookie.
///
/// `POST /auth/session` is the direct-JSON credential-submission **login**
/// endpoint: a client posts an OIDC ID token as JSON and, on success, receives
/// a hub session cookie. It is the counterpart to the redirect/form-post
/// `/auth/callback`, and is the *only* mint endpoint a non-Google (Generic)
/// OIDC deployment has — `/auth/callback` is registered only for providers
/// whose `AuthConfig::uses_form_post_callback()` is true (Google alone).
///
/// **Registered only for Generic providers** (H1): a form-post
/// deployment has no caller for it, so exposing it there would be a
/// second ID-token replay sink for nothing.
///
/// The submitted JWT goes through the full `authenticate_claims()` path
/// (signature, audience, issuer, email allowlist) before a session is minted;
/// because this is a fresh login, `auth_time = now` and a new `sid` are correct.
///
/// Requires `X-Requested-With: XMLHttpRequest` for CSRF protection.
async fn auth_session(
    headers: HeaderMap,
    State(ctx): State<SharedContext>,
    Json(body): Json<SessionRequest>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    // Dual-credential 400 wins over CSRF — same precedence as the
    // `Authenticated` extractor. Without this, a request carrying both
    // a cookie and a Bearer would bypass the conflicting-credentials
    // rule on this endpoint (the cookie path runs without `Authenticated`).
    let bearer_present = match extract_credential(&headers, !ctx.allow_insecure_auth()) {
        Ok(Some(c)) => matches!(c.kind(), CredentialKind::Bearer),
        Ok(None) => false,
        Err(CredentialError::Conflicting) => return Err(conflicting_credentials()),
        // Non-Bearer Authorization scheme — let the request through so the
        // body's credential is what gets validated; CSRF still applies.
        Err(CredentialError::UnsupportedScheme) => false,
    };

    if !bearer_present {
        check_csrf(&headers)
            .map_err(|s| (s, Json(serde_json::json!({"error": "csrf check failed"}))))?;
    }

    // Validate the submitted OIDC credential (not the existing cookie — it
    // may be expired), then mint a fresh hub session cookie: this is a
    // new login, so `auth_time = now` and a fresh `sid` are correct.
    let claims = ctx
        .authenticate_claims(Some(&body.credential))
        .await
        .map_err(|_| unauthorized())?;

    // Bans gate mint too (§3) — otherwise a banned user just
    // re-logs-in via the OIDC provider.
    if ctx.revocations().is_banned(&claims.sub).await {
        tracing::event!(
            target: "quarto_hub::audit",
            tracing::Level::INFO,
            action = "auth_fail",
            outcome = "deny",
            credential_kind = "cookie",
            sub = %claims.sub,
            detail = "user_banned",
        );
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error": "forbidden"})),
        ));
    }

    let cookies = mint_session_cookie(&ctx, &claims, LoginEndpoint::Session)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "failed to mint session token");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": "session_mint_failed"})),
            )
        })?;
    let mut response = Json(serde_json::json!({"status": "ok"})).into_response();
    attach_cookies(&mut response, &cookies);
    Ok(response)
}

/// 404 handler
async fn not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, "Not found")
}

/// Response layer implementing sliding re-issue (§2): on authenticated
/// activity with a **Cookie**-kind credential, re-issue the session
/// cookie when the token is ≥ 1 h old or was signed under a non-current
/// `kid` (rotation migration, §2c).
///
/// The layer re-validates the token itself — signature, lifetimes,
/// **and the allowlist re-check** — so a re-issue can only ever extend
/// a session that would pass full authentication (§2b), independent of
/// which handler produced the response. It stays silent in the audit
/// log: the request's authoritative auth decision was already logged by
/// the handler path.
async fn session_reissue_layer(
    State(ctx): State<SharedContext>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    // (§2a) Cookie-kind only: skip when any Authorization header is
    // attached (a Bearer/MCP or dual-credential request must never
    // slide the window).
    let token = if request.headers().get(http::header::AUTHORIZATION).is_none() {
        cookie_token(request.headers(), !ctx.allow_insecure_auth())
    } else {
        None
    };

    let mut response = next.run(request).await;

    let Some(token) = token else { return response };
    if ctx.auth_config().is_none() {
        return response;
    }
    // Success responses only — this also skips WS upgrades (101, where
    // Set-Cookie is unreliable) and redirects. Never clobber a cookie
    // the handler set itself (login mint, logout clear).
    if !response.status().is_success() || response.headers().contains_key(http::header::SET_COOKIE)
    {
        return response;
    }

    // (§2b) Full validation including the allowlist re-check and the
    // revocation/ban check — a session that would fail authentication
    // must never be extended.
    let now = crate::session::unix_now();
    let lifetimes = ctx.session_lifetimes();
    let Ok(verified) = crate::session::verify_session(ctx.session_keys(), lifetimes, &token, now)
    else {
        return response;
    };
    if !ctx.session_policy_ok(&verified.claims).await {
        return response;
    }
    // (§2c) ≥ 1 h old or non-current kid; (§2d) `reissue_session` never
    // advances `auth_time`, and its exp is capped by the absolute limit.
    if !verified.should_reissue(now) {
        return response;
    }

    match crate::session::reissue_session(ctx.session_keys(), lifetimes, &verified.claims, now) {
        Ok(new_token) => {
            let max_age = lifetimes.expiry(now, verified.claims.auth_time) - now;
            let cookie = build_auth_cookie(&new_token, !ctx.allow_insecure_auth(), max_age);
            if let Ok(value) = cookie.parse() {
                response
                    .headers_mut()
                    .insert(http::header::SET_COOKIE, value);
            }
        }
        Err(err) => {
            // Re-issue is best-effort: the request already succeeded on
            // the old (still valid) token; the next qualifying request
            // retries.
            tracing::warn!(error = %err, "session re-issue failed");
        }
    }
    response
}

/// WebSocket upgrade handler for automerge sync.
///
/// Clients connect here to sync documents in real-time. Auth is via
/// either the `quarto_hub_token` HttpOnly cookie (SPA) or
/// `Authorization: Bearer <jwt>` header (hub-mcp). The `Origin` header
/// is checked for the cookie path only — Bearer requests come from
/// non-browser clients that cannot be cross-origin-hijacked.
///
/// **Security note**: the token is validated once at upgrade time. After
/// that, the connection lives until the client disconnects. If a user is
/// removed from the allowlist or their token expires, already-established
/// connections are **not** terminated. This is a deliberate trade-off:
/// re-validating on every message would add latency to every sync
/// operation. Clients naturally reconnect (and re-authenticate) when the
/// frontend detects token expiry.
async fn ws_handler(
    State(ctx): State<SharedContext>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> axum::response::Response {
    let identity = if ctx.auth_config().is_some() {
        let credential = match extract_credential(&headers, !ctx.allow_insecure_auth()) {
            Ok(c) => c,
            Err(CredentialError::Conflicting) => {
                return conflicting_credentials().into_response();
            }
            Err(CredentialError::UnsupportedScheme) => {
                return StatusCode::UNAUTHORIZED.into_response();
            }
        };

        let credential = match credential {
            Some(c) => c,
            None => return StatusCode::UNAUTHORIZED.into_response(),
        };

        // Cookie auth applies the Origin check to block cross-origin
        // WebSocket hijacking. In dev mode (allow_insecure_auth), the
        // SPA runs on a different port (Vite :5173) than the hub
        // (:3000) and the Vite dev server proxies /ws with the
        // original Origin — we skip the check there so dev works.
        // Bearer requests come from non-browser MCP clients and
        // cannot be hijacked through Origin, so we skip the check
        // unconditionally for them.
        if credential.kind() == CredentialKind::Cookie
            && !ctx.allow_insecure_auth()
            && let Err(status) = check_ws_origin(&headers)
        {
            return status.into_response();
        }

        match ctx.authenticate_credential(&credential).await {
            Ok(user) => Some(WsIdentity {
                sub: user.subject().to_string(),
                email: user.email().to_string(),
                credential_kind: credential.kind(),
            }),
            Err(status) => return status.into_response(),
        }
    } else {
        None
    };

    ws.on_upgrade(move |socket| handle_websocket(socket, ctx, identity))
        .into_response()
}

/// Authenticated identity of an upgraded `/ws` connection, threaded from
/// `ws_handler` into `handle_websocket` for the audit events and the
/// connect/disconnect debug logs. `None` when auth is disabled — a
/// UDS-mode hub is unauthenticated by design and emits no audit events,
/// matching `auth_ok`.
struct WsIdentity {
    /// JWT `sub` — the audit trail's stable user key.
    sub: String,
    /// User email, for the human-readable debug logs.
    email: String,
    /// Which credential kind authenticated the upgrade.
    credential_kind: CredentialKind,
}

/// Handle an upgraded WebSocket connection.
async fn handle_websocket(socket: WebSocket, ctx: SharedContext, identity: Option<WsIdentity>) {
    use futures::StreamExt;
    use samod::AcceptorEvent;

    // Per-session audit attribution (bd-jvag5d4w): samod 0.16's SharePolicy
    // subscription is eager per (loaded doc, connected peer), so the removed
    // per-document "Document accessed" line attributed documents the user
    // never opened. Session boundaries are the honest granularity. Emitted
    // once the upgrade has completed, before samod sees the socket.
    if let Some(ref id) = identity {
        tracing::event!(
            target: "quarto_hub::audit",
            tracing::Level::INFO,
            action = "ws_connect",
            outcome = "allow",
            credential_kind = id.credential_kind.label(),
            sub = %id.sub,
        );
    }

    // What the `ws_disconnect` event reports: the samod reason when a
    // ClientDisconnected was observed, "repo_stopped" when the repo
    // refused the socket, "stream_closed" otherwise.
    let mut disconnect_reason: Option<String> = None;

    // accept_axum returns immediately; the connection runs in the background.
    // `None` for the expected peer ID: peer IDs are not an authz input
    // anywhere in the hub (bd-jvag5d4w), so the claimed handshake identity
    // only reaches a debug log line. Binding it is the
    // `Transport::with_expected_peer_id` follow-up.
    match ctx.acceptor().accept_axum(socket, None) {
        Ok(connection) => {
            let mut events = connection.events();

            // Wait for the handshake to complete (ClientConnected) or connection
            // to drop (ClientDisconnected / stream end).
            while let Some(event) = events.next().await {
                match event {
                    AcceptorEvent::ClientConnected {
                        peer_info,
                        connection_id: _,
                    } => {
                        let (peer_id_str, storage_id) = format_peer_info(Some(&peer_info));

                        debug!(
                            peer_id = peer_id_str,
                            storage_id,
                            email = identity.as_ref().map_or("-", |id| id.email.as_str()),
                            "WebSocket client connected"
                        );
                    }
                    AcceptorEvent::ClientDisconnected {
                        connection_id: _,
                        reason,
                    } => {
                        debug!(
                            email = identity
                                .as_ref()
                                .map_or("-", |id| id.email.as_str()),
                            reason = ?reason,
                            "WebSocket client disconnected"
                        );
                        disconnect_reason = Some(reason.to_string());
                        break;
                    }
                }
            }
        }
        Err(samod::Stopped) => {
            tracing::warn!("WebSocket rejected: repo is stopped");
            disconnect_reason = Some("repo_stopped".to_string());
        }
    }

    if let Some(ref id) = identity {
        tracing::event!(
            target: "quarto_hub::audit",
            tracing::Level::INFO,
            action = "ws_disconnect",
            credential_kind = id.credential_kind.label(),
            sub = %id.sub,
            reason = disconnect_reason.as_deref().unwrap_or("stream_closed"),
        );
    }
}

/// Build the hub server's axum router. Composable: callers (e.g.
/// `quarto-preview`) can chain `.fallback(...)` to add SPA serving on
/// top, as long as `HubConfig::register_root_ws` is `false` so `/` is
/// available.
///
/// Auth state (decoder + JWKS refresh handle) is initialized here and
/// owned by HubContext for the server's lifetime.
pub async fn build_router(ctx: SharedContext) -> Result<Router> {
    let router = build_router_with_state(ctx.clone()).await?;
    Ok(router.with_state(ctx))
}

/// Same as [`build_router`] but returns the router with its state
/// type still unbound (`Router<SharedContext>`). Callers can register
/// additional routes that extract `State<SharedContext>` before
/// calling `.with_state(ctx)` to finalize.
pub async fn build_router_with_state(ctx: SharedContext) -> Result<Router<SharedContext>> {
    // Skip OIDC discovery when the caller already injected an
    // `AuthState` directly. Integration tests use this seam so they
    // can drive the hub against an `http://localhost` mock provider —
    // production discovery enforces HTTPS in `validate_discovery_document`.
    if let Some(config) = ctx.auth_config()
        && !ctx.auth_state_initialized()
    {
        let auth_state = auth::build_auth_state(config).await.map_err(|e| {
            crate::error::Error::Server(format!("Failed to initialize OIDC JWKS decoder: {e}"))
        })?;
        ctx.set_auth_state(auth_state)
            .map_err(|e| crate::error::Error::Server(e.to_string()))?;
    }

    let register_root_ws = ctx.register_root_ws();

    let mut router = Router::new()
        .route("/health", get(health))
        .route("/api/files", get(list_files))
        .route("/api/documents", get(list_documents))
        .route(
            "/api/documents/{id}",
            get(get_document).put(update_document),
        )
        // Auth endpoints
        .route("/auth/me", get(auth_me))
        .route("/auth/actor", get(auth_actor))
        .route("/auth/author", get(auth_author))
        .route("/auth/logout", post(auth_logout))
        .route("/auth/logout-everywhere", post(auth_logout_everywhere))
        // WebSocket endpoint for automerge sync at `/ws` (hub-client +
        // q2-preview SPA's canonical path).
        .route("/ws", get(ws_handler))
        .fallback(not_found)
        .layer(TraceLayer::new_for_http().make_span_with(RedactedMakeSpan));

    if register_root_ws {
        // Root path "/" is the additional standard location used by
        // sync.automerge.org. `quarto preview` opts out (its embedded
        // SPA owns `/`) by setting `register_root_ws: false`.
        router = router.route("/", get(ws_handler));
    }

    // Register the form-POST callback route for providers that use it.
    // Add new providers by returning true from AuthConfig::uses_form_post_callback().
    if ctx
        .auth_config()
        .is_some_and(|c| c.uses_form_post_callback())
    {
        router = router.route("/auth/callback", post(auth_callback));
    }

    // Login pre-flight (H2). Registered whenever auth is enabled — not
    // just for form-post providers — so the SPA has one unconditional
    // way to obtain a nonce and never has to branch on the deployment's
    // provider. *Enforcement* is narrower: only `/auth/callback` checks
    // it (see `check_login_nonce`).
    if ctx.auth_config().is_some() {
        router = router.route("/auth/nonce", get(auth_nonce));
    }

    // `/auth/session` is the JSON mint endpoint, and the *only* login
    // path a Generic OIDC deployment has. Form-post providers (Google)
    // log in through `/auth/callback` and nothing calls this — leaving
    // it registered there would publish a second ID-token replay sink
    // for no benefit, so it is the exact inverse of the condition above
    // (H1, bd-zbep24xd).
    if ctx
        .auth_config()
        .is_some_and(|c| !c.uses_form_post_callback())
    {
        router = router.route("/auth/session", post(auth_session));
    }

    // Add Content-Security-Policy header when auth is enabled.
    // Without auth there are no OIDC provider scripts to allow.
    if let Some(config) = ctx.auth_config() {
        let csp = build_csp(config);
        router = router.layer(SetResponseHeaderLayer::if_not_present(
            http::header::HeaderName::from_static("content-security-policy"),
            http::header::HeaderValue::from_str(&csp)
                .map_err(|e| crate::error::Error::Server(format!("Invalid CSP header: {e}")))?,
        ));
    }

    // A hub that would lend its upstream token to any client serves this
    // machine's own clients only. (Routes a caller adds after this are
    // not covered; no such caller has an authenticated upstream.)
    if ctx.local_clients_only() {
        router = router.layer(axum::middleware::from_fn(local_clients_guard));
    }

    // Sliding re-issue response layer (§2). Added last so it wraps every
    // route, including the conditionally-registered ones above (`.layer`
    // only wraps routes added before it).
    router = router.layer(axum::middleware::from_fn_with_state(
        ctx.clone(),
        session_reissue_layer,
    ));

    Ok(router)
}

/// Run the hub server.
///
/// This function blocks until the server is shut down.
/// On shutdown (SIGTERM, SIGINT, or Ctrl-C), it performs a final filesystem sync
/// to ensure all automerge changes are written to disk.
///
/// Edits from peers are written to disk as they arrive (`disk_writer`).
/// If `sync_interval_secs` is configured, a background task will periodically
/// sync all documents to the filesystem for crash resilience.
pub async fn run_server(storage: StorageManager, config: HubConfig) -> Result<()> {
    run_server_with(storage, config, None::<NoopExtend>, None, None).await
}

/// Convenience alias so callers can pass `None` without spelling out a
/// concrete `FnOnce` type for the `extend_router` parameter.
type NoopExtend = fn(Router<SharedContext>) -> Router<SharedContext>;

/// Callback that fires once `HubContext::new` finishes (samod repo
/// initialized, index loaded, initial filesystem sync complete) and the
/// listener is bound, *before* it serves a request. Receives a clone of the Arc so
/// the caller can stash it elsewhere or spawn background tasks
/// against it.
///
/// Used by `quarto-preview` to drive Phase C engine-capture recording
/// from the q2 preview server's startup path without coupling
/// `quarto-hub` to the engine layer.
pub type OnReadyCallback =
    Box<dyn FnOnce(std::sync::Arc<crate::context::HubContext>) + Send + 'static>;

/// Callback that fires once for every file change observed by the
/// in-process file watcher, *after* the file's bytes have synced
/// into samod (`HubContext::sync_file` succeeded). Receives a clone
/// of the context and the project-relative path that changed (the
/// same path keying the IndexDocument's `files` and `captures`
/// maps).
///
/// Used by `quarto-preview` (Phase C.2) to drive staleness
/// recomputation against the capture sidecar without coupling
/// `quarto-hub` to the engine layer. `Fn` (not `FnOnce`) because the
/// callback fires once per change event; `Send + Sync` because the
/// watcher task may spawn handlers on other threads.
pub type OnFileChangedCallback = std::sync::Arc<
    dyn Fn(std::sync::Arc<crate::context::HubContext>, std::path::PathBuf) + Send + Sync + 'static,
>;

/// Run the hub server, optionally extending its router before serving.
///
/// Same lifecycle as [`run_server`] (signal handling, periodic sync,
/// file watcher, graceful shutdown), with the option for the caller to
/// transform the built router *after* `build_router` and *before*
/// `axum::serve`. This is the seam `quarto-preview` uses to layer its
/// SPA fallback (`router.fallback(spa_handler)`) on top of the hub's
/// API + ws routes.
///
/// `on_ready`, when provided, is invoked once with an `Arc<HubContext>`
/// after the context is constructed, its initial filesystem sync has
/// completed and the listener is bound, but before it serves requests
/// ([`HubContext::local_addr`] reports the bound TCP address, which is
/// how a caller that asked for port 0 learns the port). The callback runs
/// synchronously on the calling task; if it needs to do work that
/// shouldn't block server startup (engine execution, large I/O), it
/// should `tokio::spawn` an internal task. Errors inside the callback
/// are the callback's responsibility — `run_server_with` does not
/// observe its return value.
///
/// The caller must set `HubConfig::register_root_ws` to `false` when
/// the extension claims `/`; otherwise axum will panic on the
/// duplicate route.
/// Serve `router` on `listener` until the shutdown watch fires, then
/// drain connections gracefully. Shared by the TCP and UDS listener
/// arms so both transports shut down identically.
async fn serve_with_graceful_shutdown<L>(
    listener: L,
    router: Router<()>,
    shutdown_rx: watch::Receiver<bool>,
) -> Result<()>
where
    L: axum::serve::Listener,
    L::Addr: std::fmt::Debug,
{
    let mut shutdown_rx_server = shutdown_rx;
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            // Wait until shutdown is signaled
            let _ = shutdown_rx_server.wait_for(|&v| v).await;
            info!("Server shutting down...");
        })
        .await
        .map_err(|e| crate::error::Error::Server(e.to_string()))?;
    Ok(())
}

pub async fn run_server_with<F>(
    storage: StorageManager,
    config: HubConfig,
    extend_router: Option<F>,
    on_ready: Option<OnReadyCallback>,
    on_file_changed: Option<OnFileChangedCallback>,
) -> Result<()>
where
    F: FnOnce(Router<SharedContext>) -> Router<SharedContext> + Send,
{
    let addr = format!("{}:{}", config.host, config.port);
    let sync_interval = config.sync_interval_secs;
    let shutdown_message = config.shutdown_message.clone();
    let watch_enabled = config.watch_enabled;
    let watch_debounce_ms = config.watch_debounce_ms;
    let watch_filter = config.watch_filter;
    let watch_single_file = config.single_file.clone();
    let project_root = storage.project_root().map(|p| p.to_path_buf());
    let has_project = project_root.is_some();

    // Unix domain socket transport (bd-kosgkxjt): exclusive-UDS mode —
    // exactly one inbound transport per hub. Extracted before `config`
    // moves into HubContext. Lib-level guards mirror the CLI validation
    // (`validate_socket_platform` / `validate_socket_args`) for callers
    // that build HubConfig directly (e.g. quarto-preview).
    let socket_requested = config.socket_path.is_some();
    if socket_requested && config.auth_config.is_some() {
        return Err(crate::error::Error::Server(
            "socket_path cannot be combined with auth_config: a unix socket hub is \
             unauthenticated local-trusted"
                .into(),
        ));
    }
    #[cfg(not(unix))]
    if socket_requested {
        return Err(crate::error::Error::Server(
            "unix domain sockets are not supported on this platform (Linux and macOS only)".into(),
        ));
    }
    #[cfg(unix)]
    let socket_path = config.socket_path.clone();
    #[cfg(unix)]
    let socket_group = config.socket_group.clone();
    #[cfg(unix)]
    let socket_allow_uid = config.socket_allow_uid.clone();

    // HubContext::new is now async (initializes samod repo and performs initial sync)
    let ctx = Arc::new(HubContext::new(storage, config).await?);

    let ctx_for_sync = ctx.clone();
    let ctx_for_watch = ctx.clone();
    let ctx_for_disk_writer = ctx.clone();
    let ctx_for_shutdown = ctx.clone();
    let ctx_for_listener = ctx.clone();

    // Build the hub router *before* state binding so extensions can
    // register routes that consume `State<SharedContext>`. After
    // extensions land we bind state and the router becomes
    // `Router<()>`, ready for axum::serve.
    let mut router = build_router_with_state(ctx.clone()).await?;
    if let Some(extend) = extend_router {
        router = extend(router);
    }
    let router = router.with_state(ctx);

    // Listener selection: exactly one inbound transport per hub. In UDS
    // mode the TCP bind is skipped entirely — nothing to port-scan, no
    // loopback interface to reach.
    #[cfg(unix)]
    let uds_listener = match &socket_path {
        Some(path) => Some(
            crate::unix_socket::bind_uds_listener(path, socket_group.as_deref(), &socket_allow_uid)
                .await
                .map_err(|e| {
                    crate::error::Error::Server(format!(
                        "cannot listen on unix socket {}: {e:#}",
                        path.display()
                    ))
                })?,
        ),
        None => None,
    };
    let tcp_listener = if socket_requested {
        #[cfg(unix)]
        {
            info!(
                socket = %socket_path.as_deref().unwrap().display(),
                "Hub server listening (unix socket mode)"
            );
            None
        }
        #[cfg(not(unix))]
        {
            unreachable!("UDS mode was rejected above on this platform")
        }
    } else {
        let listener = TcpListener::bind(&addr).await?;
        ctx_for_listener.set_local_addr(listener.local_addr()?);
        if has_project {
            info!(%addr, "Hub server listening (project mode)");
        } else {
            info!(%addr, "Hub server listening (standalone sync mode)");
        }
        Some(listener)
    };

    // Fire the on-ready callback (if any) after the initial sync and
    // after the listener is bound, but before it serves. A caller that
    // sends a request once `on_ready` fires reaches this server: the
    // connection waits in the listen backlog until `axum::serve` starts,
    // so no handler runs before the callback returns. Firing it before
    // the bind let a caller reach a port nobody held yet, or another
    // process that took a port peeked for this server. Callback can clone
    // the Arc and spawn background tasks against it; we don't observe its
    // return.
    if let Some(callback) = on_ready {
        callback(ctx_for_listener.clone());
    }

    // Create shutdown signal channel
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    // Spawn task to listen for OS signals and trigger shutdown. The
    // caller's shutdown message prints here — before the signal is
    // forwarded, on the shutdown critical path — so teardown can
    // never exit the process before the line appears (bd-wj9smyxg:
    // a detached listener task races exactly that and lost in CI).
    tokio::spawn(async move {
        if wait_for_shutdown_signal().await == ShutdownSignal::CtrlC
            && let Some(message) = shutdown_message
        {
            println!();
            println!("  {message}");
        }
        let _ = shutdown_tx.send(true);
    });

    // Spawn periodic sync task if interval is configured and we have a project
    let periodic_sync_handle = if has_project {
        if let Some(interval_secs) = sync_interval {
            let shutdown_rx = shutdown_rx.clone();
            info!(interval_secs = interval_secs, "Starting periodic sync task");
            Some(tokio::spawn(async move {
                run_periodic_sync(ctx_for_sync, interval_secs, shutdown_rx).await;
            }))
        } else {
            debug!("Periodic sync disabled");
            None
        }
    } else {
        debug!("Standalone mode: periodic sync not needed");
        None
    };

    // Write edits from peers to disk as they arrive; the periodic sync
    // above is the fallback.
    let disk_writer_handle = if has_project {
        let shutdown_rx = shutdown_rx.clone();
        Some(tokio::spawn(crate::disk_writer::run_disk_writer(
            ctx_for_disk_writer,
            shutdown_rx,
        )))
    } else {
        None
    };

    // Spawn file watcher task if enabled and we have a project
    let watcher_handle = if has_project && watch_enabled {
        let project_root = project_root.expect("has_project is true");
        let shutdown_rx = shutdown_rx.clone();
        // bd-tnm3k: when single-file mode is set, the watcher needs
        // an absolute target path. The project_root is the file's
        // parent directory, so `project_root.join(rel)` is the file.
        let single_file_abs = watch_single_file.as_ref().map(|rel| project_root.join(rel));
        // bd-9cyza5vy: also watch the deck's resolved dependency closure
        // (included `.qmd`, referenced images, sibling `_brand.yml`) so editing
        // any of them re-renders — matching project mode. The closure is
        // exactly what discovery synced; take every synced file except the deck
        // itself (which `single_file_abs` already covers) and absolutize it the
        // same way. Only the closure is watched — unrelated siblings are not,
        // preserving the bd-tnm3k safety property.
        let single_file_deps: Vec<std::path::PathBuf> = if single_file_abs.is_some() {
            ctx_for_watch
                .project_files()
                .map(|pf| {
                    pf.all_files()
                        .filter(|rel| Some(rel.as_path()) != watch_single_file.as_deref())
                        .map(|rel| project_root.join(rel))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let watch_config = WatchConfig {
            debounce_ms: watch_debounce_ms,
            filter: watch_filter,
            single_file: single_file_abs,
            single_file_deps,
        };
        match FileWatcher::new(&project_root, watch_config) {
            Ok(watcher) => {
                info!("Starting filesystem watcher");
                let on_change = on_file_changed.clone();
                Some(tokio::spawn(async move {
                    run_file_watcher(ctx_for_watch, watcher, shutdown_rx, on_change).await;
                }))
            }
            Err(e) => {
                tracing::warn!(error = %e, "Failed to start filesystem watcher, continuing without it");
                None
            }
        }
    } else if has_project {
        debug!("Filesystem watcher disabled");
        None
    } else {
        debug!("Standalone mode: filesystem watcher not needed");
        None
    };

    // Run server with graceful shutdown
    #[cfg(unix)]
    match uds_listener {
        Some(listener) => {
            let socket_file = socket_path.clone().unwrap();
            serve_with_graceful_shutdown(listener, router, shutdown_rx.clone()).await?;
            // Graceful shutdown completed — reclaim the socket file so
            // the next startup doesn't have to probe past a corpse.
            if let Err(e) = std::fs::remove_file(&socket_file) {
                tracing::warn!(
                    error = %e,
                    socket = %socket_file.display(),
                    "Failed to remove socket file on shutdown"
                );
            }
        }
        None => {
            serve_with_graceful_shutdown(
                tcp_listener.expect("TCP mode binds a listener"),
                router,
                shutdown_rx.clone(),
            )
            .await?;
        }
    }
    #[cfg(not(unix))]
    serve_with_graceful_shutdown(
        tcp_listener.expect("TCP mode binds a listener"),
        router,
        shutdown_rx.clone(),
    )
    .await?;

    // Wait for background tasks to finish
    if let Some(handle) = periodic_sync_handle {
        debug!("Waiting for periodic sync task to finish...");
        let _ = handle.await;
    }
    if let Some(handle) = watcher_handle {
        debug!("Waiting for file watcher task to finish...");
        let _ = handle.await;
    }
    if let Some(handle) = disk_writer_handle {
        debug!("Waiting for disk writer task to finish...");
        let _ = handle.await;
    }

    // Perform final sync on shutdown (no-op in standalone mode)
    if has_project {
        info!("Performing final filesystem sync before shutdown...");
        let sync_result = ctx_for_shutdown.sync_all().await;
        info!(
            synced = sync_result.total_synced(),
            errors = sync_result.errors.len(),
            "Final filesystem sync complete"
        );
    }

    // Wait for samod's background storage writes (index changes such as
    // capture refs) to reach disk; dropping the repo abandons them.
    ctx_for_shutdown.shutdown().await;

    Ok(())
}

/// Run periodic filesystem sync in a background task.
///
/// This task runs until the shutdown signal is received, syncing all documents
/// to the filesystem at the specified interval.
async fn run_periodic_sync(
    ctx: Arc<HubContext>,
    interval_secs: u64,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut interval = tokio::time::interval(Duration::from_secs(interval_secs));

    // First tick completes immediately; we don't want to sync right after startup
    // since we just did an initial sync, so skip it
    interval.tick().await;

    loop {
        tokio::select! {
            _ = interval.tick() => {
                debug!("Running periodic filesystem sync...");
                let result = ctx.sync_all().await;
                if result.has_changes() || result.has_errors() {
                    debug!(
                        synced = result.total_synced(),
                        no_changes = result.no_changes,
                        automerge_changed = result.automerge_changed,
                        filesystem_changed = result.filesystem_changed,
                        both_changed = result.both_changed,
                        errors = result.errors.len(),
                        "Periodic sync complete"
                    );
                } else {
                    debug!("Periodic sync: no changes");
                }
            }
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    debug!("Periodic sync task shutting down");
                    break;
                }
            }
        }
    }
}

/// Run the filesystem watcher in a background task.
///
/// This task receives events from the file watcher and syncs changed files
/// until the shutdown signal is received.
async fn run_file_watcher(
    ctx: Arc<HubContext>,
    mut watcher: FileWatcher,
    mut shutdown_rx: watch::Receiver<bool>,
    on_file_changed: Option<OnFileChangedCallback>,
) {
    loop {
        tokio::select! {
            event = watcher.recv() => {
                match event {
                    Some(WatchEvent::Modified(path)) => {
                        debug!(path = %path.display(), "File change detected, syncing...");
                        match ctx.sync_file(&path).await {
                            Ok(Some(result)) => {
                                debug!(
                                    path = %path.display(),
                                    result = ?result,
                                    "File synced successfully"
                                );
                                // Phase C.2 hook: fire post-sync callback so
                                // engine-aware consumers (quarto-preview) can
                                // recompute capture staleness. The callback
                                // takes the absolute path on disk; it owns
                                // the conversion to the project-relative key.
                                if let Some(callback) = on_file_changed.as_ref() {
                                    callback(ctx.clone(), path.clone());
                                }
                            }
                            Ok(None) => {
                                debug!(path = %path.display(), "File not in index, skipping");
                            }
                            Err(e) => {
                                tracing::warn!(
                                    path = %path.display(),
                                    error = %e,
                                    "Failed to sync file"
                                );
                            }
                        }
                    }
                    None => {
                        // Watcher stopped
                        debug!("File watcher stopped");
                        break;
                    }
                }
            }
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    debug!("File watcher task shutting down");
                    break;
                }
            }
        }
    }
}

/// Which OS signal initiated shutdown. The distinction matters to
/// callers printing a user-facing acknowledgment: the message reads
/// "Received Ctrl-C", so it must not appear on a SIGTERM-driven
/// shutdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShutdownSignal {
    CtrlC,
    Sigterm,
}

/// Wait for shutdown signals (Ctrl-C, SIGTERM, SIGINT).
async fn wait_for_shutdown_signal() -> ShutdownSignal {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl-C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received Ctrl-C, initiating graceful shutdown...");
            ShutdownSignal::CtrlC
        }
        _ = terminate => {
            info!("Received SIGTERM, initiating graceful shutdown...");
            ShutdownSignal::Sigterm
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers_with(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (k, v) in pairs {
            map.insert(
                http::header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        map
    }

    // ── on_ready ──────────────────────────────────────────────────

    /// `on_ready` fires once the listener is bound: a caller that sends a
    /// request from it reaches this server, never a port nobody holds yet
    /// or one another process took meanwhile. With port 0 the context
    /// reports the port the system picked, so a caller never has to pick a
    /// "free" port and release it before the server binds it
    /// (`book_downloads::the_active_chapters_editor_text_is_what_is_rendered`
    /// got a 400 from another test's server that way).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn on_ready_fires_with_the_listener_bound() {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("index.qmd"), "# Hi\n").unwrap();
        let data = tempfile::tempdir().unwrap();
        let storage = StorageManager::new_with_data_dir(project.path(), data.path()).unwrap();
        let config = HubConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            watch_enabled: false,
            sync_interval_secs: None,
            ..HubConfig::default()
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        let on_ready: OnReadyCallback = Box::new(move |ctx| {
            let addr = ctx.local_addr();
            let accepts = addr.is_some_and(|a| std::net::TcpStream::connect(a).is_ok());
            let _ = tx.send((addr, accepts));
        });
        let server = tokio::spawn(run_server_with(
            storage,
            config,
            None::<NoopExtend>,
            Some(on_ready),
            None,
        ));

        let (addr, accepts) = rx.await.expect("on_ready fired");
        server.abort();
        let addr = addr.expect("the bound address is known when on_ready fires");
        assert_ne!(
            addr.port(),
            0,
            "the system-picked port, not the requested 0"
        );
        assert!(
            accepts,
            "the listener accepts connections when on_ready fires"
        );
    }

    /// When another socket already holds the port, the boot fails and
    /// `on_ready` never fires. Before the bind moved ahead of `on_ready`, the
    /// hub reported ready on a port it never got, and the caller's first
    /// request reached whoever held it (bd-1r28ia4e).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn on_ready_does_not_fire_when_the_port_is_taken() {
        let holder = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let taken = holder.local_addr().unwrap().port();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("index.qmd"), "# Hi\n").unwrap();
        let data = tempfile::tempdir().unwrap();
        let storage = StorageManager::new_with_data_dir(project.path(), data.path()).unwrap();
        let config = HubConfig {
            host: "127.0.0.1".to_string(),
            port: taken,
            watch_enabled: false,
            sync_interval_secs: None,
            ..HubConfig::default()
        };
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let on_ready: OnReadyCallback = Box::new(move |_ctx| {
            let _ = tx.send(());
        });

        let result = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            run_server_with(storage, config, None::<NoopExtend>, Some(on_ready), None),
        )
        .await
        .expect("the boot ends instead of serving");

        assert!(result.is_err(), "binding a held port fails the boot");
        assert!(
            rx.await.is_err(),
            "on_ready must not fire for a port another socket holds"
        );
        drop(holder);
    }

    // ── cookie_token ──────────────────────────────────────────────

    #[test]
    fn cookie_token_extracts_value() {
        let h = headers_with(&[("cookie", "quarto_hub_token=abc123")]);
        assert_eq!(cookie_token(&h, false).as_deref(), Some("abc123"));
    }

    #[test]
    fn cookie_token_among_multiple_cookies() {
        let h = headers_with(&[(
            "cookie",
            "other=x; quarto_hub_token=jwt.value.here; third=y",
        )]);
        assert_eq!(cookie_token(&h, false).as_deref(), Some("jwt.value.here"));
    }

    #[test]
    fn cookie_token_missing() {
        let h = headers_with(&[("cookie", "other=x; another=y")]);
        assert_eq!(cookie_token(&h, false), None);
    }

    #[test]
    fn cookie_token_no_cookie_header() {
        let h = HeaderMap::new();
        assert_eq!(cookie_token(&h, false), None);
    }

    #[test]
    fn cookie_token_empty_value() {
        let h = headers_with(&[("cookie", "quarto_hub_token=")]);
        assert_eq!(cookie_token(&h, false), None);
    }

    #[test]
    fn cookie_token_prefix_mismatch() {
        // "quarto_hub_token_v2" should NOT match "quarto_hub_token"
        let h = headers_with(&[("cookie", "quarto_hub_token_v2=abc")]);
        assert_eq!(cookie_token(&h, false), None);
    }

    // ── H3: mode-aware cookie name ────────────────────────────────

    #[test]
    fn cookie_token_secure_mode_reads_host_prefixed_name() {
        let h = headers_with(&[("cookie", "__Host-quarto_hub_token=abc123")]);
        assert_eq!(cookie_token(&h, true).as_deref(), Some("abc123"));
    }

    #[test]
    fn cookie_token_secure_mode_ignores_legacy_name() {
        // Accepting the unprefixed name in secure mode would forfeit the
        // whole point of `__Host-`: a subdomain-tossed cookie would
        // still authenticate.
        let h = headers_with(&[("cookie", "quarto_hub_token=abc123")]);
        assert_eq!(cookie_token(&h, true), None);
    }

    #[test]
    fn cookie_token_insecure_mode_ignores_host_prefixed_name() {
        let h = headers_with(&[("cookie", "__Host-quarto_hub_token=abc123")]);
        assert_eq!(cookie_token(&h, false), None);
    }

    #[test]
    fn cookie_token_secure_mode_picks_prefixed_among_both() {
        // Transitional jar: a stale legacy cookie sitting next to the
        // live prefixed one must not shadow it.
        let h = headers_with(&[(
            "cookie",
            "quarto_hub_token=stale; __Host-quarto_hub_token=live",
        )]);
        assert_eq!(cookie_token(&h, true).as_deref(), Some("live"));
    }

    // ── build_auth_cookie ─────────────────────────────────────────

    #[test]
    fn build_auth_cookie_secure() {
        let cookie = build_auth_cookie("mytoken", true, 3600);
        assert!(cookie.starts_with("__Host-quarto_hub_token=mytoken;"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("Secure"));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(cookie.contains("Path=/"));
        assert!(cookie.contains("Max-Age=3600"));
        // `__Host-` is only honoured without a Domain attribute.
        assert!(!cookie.contains("Domain"));
    }

    #[test]
    fn build_auth_cookie_insecure() {
        let cookie = build_auth_cookie("mytoken", false, 3600);
        assert!(cookie.starts_with("quarto_hub_token=mytoken;"));
        assert!(cookie.contains("HttpOnly"));
        assert!(!cookie.contains("Secure"));
        assert!(cookie.contains("SameSite=Lax"));
    }

    #[test]
    fn build_auth_cookie_max_age_matches_session_lifetime() {
        // Cookie lifetime follows the token's sliding expiry, not a
        // fixed 1h (that coupling died with the Google-JWT cookie).
        let idle = crate::session::DEFAULT_SESSION_IDLE_SECS;
        let cookie = build_auth_cookie("mytoken", true, idle);
        assert!(cookie.contains(&format!("Max-Age={idle}")));
    }

    #[test]
    fn build_clear_cookie_has_zero_max_age() {
        let cookie = build_clear_cookie(false);
        assert!(cookie.contains("Max-Age=0"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.starts_with("quarto_hub_token=;"));
    }

    #[test]
    fn build_clear_cookie_secure_restates_host_prefix_attributes() {
        // A clear for a `__Host-` cookie is itself subject to the
        // prefix rules — drop `Secure`/`Path=/` and the browser
        // rejects the clear, leaving the cookie in place.
        let cookie = build_clear_cookie(true);
        assert!(cookie.starts_with("__Host-quarto_hub_token=;"));
        assert!(cookie.contains("Max-Age=0"));
        assert!(cookie.contains("Secure"));
        assert!(cookie.contains("Path=/"));
    }

    #[test]
    fn build_clear_legacy_cookie_targets_unprefixed_name() {
        let cookie = build_clear_legacy_cookie();
        assert!(cookie.starts_with("quarto_hub_token=;"));
        assert!(cookie.contains("Max-Age=0"));
    }

    // ── check_csrf ────────────────────────────────────────────────

    #[test]
    fn csrf_accepts_xmlhttprequest() {
        let h = headers_with(&[("x-requested-with", "XMLHttpRequest")]);
        assert!(check_csrf(&h).is_ok());
    }

    #[test]
    fn csrf_accepts_case_insensitive() {
        let h = headers_with(&[("x-requested-with", "xmlhttprequest")]);
        assert!(check_csrf(&h).is_ok());
    }

    #[test]
    fn csrf_rejects_missing_header() {
        let h = HeaderMap::new();
        assert_eq!(check_csrf(&h), Err(StatusCode::FORBIDDEN));
    }

    #[test]
    fn csrf_rejects_wrong_value() {
        let h = headers_with(&[("x-requested-with", "fetch")]);
        assert_eq!(check_csrf(&h), Err(StatusCode::FORBIDDEN));
    }

    // ── local_request_allowed ─────────────────────────────────────

    #[test]
    fn local_requests_need_a_loopback_host_and_no_foreign_origin() {
        let allowed = |pairs: &[(&str, &str)]| local_request_allowed(&headers_with(pairs), None);
        assert!(allowed(&[("host", "127.0.0.1:3000")]));
        assert!(allowed(&[("host", "localhost:3000")]));
        assert!(allowed(&[("host", "[::1]:3000")]));
        assert!(allowed(&[
            ("host", "127.0.0.1:3000"),
            ("origin", "http://localhost:5173")
        ]));
        // No Host at all, or one that is not this machine (DNS rebinding).
        assert!(!allowed(&[]));
        assert!(!allowed(&[("host", "evil.example.com")]));
        assert!(!allowed(&[("host", "127.0.0.1.evil.example.com:3000")]));
        assert!(!allowed(&[("host", "192.168.1.20:3000")]));
        // A web page, an opaque origin, and junk.
        for origin in ["https://evil.example.com", "null", "not a url", ""] {
            assert!(
                !allowed(&[("host", "127.0.0.1:3000"), ("origin", origin)]),
                "{origin:?}"
            );
        }
        // HTTP/2 has no Host header; the authority is in the URI.
        assert!(local_request_allowed(
            &HeaderMap::new(),
            Some("localhost:3000")
        ));
        assert!(!local_request_allowed(
            &HeaderMap::new(),
            Some("evil.example.com")
        ));
    }

    // ── check_ws_origin ───────────────────────────────────────────

    #[test]
    fn ws_origin_accepts_matching_https() {
        let h = headers_with(&[
            ("origin", "https://hub.example.com"),
            ("host", "hub.example.com"),
        ]);
        assert!(check_ws_origin(&h).is_ok());
    }

    #[test]
    fn ws_origin_accepts_matching_http() {
        let h = headers_with(&[
            ("origin", "http://localhost:3000"),
            ("host", "localhost:3000"),
        ]);
        assert!(check_ws_origin(&h).is_ok());
    }

    #[test]
    fn ws_origin_rejects_mismatch() {
        let h = headers_with(&[("origin", "https://evil.com"), ("host", "hub.example.com")]);
        assert_eq!(check_ws_origin(&h), Err(StatusCode::FORBIDDEN));
    }

    #[test]
    fn ws_origin_rejects_missing_origin() {
        let h = headers_with(&[("host", "hub.example.com")]);
        assert_eq!(check_ws_origin(&h), Err(StatusCode::FORBIDDEN));
    }

    #[test]
    fn ws_origin_rejects_missing_host() {
        let h = headers_with(&[("origin", "https://hub.example.com")]);
        assert_eq!(check_ws_origin(&h), Err(StatusCode::FORBIDDEN));
    }

    // ── CSP ───────────────────────────────────────────────────────

    fn google_auth_config() -> auth::AuthConfig {
        auth::AuthConfig::new(
            "test-client-id".to_string(),
            Vec::new(),
            "https://accounts.google.com".to_string(),
            vec!["lh3.googleusercontent.com".to_string()],
            None,
            None,
            false,
        )
        .unwrap()
    }

    #[test]
    fn csp_google_issuer() {
        let config = google_auth_config();
        let csp = build_csp(&config);
        assert!(csp.contains("https://accounts.google.com"));
        assert!(csp.contains("https://lh3.googleusercontent.com"));
    }

    #[test]
    fn csp_custom_issuer() {
        let config = auth::AuthConfig::new(
            "test".to_string(),
            Vec::new(),
            "https://login.microsoftonline.com/tenant-id/v2.0".to_string(),
            vec!["graph.microsoft.com".to_string()],
            None,
            None,
            false,
        )
        .unwrap();
        let csp = build_csp(&config);
        assert!(csp.contains("https://login.microsoftonline.com"));
        assert!(csp.contains("https://graph.microsoft.com"));
        assert!(!csp.contains("accounts.google.com"));
    }

    #[test]
    fn csp_custom_image_domains() {
        let config = auth::AuthConfig::new(
            "test".to_string(),
            Vec::new(),
            "https://accounts.google.com".to_string(),
            vec![
                "avatars.example.com".to_string(),
                "cdn.example.com".to_string(),
            ],
            None,
            None,
            false,
        )
        .unwrap();
        let csp = build_csp(&config);
        assert!(csp.contains("https://avatars.example.com"));
        assert!(csp.contains("https://cdn.example.com"));
    }

    #[test]
    fn csp_default_image_domain_when_empty() {
        let config = auth::AuthConfig::new(
            "test".to_string(),
            Vec::new(),
            "https://accounts.google.com".to_string(),
            vec![],
            None,
            None,
            false,
        )
        .unwrap();
        let csp = build_csp(&config);
        assert!(csp.contains("https://lh3.googleusercontent.com"));
    }

    #[test]
    fn csp_disallows_arbitrary_websocket() {
        let config = google_auth_config();
        let csp = build_csp(&config);
        let connect_src = csp.split(';').find(|d| d.contains("connect-src")).unwrap();
        let has_bare_ws = connect_src
            .split_whitespace()
            .any(|tok| tok == "ws:" || tok == "wss:");
        assert!(
            !has_bare_ws,
            "connect-src must not allow arbitrary WebSocket hosts"
        );
    }

    #[test]
    fn csp_allows_only_the_typst_package_registry_beyond_self_and_issuer() {
        let config = google_auth_config();
        let csp = build_csp(&config);
        let connect_src = csp.split(';').find(|d| d.contains("connect-src")).unwrap();
        let hosts: Vec<&str> = connect_src
            .split_whitespace()
            .skip(1)
            .filter(|t| *t != "'self'" && *t != config.issuer_origin())
            .collect();
        assert_eq!(hosts, vec!["https://packages.typst.org"]);
    }

    #[test]
    fn csp_blocks_inline_scripts() {
        let config = google_auth_config();
        let csp = build_csp(&config);
        let script_src = csp.split(';').find(|d| d.contains("script-src")).unwrap();
        assert!(!script_src.contains("unsafe-inline"));
    }

    #[test]
    fn csp_has_default_self() {
        let config = google_auth_config();
        let csp = build_csp(&config);
        assert!(csp.contains("default-src 'self'"));
    }

    // ── AuthCallbackForm ──────────────────────────────────────────

    #[test]
    fn auth_callback_form_google_deserializes() {
        let form: AuthCallbackForm = serde_json::from_value(serde_json::json!({
            "credential": "eyJhbGciOiJSUzI1NiJ9.test",
            "g_csrf_token": "abc123"
        }))
        .unwrap();
        assert_eq!(form.credential, "eyJhbGciOiJSUzI1NiJ9.test");
        assert_eq!(form.g_csrf_token.as_deref(), Some("abc123"));
    }

    #[test]
    fn auth_callback_form_oidc_deserializes() {
        // `state` is an extra field serde ignores — the struct only holds fields
        // it actually uses. Verify credential and absent g_csrf_token.
        let form: AuthCallbackForm = serde_json::from_value(serde_json::json!({
            "credential": "eyJhbGciOiJSUzI1NiJ9.test",
            "state": "random-state-value"
        }))
        .unwrap();
        assert_eq!(form.credential, "eyJhbGciOiJSUzI1NiJ9.test");
        assert!(form.g_csrf_token.is_none());
    }

    // ── validate_callback_csrf ────────────────────────────────────

    fn google_csrf_form(token: &str) -> AuthCallbackForm {
        AuthCallbackForm {
            credential: "cred".to_string(),
            g_csrf_token: Some(token.to_string()),
        }
    }

    fn oidc_state_form(_state: &str) -> AuthCallbackForm {
        AuthCallbackForm {
            credential: "cred".to_string(),
            g_csrf_token: None,
        }
    }

    #[test]
    fn google_double_submit_accepts_matching_token() {
        let form = google_csrf_form("tok123");
        let headers = headers_with(&[("cookie", "g_csrf_token=tok123")]);
        assert!(validate_callback_csrf(
            &auth::CallbackCsrfMode::GoogleDoubleSubmit,
            &form,
            &headers
        ));
    }

    #[test]
    fn google_double_submit_rejects_mismatched_token() {
        let form = google_csrf_form("tok123");
        let headers = headers_with(&[("cookie", "g_csrf_token=other")]);
        assert!(!validate_callback_csrf(
            &auth::CallbackCsrfMode::GoogleDoubleSubmit,
            &form,
            &headers
        ));
    }

    #[test]
    fn google_double_submit_rejects_missing_form_token() {
        let form = AuthCallbackForm {
            credential: "cred".to_string(),
            g_csrf_token: None,
        };
        let headers = headers_with(&[("cookie", "g_csrf_token=tok123")]);
        assert!(!validate_callback_csrf(
            &auth::CallbackCsrfMode::GoogleDoubleSubmit,
            &form,
            &headers
        ));
    }

    #[test]
    fn google_double_submit_rejects_empty_form_token() {
        let form = google_csrf_form("");
        let headers = headers_with(&[("cookie", "g_csrf_token=tok123")]);
        assert!(!validate_callback_csrf(
            &auth::CallbackCsrfMode::GoogleDoubleSubmit,
            &form,
            &headers
        ));
    }

    #[test]
    fn google_double_submit_rejects_missing_cookie() {
        let form = google_csrf_form("tok123");
        let headers = HeaderMap::new();
        assert!(!validate_callback_csrf(
            &auth::CallbackCsrfMode::GoogleDoubleSubmit,
            &form,
            &headers
        ));
    }

    #[test]
    fn oidc_state_fails_safe_until_implemented() {
        // OidcState is a placeholder: the pre-flight endpoint and signed cookie
        // that would make this check stateful do not exist yet. Validate that
        // the callback always rejects rather than silently passing.
        let form = oidc_state_form("any-state");
        let headers = headers_with(&[("cookie", "oidc_state=any-state")]);
        assert!(!validate_callback_csrf(
            &auth::CallbackCsrfMode::OidcState {
                cookie_name: "oidc_state"
            },
            &form,
            &headers
        ));
    }

    // ── format_peer_info ──────────────────────────────────────────

    #[test]
    fn format_peer_info_with_both_ids() {
        let info = Some(samod::PeerInfo {
            peer_id: samod::PeerId::from("peer-abc123"),
            storage_id: Some(samod::StorageId::from("store-xyz")),
        });
        assert_eq!(
            format_peer_info(info.as_ref()),
            ("peer-abc123".to_string(), "store-xyz".to_string())
        );
    }

    #[test]
    fn format_peer_info_without_storage_id() {
        let info = Some(samod::PeerInfo {
            peer_id: samod::PeerId::from("peer-abc123"),
            storage_id: None,
        });
        assert_eq!(
            format_peer_info(info.as_ref()),
            ("peer-abc123".to_string(), "-".to_string())
        );
    }

    #[test]
    fn format_peer_info_none() {
        assert_eq!(format_peer_info(None), ("-".to_string(), "-".to_string()));
    }
}
