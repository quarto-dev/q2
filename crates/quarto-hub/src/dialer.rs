//! samod [`Dialer`]s that add handshake headers, and the bearer tokens they
//! send.
//!
//! samod's built-in `dial_websocket` cannot set request headers, so a hub
//! behind an authenticating front is unreachable with it. These dialers
//! reimplement the (small) tungstenite connect path with headers added:
//!
//! - [`BearerDialer`] sends `Authorization: Bearer`, fetching a fresh token
//!   from a [`TokenSource`] on every (re)connect.
//! - [`HeaderDialer`] sends a fixed set of headers, such as the relay key a
//!   token-gated gateway in front of a hub requires.
//!
//! The token sources:
//!
//! - [`StaticTokenSource`]: one fixed token (tests, `--token`).
//! - [`CommandTokenSource`]: runs a command for each connection attempt,
//!   such as `posit connect token`, and asks it for a new token after the
//!   server refuses one.
//!
//! These lived in `quarto-hub-provider` until the hub itself needed them to
//! dial an authenticated upstream (`q2 hub --upstream`); that crate
//! re-exports them.
//!
//! The byte-mapping mirrors samod's private `ws_to_bytes`: binary frames carry
//! sync bytes, Ping/Pong are transport-level and dropped, Close ends the
//! stream, and a Text frame is a protocol error. We replicate it here (it is
//! not part of samod's public API) rather than fork samod.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use futures::{SinkExt, StreamExt};
use samod::{DialError, Dialer, Transport};
use tungstenite::Message;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::client::Request;
use tungstenite::http::StatusCode;
use tungstenite::http::header::{AUTHORIZATION, HeaderName, HeaderValue};
use url::Url;

/// Why a dial attempt, or the transport it produced, failed.
#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    /// Failed to build or perform the websocket handshake (bad header).
    #[error("websocket handshake error: {0}")]
    Handshake(String),

    /// The websocket URL can never form a valid handshake request (e.g. a
    /// non-ws(s) scheme). The URL is fixed at dialer construction, so
    /// retrying can never succeed — this surfaces as a permanent dial
    /// failure, not a retry (bd-q96fhj3q).
    #[error("invalid websocket url: {0} (the server URL must use ws:// or wss://)")]
    InvalidUrl(String),

    /// A transport-level protocol violation (e.g. a text frame on the sync
    /// socket, or a send/receive error).
    #[error("sync transport error: {0}")]
    Protocol(String),

    /// The token source could not provide a token this time. Transient: the
    /// next attempt asks again.
    #[error("token error: {0}")]
    Token(String),

    /// The server answered the handshake with HTTP 401. Transient: the
    /// dialer tells the token source ([`TokenSource::note_unauthorized`]),
    /// which supplies a new token on the next attempt or gives up with
    /// [`TransportError::LoginRequired`].
    #[error("the server refused the token (HTTP 401)")]
    Unauthorized,

    /// No token the source can supply will be accepted until the user signs
    /// in again. Permanent: the dialer stops. The message says what to do.
    #[error("{0}")]
    LoginRequired(String),
}

/// A future yielding a fresh Bearer token (Send: the dialer runs on the
/// multi-threaded runtime and samod's `Dialer::connect` returns a Send future).
pub type BearerFuture = Pin<Box<dyn Future<Output = Result<String, TransportError>> + Send>>;

/// Supplies a fresh Bearer token for each (re)connect.
///
/// Called by [`BearerDialer::connect`] on the initial dial and every
/// reconnection, so the implementation can hand back its latest token,
/// keeping reconnections authenticated across token refreshes without
/// restarting the process.
pub trait TokenSource: Send + Sync + 'static {
    /// The token for the next handshake. Return
    /// [`TransportError::LoginRequired`] to stop dialing for good; any other
    /// error is retried.
    fn fresh_bearer(&self) -> BearerFuture;

    /// The server refused the last token with HTTP 401. A source that can
    /// tell an expired token from a fresh one uses this to ask for a new
    /// token on the next call. The default does nothing.
    fn note_unauthorized(&self) {}
}

/// A fixed token.
pub struct StaticTokenSource {
    token: String,
    /// See [`StaticTokenSource::strict`].
    strict: bool,
    refused: AtomicBool,
}

impl StaticTokenSource {
    /// A fixed token, offered again on every attempt even after the server
    /// refuses it.
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            strict: false,
            refused: AtomicBool::new(false),
        }
    }

    /// A fixed token whose first refusal is final: the token can never
    /// change, so after a 401 the next attempt fails with
    /// [`TransportError::LoginRequired`] instead of retrying forever.
    pub fn strict(token: impl Into<String>) -> Self {
        Self {
            strict: true,
            ..Self::new(token)
        }
    }
}

