//! The static-file router for `q2 preview --static` (bd-sl79jjiq, plan
//! § Static server): serves a rendered output directory the way
//! Quarto 1's preview server does, with the reload client spliced into
//! every HTML page and the SSE endpoint mounted under a reserved
//! prefix.
//!
//! Behaviour (each line has a test in
//! `tests/integration/static_mode.rs`):
//! - `/` serves `index.html`; without one, redirects to the configured
//!   default file; without either, lists the rendered HTML pages.
//! - A directory URL without a trailing slash 301s to add it, then
//!   serves the directory's `index.html`.
//! - Unknown paths get the site's own `404.html` (client injected) or
//!   a plain 404.
//! - Any `..` segment, decoded or not, is refused with a 404. No
//!   canonicalization: symlinks inside the output tree are followed
//!   like any static server would, and the server is loopback-bound.
//! - Every response is `Cache-Control: no-store, max-age=0`.
//! - Files under `site_libs/quarto-search/` (the website search bundle)
//!   also carry `Access-Control-Allow-Origin: *`, so a federated parent
//!   site previewed on another port can merge this site's index.
//! - Content types come from the extension (`mime_guess`).
//! - `text/html` bodies get the client before the last `</body>`
//!   (appended if there is none) — unless the request is a `fetch()`
//!   (`sec-fetch-mode: cors`), whose caller wants the raw bytes.
//! - HEAD gets the GET headers, including the injected length, and no
//!   body. Other methods are 405.
//! - A browser navigation to a `.pdf` is redirected to the bundled
//!   pdf.js viewer under [`PDFJS_PREFIX`] (when the server has a
//!   pdf.js tree); the PDF's bytes stay at their own path, which is
//!   what the viewer fetches.
//! - Every URL the server emits (redirects, listing links, the client's
//!   `data-q2-root`) is relative to the request URL, so the preview
//!   works behind a proxy that serves it under a stripped path prefix
//!   (`/p/<token>/`, `/user/<name>/proxy/<port>/`).
//! - Every HTML or PDF page actually *viewed* (a 200 GET that is not a CORS
//!   fetch) is reported on `StaticServerConfig::page_requests`, which
//!   is how lazy code execution learns what the user is looking at
//!   (plan Phase 3b).
//! - `GET /__q2-preview/page?path=<source>[&wait=true]` maps a source
//!   file to its page by asking the session ([`super::page_lookup`];
//!   bd-0eu69rf6). Mounted only when the config carries a
//!   [`PageLookup`]. Tests: `tests/integration/static_page_lookup.rs`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::sse::{KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::{BroadcastStream, WatchStream};

use super::page_lookup::{LookupError, PAGE_PATH, PageLookup, PageStatus};
use super::reload::ReloadHub;
use super::site_gate::{Closed, Site, SiteGate};
use crate::PdfjsTree;

/// Path of the server-sent-events endpoint. The `/__q2-preview/`
/// prefix is reserved: a file at that path in the output directory is
/// shadowed.
pub const EVENTS_PATH: &str = "/__q2-preview/events";

/// Where the bundled pdf.js tree is served (`/__q2-preview/pdfjs/web/viewer.html`, ...). Under
/// the reserved prefix so it cannot collide with user output.
pub const PDFJS_PREFIX: &str = "/__q2-preview/pdfjs/";

/// The viewer page, as a URL path.
pub const VIEWER_PATH: &str = "/__q2-preview/pdfjs/web/viewer.html";

/// The reload client as an external script: the viewer page's CSP (`script-src 'self'`) blocks
/// the inline copy every other page gets.
pub const CLIENT_PATH: &str = "/__q2-preview/client.js";

/// Where a session opens the browser when it starts serving before its
/// first render is done: answered, once the render has said which file
/// the requested page became, with a redirect to it.
pub const OPEN_PATH: &str = "/__q2-preview/open";

/// The injected browser script. Embedded inline in a `<script>` tag,
/// so it must never contain the closing tag (pinned by a test).
const CLIENT_JS: &str = include_str!("client.js");

/// The pdf.js tree only changes with the binary, so it may be cached (unlike the output files).
const PDFJS_CACHE: HeaderValue = HeaderValue::from_static("public, max-age=3600");

pub(super) const NO_STORE: HeaderValue = HeaderValue::from_static("no-store, max-age=0");
const HTML_UTF8: HeaderValue = HeaderValue::from_static("text/html; charset=utf-8");
const CORS_ANY: HeaderValue = HeaderValue::from_static("*");

