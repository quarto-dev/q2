//! `q2 lsp`: the language server, with in-process static previews.
//!
//! `quarto-lsp` owns the protocol and the preview registry. It cannot
//! depend on this crate, where the render and the static-preview session
//! live, so this module implements its [`PreviewLauncher`] on top of
//! [`run_session`] and hands it to the server (bd-foum4ql3;
//! plan `claude-notes/plans/2026-11-17-q2-vscode-extension.md`, D-E).
//!
//! Sessions are tasks on one multi-threaded tokio runtime, created the
//! first time a preview starts. The server loop itself stays synchronous;
//! session events reach it through the registry's event sink.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::Result;
use quarto_lsp::preview::{
    HostServices, PreviewEvent, PreviewEventSink, PreviewLauncher, PreviewRequest, PreviewSession,
    ResolveStatus, ResolvedPage,
};
use quarto_preview::static_mode::ReloadEvent;
use quarto_preview::static_mode::{PageAnswer, PageLookup, PageStatus};

use super::preview_static::{
    EventSink, PageIndex, SessionEvent, StaticArgs, run_session, session_root,
};

/// Execute the LSP server over stdio, with previews.
pub fn execute() -> Result<()> {
    let runtime: Arc<OnceLock<tokio::runtime::Runtime>> = Arc::default();
    let launcher = Arc::new(StaticPreviewLauncher {
        runtime: runtime.clone(),
    });
    let result = quarto_lsp::server::run_server_with(HostServices {
        previews: Some(launcher),
    });
    // Sessions were asked to stop when the server exited. A render still
    // running on a blocking thread is not waited for past this.
    if let Some(runtime) = Arc::into_inner(runtime).and_then(OnceLock::into_inner) {
        runtime.shutdown_timeout(Duration::from_secs(5));
    }
    result
}

struct StaticPreviewLauncher {
    runtime: Arc<OnceLock<tokio::runtime::Runtime>>,
}

impl StaticPreviewLauncher {
    fn runtime(&self) -> Result<&tokio::runtime::Runtime, String> {
        if let Some(rt) = self.runtime.get() {
            return Ok(rt);
        }
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("q2-preview")
            .build()
            .map_err(|e| format!("starting the preview runtime: {e}"))?;
        Ok(self.runtime.get_or_init(|| rt))
    }
}

fn canonical(path: &Path) -> PathBuf {
    quarto_system_runtime::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl PreviewLauncher for StaticPreviewLauncher {
    fn session_key(&self, req: &PreviewRequest) -> PathBuf {
        session_root(&canonical(&req.path), &[])
    }

    fn start(
        &self,
        req: PreviewRequest,
        events: PreviewEventSink,
    ) -> Result<Box<dyn PreviewSession>, String> {
        let runtime = self.runtime()?;
        let events: Arc<PreviewEventSink> = Arc::new(events);
        let base: Arc<OnceLock<ReadySession>> = Arc::default();

        let sink_events = events.clone();
        let sink_base = base.clone();
        let sink: EventSink = Arc::new(move |event| match event {
            SessionEvent::Ready(ready) => {
                let _ = sink_base.set(ReadySession {
                    base: format!("http://{}:{}", ready.host, ready.port),
                    pages: ready.pages,
                    lookup: ready.page_lookup,
                });
                sink_events(PreviewEvent::Ready {
                    url: ready.url,
                    root: ready.input,
                });
            }
            SessionEvent::Render(ReloadEvent::RenderStart) => {
                sink_events(PreviewEvent::RenderStart);
            }
            SessionEvent::Render(ReloadEvent::RenderStop {
                ok,
                errors,
                warnings,
                text,
            }) => sink_events(PreviewEvent::RenderStop {
                ok,
                errors,
                warnings,
                text,
            }),
            // The page reloads itself, and refreshes its search index, over SSE.
            // The extension opens its own view, at the ready event's URL.
            SessionEvent::Listening(_) => {}
            SessionEvent::Render(ReloadEvent::Reload { .. } | ReloadEvent::SearchIndex) => {}
        });

        let args = StaticArgs {
            path: Some(req.path),
            port: Some(0),
            host: None,
            no_browser: true,
            browser: None,
            no_watch: false,
            no_navigate: false,
            to: req.format,
            metadata: Vec::new(),
            profile: Vec::new(),
        };
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let session_events = events.clone();
        runtime.spawn(async move {
            let stop = async move {
                let _ = stop_rx.await;
            };
            let error = run_session(args, sink, stop)
                .await
                .err()
                .map(|e| e.plain_message());
            // After a requested stop the registry has already dropped the
            // session and ignores this.
            session_events(PreviewEvent::Ended { error });
        });
        Ok(Box::new(StaticSession {
            stop: Some(stop_tx),
            base,
            events,
            runtime: runtime.handle().clone(),
            // Re-renders reuse warm Jupyter kernels for the session's life,
            // as in `q2 preview --static` (bd-hxhnnlzs). Dropped on the
            // server thread, outside the runtime.
            _kernels: quarto_core::engine::jupyter::kernel_scope(),
        }))
    }
}

/// What a session hands out once it is ready.
struct ReadySession {
    /// `http://HOST:PORT`.
    base: String,
    pages: PageIndex,
    lookup: PageLookup,
}

/// A session's [`PageAnswer`] in the LSP's terms, with the page's full URL.
fn resolved_page(base: &str, answer: PageAnswer) -> ResolvedPage {
    let status = match answer.status {
        PageStatus::Rendered => ResolveStatus::Rendered,
        PageStatus::NoPage => ResolveStatus::NoPage,
        PageStatus::NotAnInput => ResolveStatus::NotAnInput,
        PageStatus::RenderFailed => ResolveStatus::RenderFailed,
    };
    ResolvedPage {
        status,
        url: answer.path.map(|path| format!("{base}{path}")),
    }
}

struct StaticSession {
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    /// Set once the session is ready.
    base: Arc<OnceLock<ReadySession>>,
    /// The registry's sink, for answers to [`PreviewSession::resolve_page`].
    events: Arc<PreviewEventSink>,
    /// Where lookups wait for the session's answer.
    runtime: tokio::runtime::Handle,
    _kernels: quarto_core::engine::jupyter::KernelScope,
}

impl PreviewSession for StaticSession {
    fn url_for(&self, path: &Path) -> Option<String> {
        let ready = self.base.get()?;
        Some(format!(
            "{}{}",
            ready.base,
            ready.pages.page_of(&canonical(path))?
        ))
    }

    fn resolve_page(&self, ticket: u64, path: &Path, wait: bool) {
        let events = self.events.clone();
        let Some(ready) = self.base.get() else {
            // The registry asks only once the session is ready.
            events(PreviewEvent::PageResolved {
                ticket,
                answer: Err("the preview is not ready".to_string()),
            });
            return;
        };
        let base = ready.base.clone();
        let mut lookup = ready.lookup.clone();
        // No HTTP client is waiting here, so no time limit: the registry
        // fails the request if the session stops first.
        lookup.wait_limit = Duration::MAX;
        let path = path.to_path_buf();
        self.runtime.spawn(async move {
            let answer = match lookup.ask(path, wait).await {
                Ok(answer) => Ok(resolved_page(&base, answer)),
                Err(_) => Err("the preview stopped before it answered".to_string()),
            };
            events(PreviewEvent::PageResolved { ticket, answer });
        });
    }

    fn stop(mut self: Box<Self>) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}
