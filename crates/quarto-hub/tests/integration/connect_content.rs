//! Resolving a Quarto Hub project from Posit Connect content
//! (`q2 hub --connect <server> --content <guid>`).
//!
//! A fake Connect answers the two requests the way Connect and the
//! quartohub satellite do (connect-satellites `quartohub/quartohub/app.py`,
//! `POST /open-content`; Connect's `GET /__api__/v1/content/{guid}`).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use quarto_hub::connect::{ConnectProject, open_content, sync_url_for};
use quarto_hub::dialer::{BearerFuture, TokenSource, TransportError};
use tokio::net::TcpListener;
use url::Url;

const GUID: &str = "0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0";
const DOC: &str = "2xKqHg7Wn3Ub8mRtYp4Lc9VdJfE1";

/// How the fake answers `open-content`.
#[derive(Clone, Copy)]
enum Open {
    Redirect,
    SyncChoice,
    AccessDialog,
    NotAvailable,
}

#[derive(Clone)]
struct Fake {
    /// The caller's `app_role`, or None for Connect's 403 (no view
    /// permission), or "missing" for its 404.
    role: Option<&'static str>,
    open: Open,
    /// The token both routes accept.
    token: Arc<Mutex<String>>,
    /// The `content_guid` form fields `open-content` received.
    opened: Arc<Mutex<Vec<String>>>,
}

fn authorized(fake: &Fake, headers: &HeaderMap) -> bool {
    let expected = format!("Bearer {}", fake.token.lock().unwrap());
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == expected)
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        "<html><body>Unauthorized</body></html>",
    )
        .into_response()
}

