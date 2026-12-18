//! Previews hosted by the LSP (bd-foum4ql3; plan
//! `claude-notes/plans/2026-11-17-q2-vscode-extension.md`, D-C and D-E).
//!
//! `quarto/previewStart` asks for a preview of a document. Its answer is the
//! URL of a running `q2 preview --static` session. The server keeps **one
//! session per root** (the project root, or the document outside a
//! project), so a second document in the same project reuses the session
//! that is already serving it, and two sessions never render into one
//! output directory.
//!
//! This crate does not know how to run a preview: that lives in the `q2`
//! binary, which this crate cannot depend on. The binary hands the server a
//! [`PreviewLauncher`] through [`HostServices`]. The wire protocol does not
//! say where a session runs (in this process today; a child process or a
//! `q2` service manager later), so hosting can change without touching
//! editors.
//!
//! `quarto/resolvePreviewPage` (bd-0eu69rf6; plan
//! `claude-notes/plans/2026-12-15-resolve-preview-page.md`) maps a source
//! file to its root and, when a session serves that root, to its page. It
//! never starts a session. With `wait`, a session that has not rendered
//! the file renders it first and the request is answered afterwards.
//!
//! [`PreviewRegistry`] holds the sessions. It is transport-free: each call
//! returns the [`Message`]s to send, so it is tested without a connection.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lsp_server::{ErrorCode, Message, Notification, RequestId, Response};
use serde_json::{Value, json};

/// `quarto/previewStart` (request).
pub const PREVIEW_START: &str = "quarto/previewStart";
/// `quarto/previewStop` (request).
pub const PREVIEW_STOP: &str = "quarto/previewStop";
/// `quarto/previewStatus` (server → client notification).
pub const PREVIEW_STATUS: &str = "quarto/previewStatus";
/// `quarto/resolvePreviewPage` (request).
pub const PREVIEW_RESOLVE: &str = "quarto/resolvePreviewPage";
/// The protocol version advertised as `experimental.quarto.preview`.
/// 2: `quarto/resolvePreviewPage`, and `exact` in `previewStart`'s result.
pub const PREVIEW_PROTOCOL_VERSION: u32 = 2;

/// What a host provides beyond analysis. `None` services are not
/// advertised.
#[derive(Clone, Default)]
pub struct HostServices {
    pub previews: Option<Arc<dyn PreviewLauncher>>,
}

/// One preview to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRequest {
    /// The document (or directory) to preview.
    pub path: PathBuf,
    /// Output format, as `q2 preview --to`. `None`: the document's own.
    pub format: Option<String>,
}

/// What a session reports. Delivered from the session's own threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewEvent {
    /// The boot render finished and the server is listening on `url`
    /// (the page of the document that started the session).
    Ready {
        url: String,
        root: PathBuf,
    },
    RenderStart,
    RenderStop {
        ok: bool,
        errors: usize,
        warnings: usize,
        text: String,
    },
    /// The session ended on its own (boot failure, server error).
    Ended {
        error: Option<String>,
    },
    /// The answer to [`PreviewSession::resolve_page`] for `ticket`, or why
    /// there is none.
    PageResolved {
        ticket: u64,
        answer: Result<ResolvedPage, String>,
    },
}

/// What a session knows about a source file's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveStatus {
    /// The session has the page; [`ResolvedPage::url`] is set.
    Rendered,
    /// An input of the session with no page yet (and no render asked for).
    NoPage,
    /// Not something that becomes a page of this session.
    NotAnInput,
    /// The render asked for finished without the page.
    RenderFailed,
}

impl ResolveStatus {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            ResolveStatus::Rendered => "rendered",
            ResolveStatus::NoPage => "no-page",
            ResolveStatus::NotAnInput => "not-an-input",
            ResolveStatus::RenderFailed => "render-failed",
        }
    }
}

/// A session's answer to a page lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPage {
    pub status: ResolveStatus,
    /// The page's full URL, set exactly when `status` is `Rendered`.
    pub url: Option<String>,
}