impl TokenSource for StaticTokenSource {
    fn fresh_bearer(&self) -> BearerFuture {
        let result = if self.strict && self.refused.load(Ordering::SeqCst) {
            Err(TransportError::LoginRequired(
                "the server refused the token; supply a valid one and restart".to_string(),
            ))
        } else {
            Ok(self.token.clone())
        };
        Box::pin(async move { result })
    }

    fn note_unauthorized(&self) {
        self.refused.store(true, Ordering::SeqCst);
    }
}

/// How long one run of a token command may take. `posit connect token
/// --refresh` contacts the server; a command that hangs must not hang the
/// hub's start or its redial loop.
pub const TOKEN_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

/// The exit status with which a token command says the user must sign in
/// again (no stored credentials, or the server refused the refresh). This
/// is `posit connect token`'s contract.
pub const LOGIN_REQUIRED_EXIT_CODE: i32 = 4;

/// A token source that runs a command for every connection attempt and uses
/// its trimmed standard output as the token, such as `posit connect token`.
///
/// - After the server refuses a token ([`TokenSource::note_unauthorized`]),
///   the next run appends the refresh argument (`--refresh` for posit-cli),
///   if one was given, so the command fetches a new token instead of
///   printing the stored, expired one.
/// - The command exiting with [`LOGIN_REQUIRED_EXIT_CODE`] is permanent, as
///   is a 401 for a token that was just refreshed, or (without a refresh
///   argument) the command printing the very token the server just refused.
///   Each gives [`TransportError::LoginRequired`] with the login hint.
/// - Any other failure of the command is transient, reported with the
///   command's standard error. So is a run longer than
///   [`TOKEN_COMMAND_TIMEOUT`]: the command is killed.
///
/// The token is never logged.
pub struct CommandTokenSource {
    program: String,
    args: Vec<String>,
    refresh_arg: Option<String>,
    login_hint: String,
    timeout: Duration,
    state: Arc<Mutex<CommandState>>,
}

#[derive(Default)]
struct CommandState {
    /// The server refused the last token: refresh on the next run.
    refresh_next: bool,
    /// The last token came from a run with the refresh argument.
    last_was_refresh: bool,
    /// The last token handed out, to spot a command that keeps printing a
    /// refused token when it has no refresh argument.
    last_token: Option<String>,
    /// Set once nothing but a new sign-in can help.
    login_required: bool,
}

impl CommandTokenSource {
    /// A source running `command` (program first, then its arguments).
    /// Fails when `command` is empty.
    pub fn new(command: Vec<String>) -> Result<Self, TransportError> {
        let mut command = command.into_iter();
        let program = command
            .next()
            .filter(|p| !p.is_empty())
            .ok_or_else(|| TransportError::Token("the token command is empty".to_string()))?;
        Ok(Self {
            program,
            args: command.collect(),
            refresh_arg: None,
            login_hint: "the token command says you must sign in again".to_string(),
            timeout: TOKEN_COMMAND_TIMEOUT,
            state: Arc::default(),
        })
    }

    /// Append `arg` to the command after the server refuses a token.
    pub fn with_refresh_arg(mut self, arg: impl Into<String>) -> Self {
        self.refresh_arg = Some(arg.into());
        self
    }

    /// The message given when the user must sign in again, saying how.
    pub fn with_login_hint(mut self, hint: impl Into<String>) -> Self {
        self.login_hint = hint.into();
        self
    }