/// Characters to percent-encode when a filename becomes a URL path
/// segment: controls, space, and the delimiters that would change the
/// URL's meaning. Dots and most punctuation stay readable.
const PATH_SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b']')
    .add(b'`')
    .add(b'{')
    .add(b'}');

/// Characters to percent-encode in a query-string value (a whole path, so `/` stays).
const QUERY_VALUE: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'&')
    .add(b'+')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}');

/// What to serve.
#[derive(Clone)]
pub struct StaticServerConfig {
    /// The rendered output directory (`RenderReport::output_dir`).
    pub root: PathBuf,
    /// Where `/` goes when there is no `index.html`: the output of the
    /// initial page (project mode) or of the document (single-file
    /// mode), relative to `root` with forward slashes.
    pub default_file: Option<String>,
    /// Receives the absolute path of every HTML file served as a page
    /// view. `None` when nobody needs to know. Sends never block: a
    /// full channel drops the report (the next view sends again).
    pub page_requests: Option<tokio::sync::mpsc::Sender<PathBuf>>,
    /// The pdf.js tree to serve under [`PDFJS_PREFIX`]; `None` serves raw PDFs as before.
    pub pdfjs: Option<PdfjsTree>,
    /// Where [`PAGE_PATH`] lookups go; `None` leaves the route unmounted.
    pub page_lookup: Option<PageLookup>,
    /// Holds back the website search index while the session is building
    /// or writing it; `None` serves whatever is on disk.
    pub search_gate: Option<SearchGate>,
    /// For a server started before the render that decides what it
    /// serves: `root` and `default_file` above are then ignored, and
    /// requests wait until the gate supplies them. `None` serves `root`
    /// from the first request.
    pub site_gate: Option<SiteGate>,
}

/// Whether the website search index can be served right now
/// (bd-static-first-page-rgtdljr8).
///
/// The static preview serves pages before the index is built, and
/// replaces the index on disk file by file. The output directory stays a
/// plain rendered site, with nothing in it to mark the index as missing
/// or half-written, so the session keeps that knowledge here and the
/// server answers index requests with [`SEARCH_BUILDING`] instead of a
/// 404 or a mix of old and new chunks. `resources/search/quarto-search.js`
/// recognizes the answer and tells the reader the index is being built.
///
/// Available until told otherwise, and inert until
/// [`Self::set_index_dir`] says where the index lives.
#[derive(Debug, Clone, Default)]
pub struct SearchGate(Arc<std::sync::RwLock<SearchGateState>>);

#[derive(Debug, Default)]
struct SearchGateState {
    /// URL path of `<lib_dir>/quarto-search` under the server root, no
    /// leading or trailing slash.
    index_dir: Option<String>,
    unavailable: bool,
}

/// Value of the `X-Quarto-Preview` header on a held-back index request.
pub const SEARCH_BUILDING: &str = "search-building";

/// `Retry-After` on a held-back index request, in seconds. A guess, not
/// a promise: the build takes from well under a second to several.
const SEARCH_RETRY_AFTER_SECS: &str = "2";

impl SearchGate {
    /// Where the index lives, relative to the server root, with forward
    /// slashes (`site_libs/quarto-search`).
    pub fn set_index_dir(&self, rel: &str) {
        self.0.write().unwrap_or_else(|e| e.into_inner()).index_dir =
            Some(rel.trim_matches('/').to_string());
    }

    pub fn set_available(&self, available: bool) {
        self.0
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .unavailable = !available;
    }

    pub fn is_available(&self) -> bool {
        !self.0.read().unwrap_or_else(|e| e.into_inner()).unavailable
    }

    /// Whether a request for these decoded path segments is held back:
    /// the manifest and everything under the bundle directory. The
    /// search UI scripts in the same directory are page dependencies and
    /// are never held back.
    fn holds_back(&self, segments: &[String]) -> bool {
        let state = self.0.read().unwrap_or_else(|e| e.into_inner());
        if !state.unavailable {
            return false;
        }
        let Some(index_dir) = &state.index_dir else {
            return false;
        };
        let dir: Vec<&str> = index_dir.split('/').collect();
        if segments.len() <= dir.len() || !segments.iter().zip(&dir).all(|(s, d)| s == d) {
            return false;
        }
        let rest = &segments[dir.len()..];
        (rest.len() == 1 && rest[0] == "manifest.json") || rest[0] == "pagefind"
    }
}