/// Delivers a session's events to the server loop.
pub type PreviewEventSink = Box<dyn Fn(PreviewEvent) + Send + Sync>;

/// Starts preview sessions. Implemented by the `q2` binary.
pub trait PreviewLauncher: Send + Sync {
    /// The root a preview of `req` would serve. Requests with the same key
    /// share one session.
    fn session_key(&self, req: &PreviewRequest) -> PathBuf;

    /// Start a session. It reports through `events`, and must send
    /// [`PreviewEvent::Ready`] or [`PreviewEvent::Ended`] eventually.
    fn start(
        &self,
        req: PreviewRequest,
        events: PreviewEventSink,
    ) -> Result<Box<dyn PreviewSession>, String>;
}

/// A running session.
pub trait PreviewSession: Send {
    /// The URL of `path`'s page, if the last render produced one.
    fn url_for(&self, path: &Path) -> Option<String>;
    /// Look up `path`'s page, rendering it first when `wait` is set and
    /// the session has none. Answers later, with
    /// [`PreviewEvent::PageResolved`] for `ticket` through the session's
    /// event sink. Only called once the session is ready.
    fn resolve_page(&self, ticket: u64, path: &Path, wait: bool);
    /// Stop the session. Returns once it is asked to stop; the server
    /// closes in the background.
    fn stop(self: Box<Self>);
}

enum State {
    /// Waiting for the boot render; each waiter is a `previewStart`
    /// request and the document it asked for.
    Booting(Vec<(RequestId, PathBuf)>),
    Ready {
        url: String,
    },
}

struct Entry {
    key: PathBuf,
    format: Option<String>,
    session: Box<dyn PreviewSession>,
    state: State,
    /// `resolvePreviewPage` requests with `wait`, parked until the
    /// session is ready.
    parked: Vec<(RequestId, PathBuf)>,
    /// Requests the session is answering, by ticket.
    resolving: BTreeMap<u64, RequestId>,
}

/// The server's preview sessions, by id.
pub struct PreviewRegistry {
    launcher: Arc<dyn PreviewLauncher>,
    entries: BTreeMap<String, Entry>,
    next_id: u64,
    next_ticket: u64,
}

impl PreviewRegistry {
    pub fn new(launcher: Arc<dyn PreviewLauncher>) -> Self {
        Self {
            launcher,
            entries: BTreeMap::new(),
            next_id: 0,
            next_ticket: 0,
        }
    }

    /// `quarto/previewStart`. `sink_for(id)` builds the event sink for a
    /// new session (it tags events with the session id).
    pub fn start(
        &mut self,
        id: RequestId,
        req: PreviewRequest,
        sink_for: impl FnOnce(String) -> PreviewEventSink,
    ) -> Vec<Message> {
        let key = self.launcher.session_key(&req);
        let mut out = Vec::new();
        let existing = self
            .entries
            .iter()
            .find(|(_, e)| e.key == key)
            .map(|(id, e)| (id.clone(), e.format == req.format));
        match existing {
            Some((preview_id, true)) => {
                let entry = self.entries.get_mut(&preview_id).expect("found above");
                match &mut entry.state {
                    State::Booting(waiters) => waiters.push((id, req.path)),
                    State::Ready { url } => {
                        let page = entry.session.url_for(&req.path);
                        let exact = page.is_some();
                        let url = page.unwrap_or(url.clone());
                        out.push(started(id, &preview_id, &url, &entry.key, exact));
                    }
                }
                return out;
            }
            // Same root, another format: the output directory is shared,
            // so the old session goes.
            Some((preview_id, false)) => out.extend(self.stop_entry(&preview_id, None)),
            None => {}
        }
        self.next_id += 1;
        let preview_id = format!("preview-{}", self.next_id);
        let format = req.format.clone();
        let path = req.path.clone();
        match self.launcher.start(req, sink_for(preview_id.clone())) {
            Ok(session) => {
                self.entries.insert(
                    preview_id,
                    Entry {
                        key,
                        format,
                        session,
                        state: State::Booting(vec![(id, path)]),
                        parked: Vec::new(),
                        resolving: BTreeMap::new(),
                    },
                );
            }
            Err(message) => out.push(error_response(id, &message)),
        }
        out
    }