    /// How long one run of the command may take (default
    /// [`TOKEN_COMMAND_TIMEOUT`]).
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn display(&self) -> String {
        std::iter::once(self.program.as_str())
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl TokenSource for CommandTokenSource {
    fn fresh_bearer(&self) -> BearerFuture {
        let state = self.state.clone();
        let login_hint = self.login_hint.clone();
        let display = self.display();
        let timeout = self.timeout;
        let (use_refresh, mut command) = {
            let st = state.lock().expect("token state poisoned");
            if st.login_required {
                return Box::pin(async move { Err(TransportError::LoginRequired(login_hint)) });
            }
            let use_refresh = st.refresh_next && self.refresh_arg.is_some();
            let mut command = tokio::process::Command::new(&self.program);
            command.args(&self.args);
            if use_refresh && let Some(arg) = &self.refresh_arg {
                command.arg(arg);
            }
            (use_refresh, command)
        };
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        Box::pin(async move {
            // On a timeout the future is dropped, and kill_on_drop ends
            // the command.
            let output = tokio::time::timeout(timeout, command.output())
                .await
                .map_err(|_| {
                    TransportError::Token(format!(
                        "token command `{display}` did not finish within {}s",
                        timeout.as_secs_f32()
                    ))
                })?
                .map_err(|e| {
                    TransportError::Token(format!("could not run token command `{display}`: {e}"))
                })?;
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if output.status.code() == Some(LOGIN_REQUIRED_EXIT_CODE) {
                state.lock().expect("token state poisoned").login_required = true;
                return Err(TransportError::LoginRequired(login_hint));
            }
            if !output.status.success() {
                let detail = if stderr.is_empty() {
                    String::new()
                } else {
                    format!(": {stderr}")
                };
                return Err(TransportError::Token(format!(
                    "token command `{display}` failed ({}){detail}",
                    output.status
                )));
            }
            let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if token.is_empty() {
                return Err(TransportError::Token(format!(
                    "token command `{display}` printed no token"
                )));
            }

            let mut st = state.lock().expect("token state poisoned");
            if st.refresh_next && !use_refresh && st.last_token.as_deref() == Some(token.as_str()) {
                // No way to ask for a new token, and the command printed the
                // one the server just refused: retrying cannot help.
                st.login_required = true;
                return Err(TransportError::LoginRequired(login_hint));
            }
            st.refresh_next = false;
            st.last_was_refresh = use_refresh;
            st.last_token = Some(token.clone());
            Ok(token)
        })
    }

    fn note_unauthorized(&self) {
        let mut st = self.state.lock().expect("token state poisoned");
        if st.last_was_refresh {
            // A token fetched fresh was refused: the sign-in itself is no
            // longer good.
            st.login_required = true;
        }
        st.refresh_next = true;
    }
}

/// Set to `1` to let a token cross the network unencrypted
/// ([`check_token_transport`]).
pub const ALLOW_INSECURE_ENV: &str = "Q2_HUB_UPSTREAM_ALLOW_INSECURE";

/// Whether `host` names this machine: `localhost`, a name under
/// `.localhost`, or a loopback address (IPv6 with or without brackets).
pub fn is_loopback_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match host.parse::<std::net::IpAddr>() {
        Ok(addr) => addr.is_loopback(),
        Err(_) => {
            let name = host.trim_end_matches('.').to_ascii_lowercase();
            name == "localhost" || name.ends_with(".localhost")
        }
    }
}

/// Whether `url`'s host names this machine ([`is_loopback_host`]).
pub fn is_loopback_url(url: &Url) -> bool {
    url.host_str().is_some_and(is_loopback_host)
}

/// Why a token must not be sent to `url`, if it must not: `ws://` and
/// `http://` to a host that is not this machine would put the token on
/// the network unencrypted. `allow_insecure` is the override.
pub fn token_transport_refusal(url: &Url, allow_insecure: bool) -> Option<String> {
    let cleartext = matches!(url.scheme(), "ws" | "http") && !is_loopback_url(url);
    if !cleartext || allow_insecure {
        return None;
    }
    let (secure, host) = (
        if url.scheme() == "ws" {
            "wss://"
        } else {
            "https://"
        },
        url.host_str().unwrap_or_default(),
    );
    Some(format!(
        "refusing to send a token to {host} over {}://, which is not encrypted. Use \
         {secure}, or set {ALLOW_INSECURE_ENV}=1 to allow it",
        url.scheme()
    ))
}

/// Refuse to send a token to `url` in cleartext, unless
/// [`ALLOW_INSECURE_ENV`] is `1`. The same rule the hub MCP client applies
/// to its bearer token.
pub fn check_token_transport(url: &Url) -> Result<(), String> {
    let allow_insecure = std::env::var(ALLOW_INSECURE_ENV).is_ok_and(|v| v == "1");
    match token_transport_refusal(url, allow_insecure) {
        Some(why) => Err(why),
        None => {
            if allow_insecure && token_transport_refusal(url, false).is_some() {
                tracing::warn!(
                    host = url.host_str().unwrap_or_default(),
                    "{ALLOW_INSECURE_ENV}=1: sending a token over an unencrypted connection"
                );
            }
            Ok(())
        }
    }
}

/// A samod [`Dialer`] that dials `url` over an authenticated websocket.
pub struct BearerDialer {
    url: Url,
    token_source: Arc<dyn TokenSource>,
}

impl BearerDialer {
    pub fn new(url: Url, token_source: Arc<dyn TokenSource>) -> Self {
        Self { url, token_source }
    }
}

/// A samod [`Dialer`] that dials `url` with a fixed set of handshake headers.
///
/// The headers are validated once, at construction: unlike a bearer token,
/// they never change between attempts, so a malformed one could never
/// succeed on retry.
pub struct HeaderDialer {
    url: Url,
    headers: Vec<(HeaderName, HeaderValue)>,
}

impl HeaderDialer {
    /// A dialer for `url` sending each `(name, value)` pair on every
    /// handshake. Fails with [`TransportError::Handshake`] when a name or a
    /// value is not legal in an HTTP header.
    pub fn new(url: Url, headers: Vec<(String, String)>) -> Result<Self, TransportError> {
        let headers = headers
            .into_iter()
            .map(|(name, value)| {
                let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| {
                    TransportError::Handshake(format!("'{name}' is not a valid header name"))
                })?;
                let value = HeaderValue::from_str(&value).map_err(|_| {
                    TransportError::Handshake(format!("the value of '{name}' is not valid"))
                })?;
                Ok((name, value))
            })
            .collect::<Result<Vec<_>, TransportError>>()?;
        Ok(Self { url, headers })
    }

