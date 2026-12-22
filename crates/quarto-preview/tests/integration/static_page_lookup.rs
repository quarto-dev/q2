//! `GET /__q2-preview/page` (bd-0eu69rf6; plan
//! `claude-notes/plans/2026-12-15-resolve-preview-page.md`): the static
//! server's page lookup, driven in-process with a fake session loop on the
//! other end of the [`PageLookup`] channel.
//!
//! The route only translates: it validates the query, hands the session a
//! [`PageRequest`], and turns the [`PageAnswer`] into a status code and a
//! JSON body. What the answer *is* (rendered, not rendered, render on
//! request) is the session loop's business, tested in
//! `crates/quarto/src/commands/preview_static.rs` and end to end in
//! `crates/quarto/tests/integration/preview_static_e2e.rs`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use quarto_preview::static_mode::{
    PAGE_PATH, PageAnswer, PageLookup, PageRequest, PageStatus, ReloadHub, StaticServerConfig,
    build_router,
};
use tokio::sync::mpsc;
use tower::ServiceExt;

/// A router whose page lookups land on the returned receiver.
fn router(wait_limit: Duration) -> (Router, mpsc::Receiver<PageRequest>) {
    let temp = std::env::temp_dir();
    let (tx, rx) = mpsc::channel(8);
    let mut lookup = PageLookup::new(tx);
    lookup.wait_limit = wait_limit;
    let app = build_router(
        StaticServerConfig {
            root: temp,
            default_file: None,
            page_requests: None,
            pdfjs: None,
            page_lookup: Some(lookup),
            search_gate: None,
            site_gate: None,
        },
        ReloadHub::new(),
    );
    (app, rx)
}

/// Answer every request with `answer`, and hand back what was asked.
fn answer_with(
    mut rx: mpsc::Receiver<PageRequest>,
    answer: PageAnswer,
) -> tokio::task::JoinHandle<Vec<(PathBuf, bool)>> {
    tokio::spawn(async move {
        let mut seen = Vec::new();
        while let Some(req) = rx.recv().await {
            seen.push((req.path.clone(), req.wait));
            let _ = req.reply.send(answer.clone());
        }
        seen
    })
}

/// An absolute path on every platform, with a space in it.
fn source_path() -> PathBuf {
    std::env::temp_dir().join("my notes").join("plan.md")
}

fn query(path: &Path) -> String {
    utf8_percent_encode(&path.to_string_lossy(), NON_ALPHANUMERIC).to_string()
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let cache = response
        .headers()
        .get("cache-control")
        .map(|v| v.to_str().unwrap().to_string())
        .unwrap_or_default();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, cache, json)
}

fn rendered(path: &str) -> PageAnswer {
    PageAnswer {
        status: PageStatus::Rendered,
        path: Some(path.to_string()),
    }
}

fn status_only(status: PageStatus) -> PageAnswer {
    PageAnswer { status, path: None }
}

#[tokio::test]
async fn a_rendered_page_is_200_with_its_url_path() {
    let (app, rx) = router(Duration::from_secs(5));
    let session = answer_with(rx, rendered("/my%20notes/plan.html"));
    let source = source_path();

    let (status, cache, json) = get(&app, &format!("{PAGE_PATH}?path={}", query(&source))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cache, "no-store, max-age=0");
    assert_eq!(
        json,
        serde_json::json!({ "status": "rendered", "path": "/my%20notes/plan.html" })
    );

    drop(app);
    // The session got the decoded path, and `wait` defaults to false.
    assert_eq!(session.await.unwrap(), [(source, false)]);
}

#[tokio::test]
async fn wait_is_passed_to_the_session() {
    let (app, rx) = router(Duration::from_secs(5));
    let session = answer_with(rx, rendered("/plan.html"));
    let source = source_path();
    for flag in ["true", "1", "false", "0"] {
        let (status, _, _) = get(
            &app,
            &format!("{PAGE_PATH}?path={}&wait={flag}", query(&source)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "wait={flag}");
    }
    drop(app);
    let waits: Vec<bool> = session.await.unwrap().into_iter().map(|(_, w)| w).collect();
    assert_eq!(waits, [true, true, false, false]);
}

#[tokio::test]
async fn answers_without_a_page_map_to_their_status_codes() {
    for (answer, code, name) in [
        (PageStatus::NoPage, StatusCode::NOT_FOUND, "no-page"),
        (
            PageStatus::NotAnInput,
            StatusCode::NOT_FOUND,
            "not-an-input",
        ),
        (
            PageStatus::RenderFailed,
            StatusCode::UNPROCESSABLE_ENTITY,
            "render-failed",
        ),
    ] {
        let (app, rx) = router(Duration::from_secs(5));
        let _session = answer_with(rx, status_only(answer));
        let (status, _, json) =
            get(&app, &format!("{PAGE_PATH}?path={}", query(&source_path()))).await;
        assert_eq!(status, code, "{name}");
        assert_eq!(json, serde_json::json!({ "status": name, "path": null }));
    }
}

#[tokio::test]
async fn a_missing_or_relative_path_or_a_bad_wait_is_400_and_never_reaches_the_session() {
    let (app, rx) = router(Duration::from_secs(5));
    let session = answer_with(rx, rendered("/x.html"));
    for uri in [
        PAGE_PATH.to_string(),
        format!("{PAGE_PATH}?path="),
        format!("{PAGE_PATH}?path=plans%2Fa.md"),
        format!("{PAGE_PATH}?path={}&wait=soon", query(&source_path())),
    ] {
        let (status, _, _) = get(&app, &uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
    }
    drop(app);
    assert!(session.await.unwrap().is_empty());
}

#[tokio::test]
async fn a_session_that_does_not_answer_in_time_is_504() {
    let (app, mut rx) = router(Duration::from_millis(200));
    // Hold every request (and its reply sender) without answering.
    let holder = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Some(req) = rx.recv().await {
            held.push(req);
        }
        held.len()
    });
    let (status, _, json) = get(
        &app,
        &format!("{PAGE_PATH}?path={}&wait=true", query(&source_path())),
    )
    .await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(json["status"], "timeout");
    drop(app);
    assert_eq!(holder.await.unwrap(), 1);
}

#[tokio::test]
async fn a_session_that_drops_the_request_is_503() {
    let (app, mut rx) = router(Duration::from_secs(5));
    let _session = tokio::spawn(async move {
        while let Some(req) = rx.recv().await {
            drop(req);
        }
    });
    let (status, _, json) = get(&app, &format!("{PAGE_PATH}?path={}", query(&source_path()))).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(json["status"], "session-stopped");
}

#[tokio::test]
async fn without_a_lookup_the_route_is_a_plain_404() {
    let app = build_router(
        StaticServerConfig {
            root: std::env::temp_dir(),
            default_file: None,
            page_requests: None,
            pdfjs: None,
            page_lookup: None,
            search_gate: None,
            site_gate: None,
        },
        ReloadHub::new(),
    );
    let (status, _, _) = get(&app, &format!("{PAGE_PATH}?path={}", query(&source_path()))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