fn search_building_response(is_head: bool) -> Response {
    let mut response = bytes_response(
        b"The search index is being built.\n".to_vec(),
        StatusCode::SERVICE_UNAVAILABLE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
        is_head,
    );
    let headers = response.headers_mut();
    headers.insert(
        header::RETRY_AFTER,
        HeaderValue::from_static(SEARCH_RETRY_AFTER_SECS),
    );
    headers.insert(
        "x-quarto-preview",
        HeaderValue::from_static(SEARCH_BUILDING),
    );
    // Like the index itself (see `is_search_asset`): a federated parent
    // on another origin must be able to read this answer.
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, CORS_ANY);
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("x-quarto-preview, retry-after"),
    );
    response
}

#[derive(Clone)]
struct StaticState {
    gate: SiteGate,
    /// The site of the request being answered: filled in from `gate`
    /// per request (see `serve_path`), so that one request sees one
    /// root however the gate moves meanwhile.
    root: Arc<Path>,
    default_file: Option<Arc<str>>,
    hub: ReloadHub,
    page_requests: Option<tokio::sync::mpsc::Sender<PathBuf>>,
    pdfjs: Option<PdfjsTree>,
    search_gate: Option<SearchGate>,
}

impl StaticState {
    /// Report a page view: an HTML file about to be served with 200 to
    /// a navigation (not HEAD, not a `fetch()`).
    fn note_page_view(&self, path: &Path, is_head: bool, is_cors_fetch: bool) {
        if is_head || is_cors_fetch {
            return;
        }
        if !is_page_extension(path) {
            return;
        }
        if let Some(tx) = &self.page_requests {
            let _ = tx.try_send(path.to_path_buf());
        }
    }
}

/// Extensions whose views count as page views: HTML, and PDF (shown through the viewer).
fn is_page_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("pdf"))
}

fn is_pdf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Build the router: the SSE endpoint, the client script, and a fallback that serves
/// `config.root` (and the pdf.js tree under [`PDFJS_PREFIX`]).
pub fn build_router(config: StaticServerConfig, hub: ReloadHub) -> Router {
    let gate = config
        .site_gate
        .unwrap_or_else(|| SiteGate::open(config.root.clone(), config.default_file.clone()));
    let state = StaticState {
        gate,
        root: Arc::from(config.root),
        default_file: config.default_file.map(Into::into),
        hub,
        page_requests: config.page_requests,
        search_gate: config.search_gate,
        pdfjs: config.pdfjs,
    };
    let mut router = Router::new()
        .route(EVENTS_PATH, get(events))
        .route(CLIENT_PATH, get(client_script))
        .route(OPEN_PATH, get(open_requested_page));
    if let Some(lookup) = config.page_lookup {
        router = router.route(
            PAGE_PATH,
            get(move |query| page_lookup(lookup.clone(), query)),
        );
    }
    router.fallback(serve_path).with_state(state)
}

/// The query of [`PAGE_PATH`]. Both fields are optional here so that a
/// missing one is our 400 with a message, not the extractor's.
#[derive(serde::Deserialize)]
struct PageQuery {
    path: Option<String>,
    wait: Option<String>,
}

/// `GET /__q2-preview/page?path=<absolute source path>[&wait=true]`:
/// 200 with the page's URL path, 404 when the session has no page for it
/// (`no-page`, `not-an-input`), 422 when the render it asked for failed,
/// 400 for a missing or relative `path` or an unknown `wait`, 503 when
/// the session stopped, 504 when the answer took longer than the wait
/// limit. The body is always JSON with a `status`.
async fn page_lookup(
    lookup: PageLookup,
    axum::extract::Query(query): axum::extract::Query<PageQuery>,
) -> Response {
    let Some(path) = query.path.filter(|p| !p.is_empty()).map(PathBuf::from) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            serde_json::json!({ "status": "bad-request", "error": "missing `path`" }),
        );
    };
    if !path.is_absolute() {
        return json_response(
            StatusCode::BAD_REQUEST,
            serde_json::json!({ "status": "bad-request", "error": "`path` must be absolute" }),
        );
    }
    let wait = match query.wait.as_deref() {
        None | Some("false" | "0") => false,
        Some("true" | "1") => true,
        Some(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                serde_json::json!({
                    "status": "bad-request",
                    "error": "`wait` must be true, false, 1 or 0",
                }),
            );
        }
    };
    match lookup.ask(path, wait).await {
        Ok(answer) => {
            let code = match answer.status {
                PageStatus::Rendered => StatusCode::OK,
                PageStatus::NoPage | PageStatus::NotAnInput => StatusCode::NOT_FOUND,
                PageStatus::RenderFailed => StatusCode::UNPROCESSABLE_ENTITY,
            };
            json_response(code, serde_json::to_value(&answer).unwrap_or_default())
        }
        Err(LookupError::SessionStopped) => json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            serde_json::json!({ "status": "session-stopped" }),
        ),
        Err(LookupError::Timeout) => json_response(
            StatusCode::GATEWAY_TIMEOUT,
            serde_json::json!({ "status": "timeout" }),
        ),
    }
}