    /// The handshake request this dialer sends.
    pub(crate) fn build_request(&self) -> Result<Request, TransportError> {
        let mut request = websocket_request(&self.url)?;
        for (name, value) in &self.headers {
            request.headers_mut().insert(name.clone(), value.clone());
        }
        Ok(request)
    }
}

/// A websocket client handshake request for `url`, with no extra headers.
fn websocket_request(url: &Url) -> Result<Request, TransportError> {
    // tungstenite validates the scheme only at connect time; reject it here
    // so a bad --server URL is a permanent, nameable failure (bd-q96fhj3q).
    match url.scheme() {
        "ws" | "wss" => {}
        scheme => {
            return Err(TransportError::InvalidUrl(format!(
                "unsupported scheme '{scheme}'"
            )));
        }
    }
    url.as_str()
        .into_client_request()
        .map_err(|e| TransportError::InvalidUrl(e.to_string()))
}

/// Build a websocket client handshake request for `url` carrying an
/// `Authorization: Bearer <bearer>` header.
pub(crate) fn build_auth_request(url: &Url, bearer: &str) -> Result<Request, TransportError> {
    let mut request = websocket_request(url)?;
    let value = format!("Bearer {bearer}").parse().map_err(|_| {
        TransportError::Handshake("bearer token is not a valid header value".into())
    })?;
    request.headers_mut().insert(AUTHORIZATION, value);
    Ok(request)
}

/// Map an inbound tungstenite message to the transport's byte protocol.
///
/// `Some(Ok(bytes))` for a binary sync frame, `None` to drop the frame
/// (Close / Ping / Pong / raw Frame), `Some(Err(_))` for a protocol violation
/// (an unexpected text frame on the sync socket).
pub(crate) fn inbound_to_bytes(msg: Message) -> Option<Result<Vec<u8>, TransportError>> {
    match msg {
        Message::Binary(data) => Some(Ok(data.to_vec())),
        Message::Close(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => None,
        Message::Text(_) => Some(Err(TransportError::Protocol(
            "unexpected text message on sync websocket".into(),
        ))),
    }
}

/// Wrap outbound sync bytes as a binary websocket frame.
pub(crate) fn outbound_to_ws(bytes: Vec<u8>) -> Message {
    Message::Binary(bytes.into())
}

/// Whether a dial failure is the server's 401.
fn is_unauthorized(err: &DialError<TransportError>) -> bool {
    match err {
        DialError::TransientFailure(e) => e
            .downcast_ref::<TransportError>()
            .is_some_and(|e| matches!(e, TransportError::Unauthorized)),
        DialError::PermanentFailure(_) => false,
    }
}

impl Dialer for BearerDialer {
    // URL-shaped failures can never succeed on retry — the URL is fixed at
    // construction — so they are permanent (bd-q96fhj3q), as is the token
    // source saying the user must sign in again. Everything else stays
    // transient, matching samod 0.13: a fresh token is fetched per attempt
    // (auth rejections can clear), and connect errors are network.
    type Error = TransportError;

    fn url(&self) -> Url {
        self.url.clone()
    }

    fn connect(&self) -> BoxFuture<'static, Result<Transport, DialError<Self::Error>>> {
        let url = self.url.clone();
        let token_source = self.token_source.clone();
        Box::pin(async move {
            // Fresh token per (re)connect — the source may have refreshed it
            // since the last attempt.
            let bearer = match token_source.fresh_bearer().await {
                Ok(bearer) => bearer,
                Err(err @ TransportError::LoginRequired(_)) => {
                    return Err(DialError::PermanentFailure(err));
                }
                Err(err) => return Err(DialError::transient(err)),
            };
            let request = match build_auth_request(&url, &bearer) {
                Ok(request) => request,
                Err(err @ TransportError::InvalidUrl(_)) => {
                    return Err(DialError::PermanentFailure(err));
                }
                Err(err) => return Err(DialError::transient(err)),
            };
            let result = connect_transport(request).await;
            if let Err(err) = &result
                && is_unauthorized(err)
            {
                token_source.note_unauthorized();
            }
            result
        })
    }
}