    /// `quarto/resolvePreviewPage`. Answers at once when no session
    /// serves `path`'s root, or when one is booting and `wait` is unset;
    /// otherwise the session answers (see [`Self::event`]).
    pub fn resolve(&mut self, id: RequestId, path: PathBuf, wait: bool) -> Vec<Message> {
        let key = self.launcher.session_key(&PreviewRequest {
            path: path.clone(),
            format: None,
        });
        let Some((preview_id, entry)) = self.entries.iter_mut().find(|(_, e)| e.key == key) else {
            return vec![resolved(id, "no-session", &key, None, None, None)];
        };
        match &entry.state {
            State::Booting(_) if !wait => {
                vec![resolved(id, "no-page", &key, Some(preview_id), None, None)]
            }
            State::Booting(_) => {
                entry.parked.push((id, path));
                Vec::new()
            }
            State::Ready { .. } => {
                self.next_ticket += 1;
                entry.resolving.insert(self.next_ticket, id);
                entry.session.resolve_page(self.next_ticket, &path, wait);
                Vec::new()
            }
        }
    }

    /// `quarto/previewStop`.
    pub fn stop(&mut self, id: RequestId, preview_id: &str) -> Vec<Message> {
        if !self.entries.contains_key(preview_id) {
            return vec![
                Response::new_err(
                    id,
                    ErrorCode::InvalidParams as i32,
                    format!("no preview {preview_id}"),
                )
                .into(),
            ];
        }
        let mut out = self.stop_entry(preview_id, None);
        out.push(Response::new_ok(id, Value::Null).into());
        out
    }

    /// An event from session `preview_id`.
    pub fn event(&mut self, preview_id: &str, event: PreviewEvent) -> Vec<Message> {
        let Some(entry) = self.entries.get_mut(preview_id) else {
            return Vec::new(); // a late event from a stopped session
        };
        match event {
            PreviewEvent::Ready { url, root: _ } => {
                let mut out = Vec::new();
                let state = std::mem::replace(&mut entry.state, State::Ready { url: url.clone() });
                if let State::Booting(waiters) = state {
                    for (id, path) in waiters {
                        let page = entry.session.url_for(&path);
                        let exact = page.is_some();
                        let page = page.unwrap_or(url.clone());
                        out.push(started(id, preview_id, &page, &entry.key, exact));
                    }
                }
                for (id, path) in std::mem::take(&mut entry.parked) {
                    self.next_ticket += 1;
                    entry.resolving.insert(self.next_ticket, id);
                    entry.session.resolve_page(self.next_ticket, &path, true);
                }
                out.push(status(preview_id, json!({ "state": "ready", "url": url })));
                out
            }
            PreviewEvent::PageResolved { ticket, answer } => {
                let Some(id) = entry.resolving.remove(&ticket) else {
                    return Vec::new(); // already answered, or failed at a stop
                };
                let session_url = match &entry.state {
                    State::Ready { url } => Some(url.as_str()),
                    State::Booting(_) => None,
                };
                vec![match answer {
                    Ok(page) => resolved(
                        id,
                        page.status.as_str(),
                        &entry.key,
                        Some(preview_id),
                        page.url.as_deref(),
                        session_url,
                    ),
                    Err(message) => error_response(id, &message),
                }]
            }
            PreviewEvent::RenderStart => {
                vec![status(preview_id, json!({ "state": "rendering" }))]
            }
            PreviewEvent::RenderStop {
                ok,
                errors,
                warnings,
                text,
            } => vec![status(
                preview_id,
                json!({
                    "state": "rendered", "ok": ok, "errors": errors,
                    "warnings": warnings, "text": text,
                }),
            )],
            PreviewEvent::Ended { error } => self.stop_entry(preview_id, error),
        }
    }