fn json_response(status: StatusCode, body: serde_json::Value) -> Response {
    let mut response = (status, body.to_string()).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::CACHE_CONTROL, NO_STORE);
    response
}

/// `GET /__q2-preview/events`: one SSE stream per open page. A lagged
/// subscriber (more than the channel capacity behind) skips what it
/// missed; the next event it does see is still a reload.
async fn events(State(state): State<StaticState>) -> impl IntoResponse {
    // The event stream and the hub's closing flag are merged so the
    // stream ends the moment `ReloadHub::shutdown` runs, even with no
    // event in flight.
    enum Item {
        Event(Result<super::reload::ReloadEvent, BroadcastStreamRecvError>),
        Closing(bool),
    }
    let events = BroadcastStream::new(state.hub.subscribe()).map(Item::Event);
    let closing: WatchStream<bool> = state.hub.closing_stream();
    let stream = events
        .merge(closing.map(Item::Closing))
        .take_while(|item| !matches!(item, Item::Closing(true)))
        .filter_map(|item| match item {
            Item::Event(Ok(event)) => Some(Ok::<_, std::convert::Infallible>(event.to_sse())),
            // A lagged subscriber skips what it missed; the next event
            // it does see is still a reload.
            Item::Event(Err(_)) | Item::Closing(_) => None,
        });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// `GET /__q2-preview/client.js`: the reload client as a file, for pages whose CSP forbids the
/// inline copy (the pdf.js viewer).
async fn client_script() -> Response {
    bytes_response(
        CLIENT_JS.as_bytes().to_vec(),
        StatusCode::OK,
        HeaderValue::from_static("application/javascript"),
        false,
    )
}

/// Serve `router` on `listener` until `shutdown` resolves, then finish
/// gracefully. Callers must also call [`ReloadHub::shutdown`] so the
/// open SSE streams end; otherwise the graceful drain waits on them.
pub async fn serve(
    router: Router,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await
}

/// The answer when the session ends with nothing to serve: not a 404,
/// which would say the page does not exist. A session whose first
/// render could not run says why.
fn closed_response(closed: &Closed, is_head: bool) -> Response {
    match &closed.0 {
        Some(reason) => html_response(
            render_start_failure(reason).into_bytes(),
            StatusCode::SERVICE_UNAVAILABLE,
            is_head,
        ),
        None => bytes_response(
            b"The preview is shutting down.\n".to_vec(),
            StatusCode::SERVICE_UNAVAILABLE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
            is_head,
        ),
    }
}

/// [`OPEN_PATH`]: where the browser is opened before the first render
/// has said which file the requested page became. Waits for that, then
/// redirects there (or to the site root when no page was requested).
async fn open_requested_page(State(state): State<StaticState>) -> Response {
    let site = match state.gate.site().await {
        Ok(site) => site,
        Err(closed) => return closed_response(&closed, false),
    };
    let location = match &site.requested_page {
        Some(file) => format!("/{}", encode_path(file)),
        None => "/".to_string(),
    };
    redirect(StatusCode::FOUND, &relative_url(OPEN_PATH, &location))
}

async fn serve_path(State(state): State<StaticState>, req: Request) -> Response {
    let is_head = match *req.method() {
        Method::GET => false,
        Method::HEAD => true,
        _ => return StatusCode::METHOD_NOT_ALLOWED.into_response(),
    };
    let raw_path = req.uri().path().to_string();
    let headers = req.headers().clone();

    // Nothing to serve until the first render reports (see `SiteGate`).
    let site = match state.gate.site().await {
        Ok(site) => site,
        Err(closed) => return closed_response(&closed, is_head),
    };
    let response = serve_from(&state, &site, is_head, &raw_path, &headers).await;
    if response.status() != StatusCode::NOT_FOUND || !state.gate.is_settling() {
        return response;
    }
    // Not there, and the rest of the project is still rendering: the
    // file may be on its way. Wait for that render and look once more.
    state.gate.wait_settled().await;
    match state.gate.site().await {
        Ok(site) => serve_from(&state, &site, is_head, &raw_path, &headers).await,
        // The session ended while this request waited; what it found
        // before is still the truth.
        Err(_) => response,
    }
}

/// Answer one request from `site`.
async fn serve_from(
    state: &StaticState,
    site: &Site,
    is_head: bool,
    raw_path: &str,
    headers: &axum::http::HeaderMap,
) -> Response {
    let state = StaticState {
        root: site.root.clone(),
        default_file: site.default_file.clone(),
        ..state.clone()
    };
    let raw_path = raw_path.to_string();
    let is_cors_fetch = headers
        .get("sec-fetch-mode")
        .is_some_and(|v| v.as_bytes() == b"cors");

    let Some(segments) = decode_segments(&raw_path) else {
        return not_found(&state, &raw_path, is_head).await;
    };
    if raw_path.starts_with(PDFJS_PREFIX)
        && let Some(tree) = &state.pdfjs
    {
        return serve_pdfjs(tree, &segments, is_head);
    }
    if segments.is_empty() {
        return serve_root(&state, &raw_path, is_head).await;
    }
    if state
        .search_gate
        .as_ref()
        .is_some_and(|gate| gate.holds_back(&segments))
    {
        return search_building_response(is_head);
    }
    let is_navigation = is_document_navigation(headers);
    let full = segments
        .iter()
        .fold(state.root.to_path_buf(), |p, s| p.join(s));

    match tokio::fs::metadata(&full).await {
        Ok(meta) if meta.is_dir() => {
            if !raw_path.ends_with('/') {
                return redirect(
                    StatusCode::MOVED_PERMANENTLY,
                    &relative_url(&raw_path, &format!("{raw_path}/")),
                );
            }
            let index = full.join("index.html");
            match tokio::fs::read(&index).await {
                Ok(bytes) => {
                    state.note_page_view(&index, is_head, is_cors_fetch);
                    file_response(
                        &index,
                        bytes,
                        StatusCode::OK,
                        is_cors_fetch,
                        is_head,
                        &raw_path,
                    )
                }
                Err(_) => not_found(&state, &raw_path, is_head).await,
            }
        }
        Ok(meta) if meta.is_file() => match tokio::fs::read(&full).await {
            Ok(bytes) => {
                state.note_page_view(&full, is_head, is_cors_fetch);
                if is_navigation && is_pdf(&full) && state.pdfjs.is_some() {
                    return redirect(StatusCode::FOUND, &viewer_url(&raw_path, &raw_path));
                }
                file_response(
                    &full,
                    bytes,
                    StatusCode::OK,
                    is_cors_fetch,
                    is_head,
                    &raw_path,
                )
            }
            Err(_) => not_found(&state, &raw_path, is_head).await,
        },
        _ => not_found(&state, &raw_path, is_head).await,
    }
}

/// A browser navigating to the URL (address bar, link, redirect), not the viewer's own `fetch()`
/// of the PDF (`mode=cors`) or an `<iframe>`.
fn is_document_navigation(headers: &axum::http::HeaderMap) -> bool {
    let is = |name: &str, want: &[u8]| headers.get(name).is_some_and(|v| v.as_bytes() == want);
    is("sec-fetch-mode", b"navigate") && is("sec-fetch-dest", b"document")
}

/// The viewer URL for a PDF at the percent-encoded root-relative path `pdf_path`, relative to
/// the request path `from`. `file` is relative to the viewer page, which is what pdf.js resolves
/// it against. No hash parameter: any `#view=`/`#pagemode=` makes pdf.js forget the page and
/// zoom on reload.
fn viewer_url(from: &str, pdf_path: &str) -> String {
    let file = utf8_percent_encode(&relative_url(VIEWER_PATH, pdf_path), QUERY_VALUE).to_string();
    format!("{}?file={file}", relative_url(from, VIEWER_PATH))
}

/// The way back to the site root from the page at request path `from`: `./` at the top level,
/// else one `../` per directory. Counts the raw path's slashes, as the browser does when it
/// resolves a relative URL against it.
fn root_prefix(from: &str) -> String {
    match from.matches('/').count().saturating_sub(1) {
        0 => "./".to_string(),
        depth => "../".repeat(depth),
    }
}

/// The root-relative URL `to` (`/a/b.html`), relative to the request path `from`. The server
/// never sees a path-stripping proxy's prefix, so every URL it emits must be relative for the
/// browser to keep it under that prefix.
fn relative_url(from: &str, to: &str) -> String {
    format!("{}{}", root_prefix(from), to.trim_start_matches('/'))
}

/// `/__q2-preview/pdfjs/...`: a file of the bundled pdf.js tree, with the reload client added
/// to the viewer page. Misses are 404 (or the en-US locale alias), never the site's 404 page.
fn serve_pdfjs(tree: &PdfjsTree, segments: &[String], is_head: bool) -> Response {
    // `segments` begins with `__q2-preview`, `pdfjs`.
    let rel = segments[1..].join("/");
    let Some(served) = crate::resolve_pdfjs_rel(&rel, |r| tree(r).is_some()) else {
        return plain_not_found(is_head);
    };
    let Some(mut bytes) = tree(&served) else {
        return plain_not_found(is_head);
    };
    let content_type = HeaderValue::from_static(spa_manifest::content_type_for(&served));
    if served == "pdfjs/web/viewer.html" {
        bytes = inject_client_script_tag(bytes);
    }
    let mut response = bytes_response(bytes, StatusCode::OK, content_type, is_head);
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, PDFJS_CACHE);
    response
}