async fn content(
    State(fake): State<Fake>,
    Path(guid): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !authorized(&fake, &headers) {
        return unauthorized();
    }
    match fake.role {
        _ if guid != GUID => (StatusCode::NOT_FOUND, r#"{"code":4}"#).into_response(),
        Some("missing") => (StatusCode::NOT_FOUND, r#"{"code":4}"#).into_response(),
        None => (StatusCode::FORBIDDEN, r#"{"code":14}"#).into_response(),
        Some(role) => axum::Json(serde_json::json!({
            "guid": GUID,
            "app_role": role,
            "title": "Demo",
        }))
        .into_response(),
    }
}

async fn open(State(fake): State<Fake>, headers: HeaderMap, body: String) -> Response {
    if !authorized(&fake, &headers) {
        return unauthorized();
    }
    let guid = url::form_urlencoded::parse(body.as_bytes())
        .find(|(k, _)| k == "content_guid")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    fake.opened.lock().unwrap().push(guid.clone());
    match fake.open {
        Open::Redirect => {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("server", "/__sat__/quartohub/sync/ws")
                .append_pair("file", "index.qmd")
                .append_pair("name", "Demo")
                .append_pair("content_guid", &guid)
                .finish();
            let link = format!("/__sat__/quartohub/editor/index.html#/share/{DOC}?{query}");
            ([
                ("hx-redirect", link),
                ("cache-control", "no-store".to_string()),
            ])
            .into_response()
        }
        Open::SyncChoice => (
            [("qh-partial", "1")],
            "<div class=\"dialog\"><h2>Connect has a newer version</h2>\
             <button name=\"action\" value=\"sync\">Use Connect's</button>\
             <button name=\"action\" value=\"keep\">Keep Quarto Hub's</button></div>",
        )
            .into_response(),
        Open::AccessDialog => (
            StatusCode::FORBIDDEN,
            [("qh-partial", "1")],
            "<div><h2>Request access</h2><p>You can only view this content.</p></div>",
        )
            .into_response(),
        Open::NotAvailable => (
            StatusCode::CONFLICT,
            [("qh-partial", "1")],
            "<div><h2>This content isn't available to open in Quarto Hub</h2>\
             <p>It is a Shiny app.</p></div>",
        )
            .into_response(),
    }
}

async fn serve(fake: Fake) -> Url {
    let app = Router::new()
        .route("/__api__/v1/content/{guid}", get(content))
        .route("/__sat__/quartohub/open-content", post(open))
        .with_state(fake);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Url::parse(&format!("http://{addr}/")).unwrap()
}

fn fake(role: Option<&'static str>, open: Open) -> Fake {
    Fake {
        role,
        open,
        token: Arc::new(Mutex::new("good".to_string())),
        opened: Arc::default(),
    }
}

/// Hands out `first` until refused, then `second`; refused twice, gives up.
struct Tokens {
    first: &'static str,
    second: &'static str,
    refused: AtomicUsize,
}

impl Tokens {
    fn fixed(token: &'static str) -> Self {
        Self {
            first: token,
            second: token,
            refused: AtomicUsize::new(0),
        }
    }
}

impl TokenSource for Tokens {
    fn fresh_bearer(&self) -> BearerFuture {
        let refused = self.refused.load(Ordering::SeqCst);
        let result = match refused {
            0 => Ok(self.first.to_string()),
            1 => Ok(self.second.to_string()),
            _ => Err(TransportError::LoginRequired("run `login`".to_string())),
        };
        Box::pin(async move { result })
    }

    fn note_unauthorized(&self) {
        self.refused.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn an_owner_gets_the_project_and_its_sync_url() {
    let fake = fake(Some("owner"), Open::Redirect);
    let opened = fake.opened.clone();
    let server = serve(fake).await;

    let got = open_content(&server, GUID, &Tokens::fixed("good"))
        .await
        .unwrap();
    let host = server.host_str().unwrap();
    let port = server.port().unwrap();
    assert_eq!(
        got,
        ConnectProject {
            sync_url: format!("ws://{host}:{port}/__sat__/quartohub/sync/ws"),
            index_doc_id: DOC.to_string(),
        }
    );
    // The open-content call is what grants a non-owner the project.
    assert_eq!(*opened.lock().unwrap(), vec![GUID.to_string()]);
}

#[tokio::test]
async fn a_collaborator_may_sync() {
    let server = serve(fake(Some("editor"), Open::Redirect)).await;
    let got = open_content(&server, GUID, &Tokens::fixed("good")).await;
    assert!(got.is_ok(), "{got:?}");
}

#[tokio::test]
async fn an_expired_token_is_refreshed_once() {
    let server = serve(fake(Some("owner"), Open::Redirect)).await;
    let tokens = Tokens {
        first: "expired",
        second: "good",
        refused: AtomicUsize::new(0),
    };
    let got = open_content(&server, GUID, &tokens).await.unwrap();
    assert_eq!(got.index_doc_id, DOC);
    assert_eq!(tokens.refused.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_refused_refresh_says_to_sign_in_again() {
    let server = serve(fake(Some("owner"), Open::Redirect)).await;
    let err = open_content(&server, GUID, &Tokens::fixed("bad"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("run `login`"), "{err}");
}

#[tokio::test]
async fn a_reviewer_is_refused_because_their_edits_would_reach_the_project() {
    let fake = fake(Some("reviewer"), Open::Redirect);
    let opened = fake.opened.clone();
    let server = serve(fake).await;
    let err = open_content(&server, GUID, &Tokens::fixed("good"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("Collaborator"), "{err}");
    assert!(
        opened.lock().unwrap().is_empty(),
        "no grant for a refused caller"
    );
}

#[tokio::test]
async fn content_not_shared_with_the_caller_is_refused() {
    let server = serve(fake(None, Open::Redirect)).await;
    let err = open_content(&server, GUID, &Tokens::fixed("good"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("access"), "{err}");
}

#[tokio::test]
async fn missing_content_is_refused() {
    let server = serve(fake(Some("missing"), Open::Redirect)).await;
    let err = open_content(&server, GUID, &Tokens::fixed("good"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("no content"), "{err}");
}

#[tokio::test]
async fn the_owners_sync_choice_sends_them_to_the_browser() {
    let server = serve(fake(Some("owner"), Open::SyncChoice)).await;
    let err = open_content(&server, GUID, &Tokens::fixed("good"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("newer version"), "{err}");
    assert!(err.contains("browser"), "{err}");
}

#[tokio::test]
async fn the_access_dialog_is_a_no_access_error() {
    let server = serve(fake(Some("owner"), Open::AccessDialog)).await;
    let err = open_content(&server, GUID, &Tokens::fixed("good"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("access"), "{err}");
}

#[tokio::test]
async fn other_refusals_carry_the_satellites_message() {
    let server = serve(fake(Some("owner"), Open::NotAvailable)).await;
    let err = open_content(&server, GUID, &Tokens::fixed("good"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("Shiny app"), "{err}");
    assert!(!err.contains("<h2>"), "markup should be stripped: {err}");
}

#[test]
fn the_sync_url_follows_the_server_scheme_and_path() {
    let https = Url::parse("https://connect.example.com").unwrap();
    assert_eq!(
        sync_url_for(&https).unwrap(),
        "wss://connect.example.com/__sat__/quartohub/sync/ws"
    );
    let prefixed = Url::parse("http://example.com/rsc/").unwrap();
    assert_eq!(
        sync_url_for(&prefixed).unwrap(),
        "ws://example.com/rsc/__sat__/quartohub/sync/ws"
    );
}