    /// Stop every session (server shutdown).
    pub fn stop_all(&mut self) {
        let ids: Vec<String> = self.entries.keys().cloned().collect();
        for id in ids {
            let _ = self.stop_entry(&id, None);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn stop_entry(&mut self, preview_id: &str, error: Option<String>) -> Vec<Message> {
        let Some(entry) = self.entries.remove(preview_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let State::Booting(waiters) = &entry.state {
            let message = error
                .clone()
                .unwrap_or_else(|| "the preview was stopped before it was ready".to_string());
            for (id, _) in waiters {
                out.push(error_response(id.clone(), &message));
            }
        }
        let message = error
            .clone()
            .unwrap_or_else(|| "the preview was stopped before it answered".to_string());
        let unanswered = entry
            .parked
            .iter()
            .map(|(id, _)| id)
            .chain(entry.resolving.values());
        for id in unanswered {
            out.push(error_response(id.clone(), &message));
        }
        entry.session.stop();
        let mut params = json!({ "state": "stopped" });
        if let Some(message) = error {
            params["error"] = Value::String(message);
        }
        out.push(status(preview_id, params));
        out
    }
}

/// `previewStart`'s result. `exact`: `url` is the requested document's own
/// page, not the session's start page standing in for one it lacks.
fn started(id: RequestId, preview_id: &str, url: &str, root: &Path, exact: bool) -> Message {
    Response::new_ok(
        id,
        json!({
            "previewId": preview_id,
            "url": url,
            "root": quarto_util::to_forward_slashes(root),
            "exact": exact,
        }),
    )
    .into()
}

/// `resolvePreviewPage`'s result.
fn resolved(
    id: RequestId,
    status: &str,
    root: &Path,
    preview_id: Option<&str>,
    url: Option<&str>,
    session_url: Option<&str>,
) -> Message {
    Response::new_ok(
        id,
        json!({
            "status": status,
            "root": quarto_util::to_forward_slashes(root),
            "previewId": preview_id,
            "url": url,
            "sessionUrl": session_url,
        }),
    )
    .into()
}

fn status(preview_id: &str, mut params: Value) -> Message {
    params["previewId"] = Value::String(preview_id.to_string());
    Notification::new(PREVIEW_STATUS.to_string(), params).into()
}

fn error_response(id: RequestId, message: &str) -> Message {
    Response::new_err(id, ErrorCode::RequestFailed as i32, message.to_string()).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// `(ticket, path, wait)` of every `resolve_page` call.
    type ResolveCalls = Arc<Mutex<Vec<(u64, PathBuf, bool)>>>;

    #[derive(Default)]
    struct Fake {
        started: Mutex<Vec<PreviewRequest>>,
        stopped: Arc<Mutex<Vec<PathBuf>>>,
        sinks: Mutex<Vec<PreviewEventSink>>,
        resolves: ResolveCalls,
        fail: bool,
    }

    struct FakeSession {
        root: PathBuf,
        stopped: Arc<Mutex<Vec<PathBuf>>>,
        resolves: ResolveCalls,
    }

    impl PreviewSession for FakeSession {
        /// Every page is known except those whose name starts with `new`.
        fn url_for(&self, path: &Path) -> Option<String> {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            if name.starts_with("new") {
                return None;
            }
            Some(format!("http://127.0.0.1:1/{name}.html"))
        }
        fn resolve_page(&self, ticket: u64, path: &Path, wait: bool) {
            self.resolves
                .lock()
                .unwrap()
                .push((ticket, path.to_path_buf(), wait));
        }
        fn stop(self: Box<Self>) {
            self.stopped.lock().unwrap().push(self.root);
        }
    }

    impl PreviewLauncher for Fake {
        fn session_key(&self, req: &PreviewRequest) -> PathBuf {
            req.path.parent().unwrap().to_path_buf()
        }
        fn start(
            &self,
            req: PreviewRequest,
            events: PreviewEventSink,
        ) -> Result<Box<dyn PreviewSession>, String> {
            if self.fail {
                return Err("cannot preview".into());
            }
            let root = self.session_key(&req);
            self.started.lock().unwrap().push(req);
            self.sinks.lock().unwrap().push(events);
            Ok(Box::new(FakeSession {
                root,
                stopped: self.stopped.clone(),
                resolves: self.resolves.clone(),
            }))
        }
    }

    fn req(path: &str) -> PreviewRequest {
        PreviewRequest {
            path: PathBuf::from(path),
            format: None,
        }
    }

    fn noop_sink(_: String) -> PreviewEventSink {
        Box::new(|_| {})
    }

    fn responses(messages: &[Message]) -> Vec<(RequestId, Result<Value, String>)> {
        messages
            .iter()
            .filter_map(|m| match m {
                Message::Response(r) => Some((
                    r.id.clone(),
                    r.response_result.clone().map_err(|e| e.message),
                )),
                _ => None,
            })
            .collect()
    }

    fn statuses(messages: &[Message]) -> Vec<String> {
        messages
            .iter()
            .filter_map(|m| match m {
                Message::Notification(n) if n.method == PREVIEW_STATUS => {
                    Some(n.params["state"].as_str().unwrap().to_string())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_start_is_answered_when_the_session_is_ready() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        assert!(reg.start(1.into(), req("/p/a.qmd"), noop_sink).is_empty());
        let out = reg.event(
            "preview-1",
            PreviewEvent::Ready {
                url: "http://127.0.0.1:1/a.html".into(),
                root: "/p".into(),
            },
        );
        let r = responses(&out);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].1.as_ref().unwrap()["previewId"], "preview-1");
        assert_eq!(statuses(&out), ["ready"]);
    }

    #[test]
    fn documents_with_the_same_root_share_one_session() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        // While booting: queued, answered with its own page.
        assert!(reg.start(2.into(), req("/p/b.qmd"), noop_sink).is_empty());
        let out = reg.event(
            "preview-1",
            PreviewEvent::Ready {
                url: "u".into(),
                root: "/p".into(),
            },
        );
        let urls: Vec<_> = responses(&out)
            .into_iter()
            .map(|(_, v)| v.unwrap()["url"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            urls,
            ["http://127.0.0.1:1/a.html", "http://127.0.0.1:1/b.html"]
        );
        // Once ready: answered at once.
        let out = reg.start(3.into(), req("/p/c.qmd"), noop_sink);
        assert_eq!(responses(&out).len(), 1);
        assert_eq!(fake.started.lock().unwrap().len(), 1);
        // Another root gets its own session.
        reg.start(4.into(), req("/q/a.qmd"), noop_sink);
        assert_eq!(fake.started.lock().unwrap().len(), 2);
        assert_eq!(reg.len(), 2);
    }

    #[test]
    fn another_format_replaces_the_session_for_that_root() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        let mut typst = req("/p/a.qmd");
        typst.format = Some("typst".into());
        let out = reg.start(2.into(), typst, noop_sink);
        // The first request is failed, the old session stopped.
        assert!(responses(&out)[0].1.is_err());
        assert_eq!(*fake.stopped.lock().unwrap(), [PathBuf::from("/p")]);
        assert_eq!(reg.len(), 1);
    }

    #[test]
    fn a_session_that_ends_while_booting_fails_its_requests() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake);
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        let out = reg.event(
            "preview-1",
            PreviewEvent::Ended {
                error: Some("epub cannot be previewed".into()),
            },
        );
        assert_eq!(
            responses(&out)[0].1.as_ref().unwrap_err(),
            "epub cannot be previewed"
        );
        assert_eq!(statuses(&out), ["stopped"]);
        assert!(reg.is_empty());
    }

    #[test]
    fn stop_stops_the_session_and_unknown_ids_are_errors() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        reg.event(
            "preview-1",
            PreviewEvent::Ready {
                url: "u".into(),
                root: "/p".into(),
            },
        );
        let out = reg.stop(2.into(), "preview-1");
        assert!(responses(&out)[0].1.is_ok());
        assert_eq!(statuses(&out), ["stopped"]);
        assert_eq!(fake.stopped.lock().unwrap().len(), 1);
        assert!(responses(&reg.stop(3.into(), "preview-1"))[0].1.is_err());
        // A late event from the stopped session is ignored.
        assert!(reg.event("preview-1", PreviewEvent::RenderStart).is_empty());
    }