/// Percent-decode a request path into its non-empty segments, or
/// `None` when it must be refused: undecodable, a `..` segment (any
/// spelling, since decoding happened first), a backslash (a separator
/// on Windows), or a NUL.
pub(super) fn decode_segments(raw_path: &str) -> Option<Vec<String>> {
    let decoded = percent_decode_str(raw_path).decode_utf8().ok()?;
    let mut segments = Vec::new();
    for segment in decoded.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." || segment.contains('\\') || segment.contains('\0') {
            return None;
        }
        segments.push(segment.to_string());
    }
    Some(segments)
}

/// `/`: `index.html`, else a redirect to the default file, else a
/// listing of the rendered pages.
async fn serve_root(state: &StaticState, raw_path: &str, is_head: bool) -> Response {
    let index = state.root.join("index.html");
    if let Ok(bytes) = tokio::fs::read(&index).await {
        state.note_page_view(&index, is_head, false);
        return file_response(&index, bytes, StatusCode::OK, false, is_head, raw_path);
    }
    if let Some(default_file) = &state.default_file
        && tokio::fs::metadata(state.root.join(default_file.as_ref()))
            .await
            .is_ok_and(|m| m.is_file())
    {
        let location = format!("/{}", encode_path(default_file));
        if state.pdfjs.is_some() && is_pdf(Path::new(default_file.as_ref())) {
            // A PDF-only output: straight to the viewer, counting the view (lazy execution).
            state.note_page_view(&state.root.join(default_file.as_ref()), is_head, false);
            return redirect(StatusCode::FOUND, &viewer_url(raw_path, &location));
        }
        return redirect(StatusCode::FOUND, &relative_url(raw_path, &location));
    }
    if let Some(text) = state.hub.failure() {
        let html = render_failure(&text);
        return html_response(
            inject_client(html.into_bytes(), raw_path),
            StatusCode::OK,
            is_head,
        );
    }
    let pages = list_html_pages(&state.root);
    let html = render_listing(&pages, raw_path);
    html_response(
        inject_client(html.into_bytes(), raw_path),
        StatusCode::OK,
        is_head,
    )
}