impl Dialer for HeaderDialer {
    // The headers were validated at construction, so the only permanent
    // failure left is the URL's, as for BearerDialer (bd-q96fhj3q).
    type Error = TransportError;

    fn url(&self) -> Url {
        self.url.clone()
    }

    fn connect(&self) -> BoxFuture<'static, Result<Transport, DialError<Self::Error>>> {
        let request = self.build_request();
        Box::pin(async move {
            let request = request.map_err(|err| match err {
                TransportError::InvalidUrl(_) => DialError::PermanentFailure(err),
                err => DialError::transient(err),
            })?;
            connect_transport(request).await
        })
    }
}

/// Perform the websocket handshake for `request` and wrap the socket as a
/// samod [`Transport`].
async fn connect_transport(request: Request) -> Result<Transport, DialError<TransportError>> {
    let (ws, _response) = match tokio_tungstenite::connect_async(request).await {
        Ok(ok) => ok,
        // A URL error at connect (e.g. a scheme tungstenite rejects)
        // is a property of the fixed URL, never of the network.
        Err(tungstenite::Error::Url(err)) => {
            return Err(DialError::PermanentFailure(TransportError::InvalidUrl(
                err.to_string(),
            )));
        }
        // Connect answers an expired or invalid token with 401 and an HTML
        // body; act on the status alone.
        Err(tungstenite::Error::Http(response))
            if response.status() == StatusCode::UNAUTHORIZED =>
        {
            return Err(DialError::transient(TransportError::Unauthorized));
        }
        Err(err) => return Err(DialError::transient(err)),
    };
    let (write, read) = ws.split();

    // Inbound: tungstenite frames -> sync bytes (dropping control frames).
    let msg_stream = read
        .filter_map(|res| async move {
            match res {
                Ok(msg) => inbound_to_bytes(msg),
                Err(e) => Some(Err(TransportError::Protocol(format!(
                    "websocket receive error: {e}"
                )))),
            }
        })
        .boxed();

    // Outbound: sync bytes -> binary frames.
    let msg_sink = write
        .sink_map_err(|e| TransportError::Protocol(format!("websocket send error: {e}")))
        .with(|bytes: Vec<u8>| {
            futures::future::ready(Ok::<Message, TransportError>(outbound_to_ws(bytes)))
        });

    Ok(Transport::new(msg_stream, msg_sink))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_request_carries_bearer_header_and_target() {
        let url = Url::parse("wss://hub.example.com/ws").unwrap();
        let req = build_auth_request(&url, "tok-123").unwrap();

        let auth = req
            .headers()
            .get(AUTHORIZATION)
            .expect("Authorization header present");
        assert_eq!(auth, "Bearer tok-123");
        assert_eq!(req.uri().host(), Some("hub.example.com"));
        assert_eq!(req.uri().path(), "/ws");
    }

    #[test]
    fn auth_request_rejects_a_token_with_invalid_header_bytes() {
        let url = Url::parse("wss://hub.example.com/ws").unwrap();
        // A newline is not a legal header value byte.
        let err = build_auth_request(&url, "bad\ntoken").unwrap_err();
        assert!(matches!(err, TransportError::Handshake(_)));
    }

    #[test]
    fn binary_frames_map_to_their_bytes() {
        let out = inbound_to_bytes(Message::Binary(vec![1, 2, 3].into()));
        assert_eq!(out.unwrap().unwrap(), vec![1, 2, 3]);
    }

    #[test]
    fn control_frames_are_dropped() {
        assert!(inbound_to_bytes(Message::Close(None)).is_none());
        assert!(inbound_to_bytes(Message::Ping(vec![].into())).is_none());
        assert!(inbound_to_bytes(Message::Pong(vec![].into())).is_none());
    }

    #[test]
    fn text_frames_are_a_protocol_error() {
        let out = inbound_to_bytes(Message::Text("hello".into()));
        assert!(matches!(out, Some(Err(TransportError::Protocol(_)))));
    }

    #[test]
    fn outbound_bytes_become_a_binary_frame() {
        match outbound_to_ws(vec![4, 5, 6]) {
            Message::Binary(data) => assert_eq!(data.to_vec(), vec![4, 5, 6]),
            other => panic!("expected Binary frame, got {other:?}"),
        }
    }

    // bd-q96fhj3q: Url::parse accepts https://; tungstenite rejects it when
    // the handshake request is built. That case is a permanent
    // misconfiguration (the URL is fixed at construction) and must be
    // distinguishable from the bearer-header case, which stays transient
    // because a fresh token is fetched per attempt.
    #[test]
    fn auth_request_rejects_a_non_ws_scheme_as_invalid_url() {
        let url = Url::parse("https://hub.example.com/ws").unwrap();
        let err = build_auth_request(&url, "tok-123").unwrap_err();
        assert!(
            matches!(err, TransportError::InvalidUrl(_)),
            "expected InvalidUrl, got {err:?}"
        );
    }

    #[tokio::test]
    async fn connect_with_a_non_ws_scheme_is_a_permanent_failure() {
        let dialer = BearerDialer::new(
            Url::parse("https://hub.example.com/ws").unwrap(),
            Arc::new(StaticTokenSource::new("tok-123")),
        );
        match dialer.connect().await {
            Err(err @ DialError::PermanentFailure(_)) => {
                let msg = err.to_string();
                assert!(
                    msg.contains("invalid websocket url"),
                    "permanent failure should name the URL as the cause, got: {msg}"
                );
            }
            Err(err) => panic!("expected a permanent failure, got transient: {err}"),
            Ok(_) => panic!("expected a permanent failure, got a live transport"),
        }
    }

    #[tokio::test]
    async fn connect_with_an_invalid_bearer_header_stays_transient() {
        // The bearer is refetched per attempt, so a header-invalid token can
        // clear on retry — this case must NOT become permanent.
        let dialer = BearerDialer::new(
            Url::parse("wss://hub.example.com/ws").unwrap(),
            Arc::new(StaticTokenSource::new("bad\ntoken")),
        );
        match dialer.connect().await {
            Err(DialError::TransientFailure(_)) => {}
            Err(err) => panic!("expected a transient failure, got permanent: {err}"),
            Ok(_) => panic!("expected a transient failure, got a live transport"),
        }
    }

    fn relay_headers() -> Vec<(String, String)> {
        vec![
            ("X-Relay-Key".to_string(), "secret-1".to_string()),
            ("X-Other".to_string(), "two".to_string()),
        ]
    }

    #[test]
    fn header_request_carries_every_configured_header_and_target() {
        let dialer = HeaderDialer::new(
            Url::parse("ws://127.0.0.1:40404/ws").unwrap(),
            relay_headers(),
        )
        .unwrap();
        let req = dialer.build_request().unwrap();

        assert_eq!(req.headers().get("x-relay-key").unwrap(), "secret-1");
        assert_eq!(req.headers().get("x-other").unwrap(), "two");
        assert_eq!(req.headers().get(AUTHORIZATION), None);
        assert_eq!(req.uri().host(), Some("127.0.0.1"));
        assert_eq!(req.uri().port_u16(), Some(40404));
        assert_eq!(req.uri().path(), "/ws");
    }

    #[test]
    fn header_dialer_rejects_an_invalid_header_name_at_construction() {
        let err = HeaderDialer::new(
            Url::parse("ws://127.0.0.1:40404/ws").unwrap(),
            vec![("not a header".to_string(), "v".to_string())],
        )
        .err()
        .expect("a header name with spaces must be rejected");
        assert!(matches!(err, TransportError::Handshake(_)), "got {err:?}");
    }

    #[test]
    fn header_dialer_rejects_an_invalid_header_value_at_construction() {
        let err = HeaderDialer::new(
            Url::parse("ws://127.0.0.1:40404/ws").unwrap(),
            vec![("X-Relay-Key".to_string(), "bad\nvalue".to_string())],
        )
        .err()
        .expect("a header value with a newline must be rejected");
        assert!(matches!(err, TransportError::Handshake(_)), "got {err:?}");
    }

    #[tokio::test]
    async fn header_dialer_connect_with_a_non_ws_scheme_is_a_permanent_failure() {
        let dialer = HeaderDialer::new(
            Url::parse("https://127.0.0.1:40404/ws").unwrap(),
            relay_headers(),
        )
        .unwrap();
        match dialer.connect().await {
            Err(err @ DialError::PermanentFailure(_)) => {
                assert!(
                    err.to_string().contains("invalid websocket url"),
                    "permanent failure should name the URL as the cause, got: {err}"
                );
            }
            Err(err) => panic!("expected a permanent failure, got transient: {err}"),
            Ok(_) => panic!("expected a permanent failure, got a live transport"),
        }
    }

    struct FailingTokenSource;

    impl TokenSource for FailingTokenSource {
        fn fresh_bearer(&self) -> BearerFuture {
            Box::pin(async { Err(TransportError::Token("auth bridge is down".into())) })
        }
    }

    #[tokio::test]
    async fn connect_with_a_failing_token_source_stays_transient() {
        let dialer = BearerDialer::new(
            Url::parse("wss://hub.example.com/ws").unwrap(),
            Arc::new(FailingTokenSource),
        );
        match dialer.connect().await {
            Err(DialError::TransientFailure(_)) => {}
            Err(err) => panic!("expected a transient failure, got permanent: {err}"),
            Ok(_) => panic!("expected a transient failure, got a live transport"),
        }
    }

    #[tokio::test]
    async fn static_token_is_offered_again_after_a_refusal() {
        let source = StaticTokenSource::new("tok");
        source.note_unauthorized();
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok");
    }

    #[tokio::test]
    async fn strict_static_token_is_final_after_a_refusal() {
        let source = StaticTokenSource::strict("tok");
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok");
        source.note_unauthorized();
        let err = source.fresh_bearer().await.unwrap_err();
        assert!(matches!(err, TransportError::LoginRequired(_)), "{err:?}");
    }

    // ── CommandTokenSource ──────────────────────────────────────────────
    //
    // The commands are `echo <words>` (any appended argument is echoed
    // too, so the refresh argument shows up in the token) and a shell
    // `exit <n>`, spelled per platform.

    #[cfg(unix)]
    fn echo_cmd(words: &str) -> Vec<String> {
        vec!["echo".to_string(), words.to_string()]
    }

    #[cfg(not(unix))]
    fn echo_cmd(words: &str) -> Vec<String> {
        vec![
            "cmd".to_string(),
            "/C".to_string(),
            "echo".to_string(),
            words.to_string(),
        ]
    }

    #[cfg(unix)]
    fn exit_cmd(code: i32) -> Vec<String> {
        vec![
            "sh".to_string(),
            "-c".to_string(),
            format!("echo oops >&2; exit {code}"),
        ]
    }

    #[cfg(not(unix))]
    fn exit_cmd(code: i32) -> Vec<String> {
        vec![
            "cmd".to_string(),
            "/C".to_string(),
            format!("echo oops 1>&2 & exit {code}"),
        ]
    }

    #[tokio::test]
    async fn command_token_is_its_trimmed_stdout() {
        let source = CommandTokenSource::new(echo_cmd("tok-1")).unwrap();
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok-1");
    }

    #[test]
    fn an_empty_token_command_is_rejected() {
        assert!(CommandTokenSource::new(Vec::new()).is_err());
        assert!(CommandTokenSource::new(vec![String::new()]).is_err());
    }

    #[tokio::test]
    async fn command_refreshes_after_a_refusal_then_gives_up_on_a_second() {
        let source = CommandTokenSource::new(echo_cmd("tok"))
            .unwrap()
            .with_refresh_arg("--refresh")
            .with_login_hint("run `login`");
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok");
        // A second ordinary fetch does not refresh.
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok");

        source.note_unauthorized();
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok --refresh");
        // Back to the stored token once the refresh succeeded.
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok");

        // A 401 right after a refresh means the sign-in is gone.
        source.note_unauthorized();
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok --refresh");
        source.note_unauthorized();
        match source.fresh_bearer().await.unwrap_err() {
            TransportError::LoginRequired(msg) => assert_eq!(msg, "run `login`"),
            other => panic!("expected LoginRequired, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn command_without_refresh_gives_up_when_it_repeats_a_refused_token() {
        let source = CommandTokenSource::new(echo_cmd("tok")).unwrap();
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok");
        source.note_unauthorized();
        let err = source.fresh_bearer().await.unwrap_err();
        assert!(matches!(err, TransportError::LoginRequired(_)), "{err:?}");
    }

    #[tokio::test]
    async fn command_exit_4_means_sign_in_again() {
        let source = CommandTokenSource::new(exit_cmd(LOGIN_REQUIRED_EXIT_CODE))
            .unwrap()
            .with_login_hint("run `login`");
        let err = source.fresh_bearer().await.unwrap_err();
        assert!(matches!(err, TransportError::LoginRequired(_)), "{err:?}");
        // And it stays that way without running the command again.
        let err = source.fresh_bearer().await.unwrap_err();
        assert!(matches!(err, TransportError::LoginRequired(_)), "{err:?}");
    }

    #[tokio::test]
    async fn other_command_failures_are_transient_and_carry_stderr() {
        let source = CommandTokenSource::new(exit_cmd(1)).unwrap();
        match source.fresh_bearer().await.unwrap_err() {
            TransportError::Token(msg) => assert!(msg.contains("oops"), "{msg}"),
            other => panic!("expected Token, got {other:?}"),
        }
    }

    #[cfg(unix)]
    fn slow_cmd() -> Vec<String> {
        vec![
            "sh".to_string(),
            "-c".to_string(),
            "sleep 20; echo late".to_string(),
        ]
    }

    #[cfg(not(unix))]
    fn slow_cmd() -> Vec<String> {
        // `timeout` needs a console; ping waits about a second per echo.
        ["ping", "-n", "20", "127.0.0.1"].map(String::from).to_vec()
    }

    #[tokio::test]
    async fn a_token_command_that_hangs_times_out_as_a_transient_failure() {
        let source = CommandTokenSource::new(slow_cmd())
            .unwrap()
            .with_timeout(Duration::from_millis(200));
        let started = std::time::Instant::now();
        match source.fresh_bearer().await.unwrap_err() {
            TransportError::Token(msg) => assert!(msg.contains("did not finish"), "{msg}"),
            other => panic!("expected Token, got {other:?}"),
        }
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn loopback_urls_are_recognized() {
        for url in [
            "ws://127.0.0.1:3000/ws",
            "ws://127.8.9.10/ws",
            "http://localhost:3939/",
            "http://LocalHost./",
            "ws://app.localhost/ws",
            "ws://[::1]:3000/ws",
        ] {
            assert!(is_loopback_url(&Url::parse(url).unwrap()), "{url}");
        }
        for url in [
            "ws://192.168.1.5/ws",
            "ws://example.com/ws",
            "ws://localhost.example.com/ws",
            "ws://127.0.0.1.example.com/ws",
            "ws://[::2]/ws",
        ] {
            assert!(!is_loopback_url(&Url::parse(url).unwrap()), "{url}");
        }
    }

    #[test]
    fn a_token_is_not_sent_in_cleartext_beyond_this_machine() {
        let refused = |url: &str| token_transport_refusal(&Url::parse(url).unwrap(), false);
        assert!(refused("wss://hub.example.com/ws").is_none());
        assert!(refused("https://c.example.com/").is_none());
        assert!(refused("ws://127.0.0.1:3000/ws").is_none());
        assert!(refused("http://localhost:3939/").is_none());
        let why = refused("ws://hub.example.com/ws").expect("cleartext to a remote host");
        assert!(why.contains(ALLOW_INSECURE_ENV), "{why}");
        assert!(refused("http://c.example.com/").is_some());
        // The override.
        let url = Url::parse("ws://hub.example.com/ws").unwrap();
        assert!(token_transport_refusal(&url, true).is_none());
    }

    #[tokio::test]
    async fn a_missing_token_command_is_transient() {
        let source =
            CommandTokenSource::new(vec!["q2-no-such-token-command-xyz".to_string()]).unwrap();
        let err = source.fresh_bearer().await.unwrap_err();
        assert!(matches!(err, TransportError::Token(_)), "{err:?}");
    }

    #[tokio::test]
    async fn login_required_from_the_token_source_is_a_permanent_dial_failure() {
        let dialer = BearerDialer::new(
            Url::parse("ws://127.0.0.1:1/ws").unwrap(),
            Arc::new(CommandTokenSource::new(exit_cmd(LOGIN_REQUIRED_EXIT_CODE)).unwrap()),
        );
        match dialer.connect().await {
            Err(DialError::PermanentFailure(TransportError::LoginRequired(_))) => {}
            Err(err) => panic!("expected a LoginRequired permanent failure, got {err}"),
            Ok(_) => panic!("expected a failure, got a live transport"),
        }
    }

    /// A token source that records refusals.
    #[derive(Default)]
    struct CountingTokenSource {
        refusals: std::sync::atomic::AtomicUsize,
    }

    impl TokenSource for CountingTokenSource {
        fn fresh_bearer(&self) -> BearerFuture {
            Box::pin(async { Ok("tok".to_string()) })
        }
        fn note_unauthorized(&self) {
            self.refusals.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// A websocket server answering every handshake with HTTP 401 and an
    /// HTML body, as Connect does for an expired token.
    async fn refusing_server() -> Url {
        use tokio_tungstenite::tungstenite::handshake::server::{
            ErrorResponse, Request as ServerRequest, Response,
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let refuse = |_: &ServerRequest, _: Response| -> Result<Response, ErrorResponse> {
                    let mut refusal = ErrorResponse::new(Some("<html>no</html>".to_string()));
                    *refusal.status_mut() = StatusCode::UNAUTHORIZED;
                    Err(refusal)
                };
                let _ = tokio_tungstenite::accept_hdr_async(stream, refuse).await;
            }
        });
        Url::parse(&format!("ws://{addr}/ws")).unwrap()
    }

    #[tokio::test]
    async fn a_401_is_transient_and_reported_to_the_token_source() {
        let url = refusing_server().await;
        let source = Arc::new(CountingTokenSource::default());
        let dialer = BearerDialer::new(url, source.clone());
        match dialer.connect().await {
            Err(err @ DialError::TransientFailure(_)) => {
                assert!(is_unauthorized(&err), "{err}");
            }
            Err(err) => panic!("expected a transient failure, got permanent: {err}"),
            Ok(_) => panic!("expected a refusal, got a live transport"),
        }
        assert_eq!(source.refusals.load(Ordering::SeqCst), 1);
    }
}