    #[test]
    fn a_launcher_error_fails_the_request() {
        let fake = Arc::new(Fake {
            fail: true,
            ..Fake::default()
        });
        let mut reg = PreviewRegistry::new(fake);
        let out = reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        assert_eq!(responses(&out)[0].1.as_ref().unwrap_err(), "cannot preview");
        assert!(reg.is_empty());
    }

    #[test]
    fn render_events_become_status_notifications() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake);
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        assert_eq!(
            statuses(&reg.event("preview-1", PreviewEvent::RenderStart)),
            ["rendering"]
        );
        let out = reg.event(
            "preview-1",
            PreviewEvent::RenderStop {
                ok: false,
                errors: 2,
                warnings: 0,
                text: "bad".into(),
            },
        );
        let Message::Notification(n) = &out[0] else {
            panic!()
        };
        assert_eq!(n.params["errors"], 2);
        assert_eq!(n.params["previewId"], "preview-1");
    }

    fn ready(reg: &mut PreviewRegistry) -> Vec<Message> {
        reg.event(
            "preview-1",
            PreviewEvent::Ready {
                url: "http://127.0.0.1:1/".into(),
                root: "/p".into(),
            },
        )
    }

    fn resolved(ticket: u64, status: ResolveStatus, url: Option<&str>) -> PreviewEvent {
        PreviewEvent::PageResolved {
            ticket,
            answer: Ok(ResolvedPage {
                status,
                url: url.map(str::to_string),
            }),
        }
    }

    #[test]
    fn start_says_whether_it_found_the_exact_page() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake);
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        // While booting, a page the session will not know.
        reg.start(2.into(), req("/p/new.qmd"), noop_sink);
        let out = ready(&mut reg);
        let r = responses(&out);
        assert_eq!(r[0].1.as_ref().unwrap()["exact"], true);
        assert_eq!(r[1].1.as_ref().unwrap()["exact"], false);
        assert_eq!(r[1].1.as_ref().unwrap()["url"], "http://127.0.0.1:1/");
        // Once ready, the same.
        let r = responses(&reg.start(3.into(), req("/p/new-too.qmd"), noop_sink));
        assert_eq!(r[0].1.as_ref().unwrap()["exact"], false);
        let r = responses(&reg.start(4.into(), req("/p/b.qmd"), noop_sink));
        assert_eq!(r[0].1.as_ref().unwrap()["exact"], true);
    }

    #[test]
    fn resolve_without_a_session_answers_no_session_and_starts_nothing() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        for wait in [false, true] {
            let out = reg.resolve(1.into(), PathBuf::from("/p/a.qmd"), wait);
            let r = responses(&out);
            assert_eq!(
                r[0].1.as_ref().unwrap(),
                &json!({
                    "status": "no-session", "root": "/p", "previewId": null,
                    "url": null, "sessionUrl": null,
                }),
                "wait={wait}"
            );
        }
        assert!(fake.started.lock().unwrap().is_empty());
        assert!(reg.is_empty());
    }

    #[test]
    fn resolve_on_a_ready_session_asks_it_and_answers_with_its_reply() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        ready(&mut reg);

        assert!(
            reg.resolve(2.into(), PathBuf::from("/p/new.qmd"), true)
                .is_empty()
        );
        let calls = fake.resolves.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        let (ticket, path, wait) = calls[0].clone();
        assert_eq!((path, wait), (PathBuf::from("/p/new.qmd"), true));

        let out = reg.event(
            "preview-1",
            resolved(
                ticket,
                ResolveStatus::Rendered,
                Some("http://127.0.0.1:1/new.html"),
            ),
        );
        let r = responses(&out);
        assert_eq!(r[0].0, 2.into());
        assert_eq!(
            r[0].1.as_ref().unwrap(),
            &json!({
                "status": "rendered", "root": "/p", "previewId": "preview-1",
                "url": "http://127.0.0.1:1/new.html",
                "sessionUrl": "http://127.0.0.1:1/",
            })
        );
        // A second reply for the same ticket is ignored.
        assert!(
            reg.event("preview-1", resolved(ticket, ResolveStatus::NoPage, None))
                .is_empty()
        );
    }

    #[test]
    fn resolve_statuses_without_a_page_keep_url_null() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        ready(&mut reg);
        for (n, (status, name)) in [
            (ResolveStatus::NoPage, "no-page"),
            (ResolveStatus::NotAnInput, "not-an-input"),
            (ResolveStatus::RenderFailed, "render-failed"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = RequestId::from(10 + n as i32);
            reg.resolve(id.clone(), PathBuf::from("/p/x.qmd"), false);
            let ticket = fake.resolves.lock().unwrap().last().unwrap().0;
            let r = responses(&reg.event("preview-1", resolved(ticket, status, None)));
            assert_eq!(r[0].0, id);
            let v = r[0].1.as_ref().unwrap();
            assert_eq!(v["status"], name);
            assert_eq!(v["url"], Value::Null);
            assert_eq!(v["sessionUrl"], "http://127.0.0.1:1/");
        }
    }

    #[test]
    fn resolve_while_booting_answers_at_once_or_waits_for_ready() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);

        let r = responses(&reg.resolve(2.into(), PathBuf::from("/p/new.qmd"), false));
        assert_eq!(
            r[0].1.as_ref().unwrap(),
            &json!({
                "status": "no-page", "root": "/p", "previewId": "preview-1",
                "url": null, "sessionUrl": null,
            })
        );
        assert!(
            reg.resolve(3.into(), PathBuf::from("/p/new.qmd"), true)
                .is_empty()
        );
        assert!(fake.resolves.lock().unwrap().is_empty(), "not before ready");

        ready(&mut reg);
        let calls = fake.resolves.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].2, "parked resolves wait");
        let r = responses(&reg.event(
            "preview-1",
            resolved(calls[0].0, ResolveStatus::Rendered, Some("u")),
        ));
        assert_eq!(r[0].0, 3.into());
    }

    #[test]
    fn a_session_that_stops_fails_its_pending_resolves() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        // One parked while booting, one asked once ready.
        reg.resolve(2.into(), PathBuf::from("/p/new.qmd"), true);
        ready(&mut reg);
        reg.resolve(3.into(), PathBuf::from("/p/new-b.qmd"), true);
        assert_eq!(fake.resolves.lock().unwrap().len(), 2);

        let out = reg.stop(4.into(), "preview-1");
        let mut r = responses(&out);
        r.sort_by_key(|(id, _)| id.to_string());
        assert!(r[0].1.is_err(), "{:?}", r[0]);
        assert!(r[1].1.is_err(), "{:?}", r[1]);
        assert!(r[2].1.is_ok(), "the stop itself succeeds");
    }

    #[test]
    fn a_session_error_fails_the_resolve() {
        let fake = Arc::new(Fake::default());
        let mut reg = PreviewRegistry::new(fake.clone());
        reg.start(1.into(), req("/p/a.qmd"), noop_sink);
        ready(&mut reg);
        reg.resolve(2.into(), PathBuf::from("/p/new.qmd"), true);
        let ticket = fake.resolves.lock().unwrap()[0].0;
        let out = reg.event(
            "preview-1",
            PreviewEvent::PageResolved {
                ticket,
                answer: Err("the preview stopped".into()),
            },
        );
        assert_eq!(
            responses(&out)[0].1.as_ref().unwrap_err(),
            "the preview stopped"
        );
    }
}