/// Every `.html` under `root` except `404.html`, as `/`-separated
/// paths relative to `root`, sorted. Generated and hidden directories
/// are skipped; the walk stops after a generous cap so a huge site
/// still answers promptly.
fn list_html_pages(root: &Path) -> Vec<String> {
    const CAP: usize = 5000;
    let mut pages = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if pages.len() >= CAP {
                break;
            }
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if path.is_dir() {
                if name.starts_with('.') || name == "site_libs" || name.ends_with("_files") {
                    continue;
                }
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "html")
                && name != "404.html"
                && let Ok(rel) = path.strip_prefix(root)
            {
                pages.push(
                    rel.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    pages.sort();
    pages
}

/// The page shown at `/` when the last render wrote nothing: its
/// diagnostics, as plain text. The client script is injected, so the page
/// reloads itself once a render succeeds.
fn render_failure(text: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
         <title>q2 preview: render failed</title></head>\n<body>\n\
         <h1>The render failed</h1>\n<p>Nothing was rendered. Fix the \
         errors below; this page reloads when a render succeeds.</p>\n\
         <pre>{}</pre>\n</body>\n</html>\n",
        escape_html(text)
    )
}

/// The page of a session that ended without serving anything. It has
/// no reload client: there is no session left to hear from.
fn render_start_failure(text: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
         <title>q2 preview: could not start</title></head>\n<body>\n\
         <h1>The preview could not start</h1>\n<p>The render stopped with \
         the error below, and the preview has ended. Fix it and start \
         the preview again.</p>\n<pre>{}</pre>\n</body>\n</html>\n",
        escape_html(text)
    )
}

fn render_listing(pages: &[String], raw_path: &str) -> String {
    let mut html = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
         <title>q2 preview</title></head>\n<body>\n\
         <h1>Rendered pages</h1>\n<p>This site has no <code>index.html</code>; \
         pick a page.</p>\n<ul>\n",
    );
    for page in pages {
        let href = relative_url(raw_path, &encode_path(page));
        html.push_str(&format!(
            "<li><a href=\"{}\">{}</a></li>\n",
            escape_html(&href),
            escape_html(page)
        ));
    }
    html.push_str("</ul>\n</body>\n</html>\n");
    html
}

/// Percent-encode a `/`-separated relative path segment by segment.
pub fn encode_path(rel: &str) -> String {
    rel.split('/')
        .map(|s| utf8_percent_encode(s, PATH_SEGMENT).to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// The site's `404.html` with the client injected (so a page opened
/// before it rendered goes live once it exists), else a plain 404.
async fn not_found(state: &StaticState, raw_path: &str, is_head: bool) -> Response {
    let page = state.root.join("404.html");
    if let Ok(bytes) = tokio::fs::read(&page).await {
        return file_response(
            &page,
            bytes,
            StatusCode::NOT_FOUND,
            false,
            is_head,
            raw_path,
        );
    }
    plain_not_found(is_head)
}

pub(super) fn plain_not_found(is_head: bool) -> Response {
    let body = b"Not Found".to_vec();
    let mut response = Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CONTENT_LENGTH, body.len())
        .header(header::CACHE_CONTROL, NO_STORE)
        .body(Body::empty())
        .expect("static headers are valid");
    if !is_head {
        *response.body_mut() = Body::from(body);
    }
    response
}

pub(super) fn redirect(status: StatusCode, location: &str) -> Response {
    Response::builder()
        .status(status)
        .header(header::LOCATION, location)
        .header(header::CACHE_CONTROL, NO_STORE)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::NOT_FOUND.into_response())
}

/// A file from disk with its content type, served for the request path
/// `raw_path`. HTML gets the client unless the request was a CORS fetch.
fn file_response(
    path: &Path,
    bytes: Vec<u8>,
    status: StatusCode,
    is_cors_fetch: bool,
    is_head: bool,
    raw_path: &str,
) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    if mime.type_() == mime_guess::mime::TEXT && mime.subtype() == mime_guess::mime::HTML {
        let body = if is_cors_fetch {
            bytes
        } else {
            inject_client(bytes, raw_path)
        };
        return html_response(body, status, is_head);
    }
    let content_type = HeaderValue::from_str(mime.as_ref())
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let mut response = bytes_response(bytes, status, content_type, is_head);
    if is_search_asset(path) {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, CORS_ANY);
    }
    response
}

/// Is this file part of the website search bundle
/// (`<lib_dir>/quarto-search/…`)? Those are served with
/// `Access-Control-Allow-Origin: *` so a *federated* parent site being
/// previewed on another port can merge this site's index — the one
/// cross-origin read a rendered site is designed to allow (plan:
/// "Federated search across sites", constraint 2). Nothing else gets
/// the header.
fn is_search_asset(path: &Path) -> bool {
    let components: Vec<&std::ffi::OsStr> = path.components().map(|c| c.as_os_str()).collect();
    components
        .windows(2)
        .any(|pair| pair[0] == "site_libs" && pair[1] == "quarto-search")
}

fn html_response(body: Vec<u8>, status: StatusCode, is_head: bool) -> Response {
    bytes_response(body, status, HTML_UTF8, is_head)
}

fn bytes_response(
    body: Vec<u8>,
    status: StatusCode,
    content_type: HeaderValue,
    is_head: bool,
) -> Response {
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, body.len())
        .header(header::CACHE_CONTROL, NO_STORE)
        .body(Body::empty())
        .expect("static headers are valid");
    if !is_head {
        *response.body_mut() = Body::from(body);
    }
    response
}

/// Splice a `<script src>` for the external client in before the last `</body>` of the viewer
/// page, with the same `data-q2-root` the inline copy gets.
fn inject_client_script_tag(html: Vec<u8>) -> Vec<u8> {
    let src = relative_url(VIEWER_PATH, CLIENT_PATH);
    let root = root_prefix(VIEWER_PATH);
    splice_before_body_end(
        html,
        &format!("<script src=\"{src}\" data-q2-root=\"{root}\"></script>\n"),
    )
}

/// Splice the client script in before the last `</body>` (any case),
/// or append it when the page has none. `data-q2-root` tells the client
/// how to get from the page at request path `raw_path` back to the site
/// root, so its own requests survive a path-prefix proxy.
fn inject_client(html: Vec<u8>, raw_path: &str) -> Vec<u8> {
    let root = root_prefix(raw_path);
    splice_before_body_end(
        html,
        &format!("<script data-q2-root=\"{root}\">\n{CLIENT_JS}</script>\n"),
    )
}

fn splice_before_body_end(mut html: Vec<u8>, tag: &str) -> Vec<u8> {
    let lower = html.to_ascii_lowercase();
    let needle = b"</body>";
    match lower
        .windows(needle.len())
        .rposition(|window| window == needle)
    {
        Some(at) => {
            html.splice(at..at, tag.bytes());
        }
        None => html.extend_from_slice(tag.as_bytes()),
    }
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The script is embedded inside a `<script>` element; a literal
    /// closing tag in it would end the element early.
    #[test]
    fn client_script_never_closes_its_own_tag() {
        assert!(!CLIENT_JS.to_ascii_lowercase().contains("</script"));
        assert!(
            CLIENT_JS.contains(&format!("\"{}\"", EVENTS_PATH.trim_start_matches('/'))),
            "client must subscribe to EVENTS_PATH exactly"
        );
        assert!(
            CLIENT_JS.contains(&format!("\"{}\"", VIEWER_PATH.trim_start_matches('/'))),
            "client must recognize VIEWER_PATH exactly"
        );
    }

    #[test]
    fn relative_urls_climb_one_level_per_directory() {
        assert_eq!(root_prefix("/"), "./");
        assert_eq!(root_prefix("/a.html"), "./");
        assert_eq!(root_prefix("/a/"), "../");
        assert_eq!(root_prefix("/a/b/c.html"), "../../");
        assert_eq!(relative_url("/sub", "/sub/"), "./sub/");
        assert_eq!(
            relative_url("/a/b.pdf", VIEWER_PATH),
            "../__q2-preview/pdfjs/web/viewer.html"
        );
    }

    #[test]
    fn inject_goes_before_the_last_body_tag_of_any_case() {
        let out = inject_client(b"<html><BODY><p>x</p></BODY></html>".to_vec(), "/");
        let s = String::from_utf8(out).unwrap();
        let script = s.find("<script").unwrap();
        let body_end = s.find("</BODY>").unwrap();
        assert!(script < body_end);
        assert!(s.ends_with("</BODY></html>"));
    }

    #[test]
    fn inject_appends_when_there_is_no_body_tag() {
        let out = inject_client(b"<p>fragment</p>".to_vec(), "/");
        let s = String::from_utf8(out).unwrap();
        assert!(s.starts_with("<p>fragment</p><script data-q2-root=\"./\">"));
    }

    #[test]
    fn decode_segments_refuses_traversal_and_normalizes() {
        assert_eq!(decode_segments("/"), Some(vec![]));
        assert_eq!(
            decode_segments("/a//b/./c.html"),
            Some(vec!["a".into(), "b".into(), "c.html".into()])
        );
        assert_eq!(
            decode_segments("/sp%20ace/%C3%A9.html"),
            Some(vec!["sp ace".into(), "é.html".into()])
        );
        assert_eq!(decode_segments("/../x"), None);
        assert_eq!(decode_segments("/%2e%2e/x"), None);
        assert_eq!(decode_segments("/a/..%2Fx"), None);
        assert_eq!(decode_segments("/a%5Cb"), None);
        assert_eq!(decode_segments("/%00"), None);
        assert_eq!(decode_segments("/%ff"), None, "not UTF-8");
    }

    #[test]
    fn encode_path_keeps_dots_and_slashes_readable() {
        assert_eq!(encode_path("posts/my page.html"), "posts/my%20page.html");
        assert_eq!(encode_path("a#b?c.html"), "a%23b%3Fc.html");
    }
}
