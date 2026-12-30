//! `q2 preview --static` — the Quarto-1-style preview (bd-sl79jjiq).
//!
//! Render the document or project to disk through the same path `q2
//! render` uses ([`render_once`]), serve the output directory over a
//! static HTTP server (`quarto_preview::static_mode`), and — unless
//! `--no-watch` — watch the sources, re-render what changed, and push a
//! reload to the browser. None of the hub / SPA / WASM machinery behind
//! the default `q2 preview` is involved.
//!
//! Plan: `claude-notes/plans/2026-09-22-q2-preview-static.md`.
//!
//! Shape of the loop (§ Watch policy of the plan): every watcher event
//! is classified against the *last* render's inputs and outputs into
//! ignore / subset / full; actions that arrive while a render is in
//! flight are merged into one pending action and run afterwards, so a
//! burst of saves costs one render. A finished render broadcasts
//! `render-stop` (with the plain-text diagnostics on failure) and, on
//! success, `reload` — with the changed page as the navigation target
//! when exactly one input changed and `--no-navigate` is not set.
//!
//! Start-up is ordered for the time to the first page, not for the time
//! to the whole project (plan
//! `claude-notes/plans/2026-12-22-preview-static-first-page-latency.md`).
//! The port opens before anything renders, and the host is told to send
//! the browser at once ([`SessionEvent::Listening`]); requests wait at
//! the server's [`SiteGate`]. In a project, the first render is of the
//! one page the browser is about to ask for ([`FirstPage`]); the gate
//! opens on it ([`SessionEvent::Ready`]) and the whole project renders
//! behind it, as the first pass of the loop below. While that render
//! runs, a request for a file that does not exist yet waits for it. The
//! search index follows all of it ([`search_indexer`]).
//!
//! Code execution is lazy (plan § Lazy code execution): every render
//! runs with `ExecutionPolicy::Only(executed)`, the set of pages the
//! user has viewed. The server reports each page view; the first view
//! of a page the last render left inert adds it to the set and
//! re-renders it, so the browser shows the inert page, the badge, then
//! the executed page. `preview.engine: off` in `_quarto.yml` disables
//! execution entirely.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use quarto_core::engine::ExecutionPolicy;
use quarto_core::format::FormatIdentifier;
use quarto_core::format_resolution::{
    ScopeRequest, resolve_document_format, resolve_project_format, resolve_render_scope,
};
use quarto_core::project::book::format_consolidates_book;
use quarto_core::project::drafts::RenderAudience;
use quarto_core::project::orchestrator::RenderMode;
use quarto_core::project::project_profile::cli_selection;
use quarto_core::{ProjectContext, metadata_flag};
use quarto_hub::watch::{FileWatcher, WatchConfig, WatchEvent, WatchFilter};
use quarto_preview::EnginePolicy;
use quarto_preview::config::{
    engine_policy_with_overlay, read_engine_policy_from_project,
    read_static_preview_defaults_from_project,
};
use quarto_preview::render_flags::native_runtime_for;
use quarto_preview::static_mode::{
    ADVERT_VERSION, Action, ContentTracker, OPEN_PATH, PAGE_PATH, PageAnswer, PageLookup,
    PageRequest, PageStatus, ReloadEvent, ReloadHub, ServedSite, SessionAdvert, SiteGate,
    StaticServerConfig, WatchContext, build_router, classify, encode_path, is_config_like,
    is_input_extension, serve,
};
use quarto_system_runtime::SystemRuntime;
use tracing::{debug, info, warn};

mod search_indexer;

use search_indexer::SearchIndexer;

use super::preview::spawn_browser_open_when_ready;
use super::render::{
    FirstPage, RenderAbort, RenderArgs, RenderReport, RenderTarget, classify_inputs,
    exit_with_abort, find_project_root_upward, present_report, render_once, resolve_format,
    strip_ansi_escapes,
};

/// Concrete shape passed through from clap (`Commands::Preview` with
/// `--static`). The hub-mode flags never reach here: clap rejects them
/// next to `--static` via `conflicts_with_all`.
pub struct StaticArgs {
    /// Project root or single file to preview. Default: current dir.
    pub path: Option<PathBuf>,
    /// Port to listen on. Default: probe an OS-assigned free port.
    pub port: Option<u16>,
    /// Host to bind to. Default: 127.0.0.1 (loopback only).
    pub host: Option<String>,
    /// Skip the browser-open step.
    pub no_browser: bool,
    /// Open the preview in this browser instead of the system default.
    pub browser: Option<String>,
    /// Render once and serve; never watch or re-render.
    pub no_watch: bool,
    /// After a re-render, reload in place instead of navigating to the
    /// changed page.
    pub no_navigate: bool,
    /// Explicit render format (`--to`), as `q2 render --to`.
    pub to: Option<String>,
    /// `-M/--metadata` arguments, unparsed, as `q2 render -M`.
    pub metadata: Vec<String>,
    /// `--profile` values, as `q2 render --profile`.
    pub profile: Vec<String>,
}

impl StaticArgs {
    /// The render flags every render of the session shares (F5b-D1): the
    /// boot render and every re-render clone this and fill in the inputs
    /// and the execution policy.
    fn base_render_args(&self) -> RenderArgs {
        RenderArgs {
            to: self.to.clone(),
            metadata: self.metadata.clone(),
            profile: self.profile.clone(),
            // A preview is an authoring view: drafts render and are
            // linked whatever their `draft-mode` (bd-2hy80x1j).
            audience: RenderAudience::Authoring,
            ..RenderArgs::default()
        }
    }
}

/// Formats a static server can usefully show: html, revealjs and dashboard pages,
/// typst's PDF, and the TeX family's PDF (`pdf` and `beamer` when `output-ext` is unset or
/// `pdf`), all in the bundled pdf.js viewer. `docx`/`pptx`/`epub` render fine but produce
/// nothing to browse, and neither does `latex` or a `pdf` whose `output-ext` writes a `.tex`,
/// so they are refused up front, before any render (plan § CLI). A key that names no built-in
/// format (an extension format) is not judged here. `output_ext` is the resolved `output-ext`.
fn check_servable_format(key: &str, output_ext: Option<&str>) -> Result<()> {
    let Ok(format) = resolve_format(key) else {
        return Ok(());
    };
    match format.identifier {
        FormatIdentifier::Html
        | FormatIdentifier::Revealjs
        | FormatIdentifier::Dashboard
        | FormatIdentifier::Emiljs
        | FormatIdentifier::Typst => return Ok(()),
        FormatIdentifier::Pdf | FormatIdentifier::Beamer => {
            if output_ext.is_none_or(|ext| ext == "pdf") {
                return Ok(());
            }
            anyhow::bail!(
                "Format '{}' with output-ext '{}' writes TeX source, not a PDF, so it cannot be \
                 served with --static (remove output-ext, or set it to pdf)",
                format.identifier,
                output_ext.unwrap_or_default()
            );
        }
        _ => {}
    }
    anyhow::bail!(
        "Format '{}' is not supported with --static (only html, revealjs, dashboard, emiljs, typst, pdf and beamer can be served)",
        format.identifier
    );
}

/// Just the key of [`resolved_format`], for the tests.
#[cfg(test)]
fn resolved_format_key(input: &Path, base: &RenderArgs) -> Option<String> {
    resolved_format(input, base).map(|(key, _)| key)
}

/// The format the render of `input` will use, decided the way `q2 render`
/// decides it (F5b-D4): the project's format for a project root, the
/// document's own for a standalone file, with `--to`, `-M` and `--profile`
/// applied, and the `output-ext` the document or project sets for that format
/// (plan 1.1's early metadata, the same read the render uses), for the TeX gate.
/// `None` when the resolver cannot get that far (a profile that
/// does not exist, a malformed `-M`): the render reports that error, which
/// is more specific than anything the gate could say.
fn resolved_format(input: &Path, base: &RenderArgs) -> Option<(String, Option<String>)> {
    let overlay = metadata_flag::overlay_from_metadata_flags(&base.metadata).ok()?;
    let plain = native_runtime_for(&base.profile);
    let selection = cli_selection(&base.profile);
    let cwd = plain.cwd().ok()?;
    let target = classify_inputs(
        &[input.to_string_lossy().into_owned()],
        &cwd,
        &plain,
        selection,
    )
    .ok()?;
    let runtime: Arc<dyn SystemRuntime> = match overlay {
        Some(overlay) => overlay.apply(Arc::new(plain)),
        None => Arc::new(plain),
    };
    let to = base.to.as_deref();
    match target {
        RenderTarget::FullProject { project_dir } => {
            let project =
                ProjectContext::discover_with_profile(&project_dir, runtime.as_ref(), selection)
                    .ok()?;
            let request = resolve_render_scope(&project, &RenderMode::Full, runtime.as_ref());
            let key = resolve_project_format(&project, &request, to, runtime.as_ref()).key;
            let ext = early_output_ext(&project, runtime.as_ref(), &project_dir, "", &key);
            Some((key, ext))
        }
        RenderTarget::SingleDoc(path) => {
            let project =
                ProjectContext::discover_with_profile(&path, runtime.as_ref(), selection).ok()?;
            let key = resolve_document_format(
                &project,
                &path,
                None,
                &ScopeRequest::chapter(),
                to,
                runtime.as_ref(),
            )
            .key;
            let content = runtime.file_read_string(&path).unwrap_or_default();
            let ext = early_output_ext(&project, runtime.as_ref(), &path, &content, &key);
            Some((key, ext))
        }
        RenderTarget::Subset { .. } => None,
    }
}

/// The `output-ext` set for format `key` by `content` (front matter) and the project layers.
fn early_output_ext(
    project: &ProjectContext,
    runtime: &dyn SystemRuntime,
    path: &Path,
    content: &str,
    key: &str,
) -> Option<String> {
    // Discovered from the document's directory up (plan 3.1a, G2), as the render itself does.
    let discovered = quarto_core::extension::discover_document_extensions(path, project, runtime);
    quarto_core::early::resolve(
        Some(quarto_core::early::DocumentLocation {
            project,
            runtime,
            path,
        }),
        content,
        Some(key),
        Some(&discovered.extensions),
    )
    .output_ext
}

/// The one servable-format gate (F5b-D4), run before any render on the
/// resolved format. F8 reuses it for the live viewer.
pub(crate) fn check_servable(input: &Path, base: &RenderArgs) -> Result<()> {
    match resolved_format(input, base) {
        Some((key, output_ext)) => check_servable_format(&key, output_ext.as_deref()),
        None => Ok(()),
    }
}

pub fn execute(args: StaticArgs) -> Result<()> {
    // Multi-threaded runtime: the server, the watcher, and the blocking
    // render thread all run at once.
    let runtime = tokio::runtime::Runtime::new()?;
    // bd-hxhnnlzs: hold a kernel scope for the whole session so
    // re-renders reuse warm Jupyter kernels. It drops after `block_on`
    // returns, outside the runtime, so kernels get the polite
    // `shutdown_request` path before the kill backstop.
    let _kernel_scope = quarto_core::engine::jupyter::kernel_scope();
    runtime.block_on(run_cli(args))
}

/// The terminal host of a session: OS signals stop it, its listening
/// event opens the browser, its ready event prints the banner, and a
/// boot-render abort exits the way `q2 render` does.
async fn run_cli(args: StaticArgs) -> Result<()> {
    // Installed before anything renders or binds, so a signal that
    // arrives the instant a client can connect is caught rather than
    // killing the process with the default disposition. During the boot
    // render it ends the session (`run_session` races the two).
    let mut shutdown = ShutdownSignal::install()?;
    let browser = args.browser.clone();
    let sink: EventSink = Arc::new(move |event| match event {
        // The browser is sent on its way before the first render: its
        // start-up overlaps the render, and the page it asks for waits
        // at the server until there is one.
        SessionEvent::Listening(listening) => {
            if listening.open_browser {
                spawn_browser_open_when_ready(
                    listening.host,
                    listening.port,
                    listening.url,
                    browser.clone(),
                );
            }
        }
        SessionEvent::Ready(ready) => print_banner(&ready),
        SessionEvent::Render(_) => {}
    });
    let stop = async move {
        shutdown.wait().await;
        println!("Received Ctrl-C, shutting down the static preview");
    };
    match run_session(args, sink, stop).await {
        Ok(()) => Ok(()),
        // Fails the way `q2 render` would: structured errors print and
        // exit 1, the rest surface through `main`.
        Err(SessionError::BootAbort { abort, args }) => Err(exit_with_abort(abort, &args)),
        Err(SessionError::Other(e)) => Err(e),
    }
}

fn print_banner(ready: &SessionReady) {
    println!();
    println!("  q2 preview --static");
    println!("  → {}", ready.url);
    println!("  Serving {}", ready.output_dir.display());
    if ready.watching {
        println!(
            "  Watching {} for changes (Ctrl-C to stop)",
            ready.project_dir.display()
        );
    } else {
        println!("  --no-watch: serving this render as is (Ctrl-C to stop)");
    }
    println!();
}

/// What a running session tells its host (the terminal, or `q2 lsp`'s
/// preview launcher; plan `2026-11-17-q2-vscode-extension.md` D-E).
#[derive(Debug, Clone)]
pub(crate) enum SessionEvent {
    /// The port is open and the first render is about to start. Nothing
    /// can be served yet: a request waits for [`Self::Ready`].
    Listening(SessionListening),
    /// The session serves pages: the first render finished. In a project
    /// that may be the render of one page, with the rest of the project
    /// still rendering; a request for a page of the rest waits for it.
    Ready(SessionReady),
    /// What the render loop also sends the browser over SSE.
    Render(ReloadEvent),
}

#[derive(Debug, Clone)]
pub(crate) struct SessionListening {
    pub host: String,
    pub port: u16,
    /// Where to send a browser now, before anyone knows which file the
    /// requested page renders to: the server answers it, once it does
    /// know, with a redirect to that page.
    pub url: String,
    /// Whether the flags and `_quarto.yml` ask for a browser tab. The
    /// session never opens one itself.
    pub open_browser: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct SessionReady {
    /// The page to open: `http://HOST:PORT/<page>`.
    pub url: String,
    pub host: String,
    pub port: u16,
    pub output_dir: PathBuf,
    pub project_dir: PathBuf,
    /// The project (or document) root the session serves.
    pub input: PathBuf,
    pub watching: bool,
    /// Every page rendered so far. Shared with the session, which adds
    /// to it: at [`SessionEvent::Ready`] it may hold one page.
    pub pages: PageIndex,
    /// Asks the session which page a source file is, rendering it first
    /// when asked to (bd-0eu69rf6). The HTTP route holds a clone.
    pub page_lookup: PageLookup,
}

/// Where a session's events go. Called from the session's tasks, never
/// while a lock the host might need is held.
pub(crate) type EventSink = Arc<dyn Fn(SessionEvent) + Send + Sync>;

/// Why a session ended other than by being stopped.
#[derive(Debug)]
pub(crate) enum SessionError {
    /// The boot render failed outright (no outputs to serve). The CLI
    /// host reports it with [`exit_with_abort`]; other hosts use
    /// [`RenderAbort::user_message`].
    BootAbort {
        abort: RenderAbort,
        args: RenderArgs,
    },
    Other(anyhow::Error),
}

impl From<anyhow::Error> for SessionError {
    fn from(e: anyhow::Error) -> Self {
        SessionError::Other(e)
    }
}

impl SessionError {
    /// A plain-text description for hosts without a terminal.
    pub(crate) fn plain_message(&self) -> String {
        match self {
            SessionError::BootAbort { abort, .. } => strip_ansi_escapes(
                &abort.user_message(&quarto_error_reporting::TextRenderOptions::plain()),
            ),
            SessionError::Other(e) => format!("{e:#}"),
        }
    }
}

/// The outcome of one render on the blocking thread.
enum RenderOutcome {
    Report(Box<RenderReport>),
    Abort(RenderAbort),
    /// The render thread panicked. The server keeps running; the
    /// message goes to the terminal and the browser panel.
    Panicked(String),
}

/// Run `render_once` on a blocking thread, presenting to the terminal
/// exactly as `q2 render` does. A [`FirstPage`] render that rendered its
/// one page is not presented: the render of the whole project follows
/// it and reports that page again, with everything else.
async fn render_blocking(args: RenderArgs) -> RenderOutcome {
    let join = tokio::task::spawn_blocking(move || {
        render_once(&args, &mut |report| {
            if !is_first_page_render(&args, report) {
                present_report(report, &args);
            }
        })
    });
    match join.await {
        Ok(Ok(report)) => RenderOutcome::Report(Box::new(report)),
        Ok(Err(abort)) => RenderOutcome::Abort(abort),
        Err(e) => {
            let message = match e.try_into_panic() {
                Ok(payload) => payload
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_else(|| "unknown panic payload".to_string()),
                Err(join_error) => join_error.to_string(),
            };
            RenderOutcome::Panicked(message)
        }
    }
}

/// Whether `report` is of a [`FirstPage`] render that chose one page
/// (and not the whole project, which it falls back to).
fn is_first_page_render(args: &RenderArgs, report: &RenderReport) -> bool {
    args.first_page.is_some() && matches!(report.target, RenderTarget::Subset { .. })
}

/// The page a [`FirstPage`] render wrote, if it wrote it.
fn first_page_output(args: &RenderArgs, report: &RenderReport) -> Option<PathBuf> {
    if !is_first_page_render(args, report) {
        return None;
    }
    let RenderTarget::Subset { targets, .. } = &report.target else {
        return None;
    };
    targets.first().and_then(|page| output_of(report, page))
}

/// Pages shown while the rest of the project was still rendering, with
/// the bytes each had when it was first shown. That render rewrites
/// every page; the browser is told to reload only if one it showed came
/// out different (a stale page of an earlier session, say). The page
/// rendered first comes out the same, so the usual session has no
/// reload at all.
#[derive(Default)]
struct SettleViews {
    outputs: BTreeSet<PathBuf>,
    shown: ContentTracker,
}

impl SettleViews {
    fn note(&mut self, output: &Path) {
        if self.outputs.insert(output.to_path_buf()) {
            self.shown.seed([output.to_path_buf()]);
        }
    }

    fn outputs(&self) -> impl Iterator<Item = &PathBuf> {
        self.outputs.iter()
    }

    /// Whether a noted page's bytes differ now from when it was noted.
    fn any_changed(&mut self) -> bool {
        self.outputs.iter().any(|output| self.shown.changed(output))
    }
}

/// The server, from the moment the port opens. Every way out of the
/// session goes through [`Self::signal`], by [`Self::shut_down`] or by
/// drop: a request waiting at the gate is released, the SSE streams end,
/// and the server stops. Without it a session that ended early would
/// leave its port open in a host that lives on (`q2 lsp`).
struct Serving {
    gate: SiteGate,
    hub: ReloadHub,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    server: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
}

impl Serving {
    fn signal(&mut self) {
        self.gate.close();
        self.hub.shutdown();
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }

    /// Stop serving and wait, within reason, for the server to finish
    /// the responses it owes.
    async fn shut_down(mut self) {
        self.signal();
        let Some(server) = self.server.take() else {
            return;
        };
        match tokio::time::timeout(Duration::from_secs(5), server).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => warn!(error = %e, "server error during shutdown"),
            Ok(Err(e)) => warn!(error = %e, "server task failed"),
            Err(_) => warn!("server did not finish shutting down within 5s; exiting anyway"),
        }
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        self.signal();
    }
}

/// The execution policy for the next render: nothing when the project
/// says `preview.engine: off`, otherwise exactly the pages viewed so far.
fn policy_for(executed: &BTreeSet<PathBuf>, engine_off: bool) -> ExecutionPolicy {
    if engine_off {
        ExecutionPolicy::None
    } else {
        ExecutionPolicy::Only(executed.clone())
    }
}

/// The action whose arguments a re-render is built from (F5b-D2, FR16): a
/// book that consolidates into one file (typst) re-renders whole whatever
/// changed, since one chapter alone is not the served output. Anything else
/// keeps the per-document re-render.
fn rerender_action(is_consolidating_book: bool, action: Action) -> Action {
    match action {
        Action::Subset(_) if is_consolidating_book => Action::Full,
        other => other,
    }
}

/// `RenderArgs` for one pass of the loop: `base` (`--to`, `-M`,
/// `--profile`) plus the whole target for a full render or the changed
/// inputs for a subset render, converted by [`rerender_action`].
fn render_args_for(
    action: &Action,
    full_input: &Path,
    base: &RenderArgs,
    is_consolidating_book: bool,
    execution_policy: ExecutionPolicy,
) -> RenderArgs {
    let inputs = match rerender_action(is_consolidating_book, action.clone()) {
        Action::Subset(paths) => paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        Action::Full | Action::Ignore => vec![full_input.to_string_lossy().into_owned()],
    };
    RenderArgs {
        inputs,
        execution_policy,
        ..base.clone()
    }
}

/// What the loop remembers from the last finished render.
struct LastRender {
    ctx: WatchContext,
    /// `(input, output)` pairs, for mapping a viewed page back to its
    /// source.
    outputs: Vec<(PathBuf, PathBuf)>,
    /// Inputs rendered inert because the policy excluded them.
    unexecuted: BTreeSet<PathBuf>,
    /// The project is a book whose resolved format consolidates into one
    /// file: a re-render is whole ([`rerender_action`]).
    consolidating_book: bool,
    /// The document, when the session previews a lone document rather
    /// than a project: no other file has a page in it.
    single_doc: Option<PathBuf>,
}

impl LastRender {
    fn from_report(report: &RenderReport) -> Self {
        Self {
            ctx: watch_context(report),
            outputs: report.outputs(),
            unexecuted: report.unexecuted_inputs(),
            consolidating_book: report.project_is_book
                && resolve_format(&report.project_format_key)
                    .is_ok_and(|f| format_consolidates_book(&f)),
            single_doc: match &report.target {
                RenderTarget::SingleDoc(doc) => Some(doc.clone()),
                _ => None,
            },
        }
    }

    /// The input whose output is `output`, if the last render wrote it.
    fn input_for_output(&self, output: &Path) -> Option<PathBuf> {
        self.outputs
            .iter()
            .find(|(_, o)| o == output)
            .map(|(i, _)| i.clone())
    }
}

/// The URL path of `input`'s output, relative to the served root
/// (`/posts/foo.html`), when this render produced one.
fn output_url_for(report: &RenderReport, input: &Path) -> Option<String> {
    output_of(report, input).and_then(|output| output_url(&report.output_dir, &output))
}

/// The output this render wrote for `input`, if any.
fn output_of(report: &RenderReport, input: &Path) -> Option<PathBuf> {
    report
        .outputs()
        .into_iter()
        .find(|(i, _)| i == input)
        .map(|(_, output)| output)
}

/// The URL path of `output` under `output_dir`, percent-encoded so a `#`
/// or `?` in a file name stays part of the path (`/posts/C%23.html`).
fn output_url(output_dir: &Path, output: &Path) -> Option<String> {
    output_rel(output_dir, output).map(|rel| format!("/{}", encode_path(&rel)))
}

/// `output` relative to the served root, with forward slashes.
fn output_rel(output_dir: &Path, output: &Path) -> Option<String> {
    let rel = output.strip_prefix(output_dir).ok()?;
    Some(
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// Inputs whose last render produced a PDF (plan 8.2). A TeX PDF build writes
/// its auxiliary files beside the input, and the watch policy ignores them by
/// name for exactly these inputs.
///
/// The render report carries no per-output format, so the test is the output's
/// `.pdf` extension. That also matches a Typst PDF; the extra rule is
/// harmless there, since Typst leaves no `.aux` or `.log` to ignore, and a
/// stray `.tex` beside a Typst input is not something a user edits for it.
fn tex_pdf_inputs(report: &RenderReport) -> BTreeSet<PathBuf> {
    report
        .outputs()
        .into_iter()
        .filter(|(_, out)| {
            out.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        })
        .map(|(input, _)| input)
        .collect()
}

fn watch_context(report: &RenderReport) -> WatchContext {
    WatchContext {
        project_dir: report.project_dir.clone(),
        output_dir: report.output_dir.clone(),
        inputs: report.inputs.iter().cloned().collect(),
        outputs: report.outputs().into_iter().map(|(_, o)| o).collect(),
        tex_pdf_inputs: tex_pdf_inputs(report),
    }
}

/// Ctrl-C, plus SIGTERM on unix and Ctrl-Break on Windows. Installed
/// with [`Self::install`] *before* the port opens, so a signal that
/// arrives the instant a client can connect is caught rather than
/// killing the process with the default disposition.
pub(crate) struct ShutdownSignal {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
    #[cfg(windows)]
    ctrl_c: tokio::signal::windows::CtrlC,
    #[cfg(windows)]
    ctrl_break: tokio::signal::windows::CtrlBreak,
}

impl ShutdownSignal {
    pub(crate) fn install() -> Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                interrupt: signal(SignalKind::interrupt()).context("installing SIGINT handler")?,
                terminate: signal(SignalKind::terminate()).context("installing SIGTERM handler")?,
            })
        }
        #[cfg(windows)]
        {
            Ok(Self {
                ctrl_c: tokio::signal::windows::ctrl_c().context("installing Ctrl-C handler")?,
                ctrl_break: tokio::signal::windows::ctrl_break()
                    .context("installing Ctrl-Break handler")?,
            })
        }
    }

    pub(crate) async fn wait(&mut self) {
        #[cfg(unix)]
        {
            tokio::select! {
                _ = self.interrupt.recv() => {}
                _ = self.terminate.recv() => {}
            }
        }
        #[cfg(windows)]
        {
            tokio::select! {
                _ = self.ctrl_c.recv() => {}
                _ = self.ctrl_break.recv() => {}
            }
        }
    }
}

/// What a session for the canonical `path` renders and serves.
///
/// A file inside a project previews the *project*, opened on that page
/// (Q1 `cmd.ts:362-390`): the whole site renders, so sidebars, listings
/// and cross-page links are all live. A directory, or a file with no
/// `_quarto.yml` above it, is rendered as given. `q2 lsp` keys its
/// sessions by this, so documents of one project share a session.
pub(crate) fn session_root(path: &Path, profile: &[String]) -> PathBuf {
    match path.parent() {
        Some(parent) if path.is_file() => {
            match find_project_root_upward(parent, &native_runtime_for(profile)) {
                Ok(Some(root)) => root,
                _ => path.to_path_buf(),
            }
        }
        _ => path.to_path_buf(),
    }
}

/// Each input's page in the last successful render (`/posts/a.html`),
/// shared with the host so it can hand out the URL of any page.
#[derive(Debug, Clone, Default)]
pub(crate) struct PageIndex(Arc<std::sync::RwLock<Vec<(PathBuf, String)>>>);

impl PageIndex {
    /// Merge `report`'s pages in. A subset re-render reports only the
    /// pages it wrote, so pages are replaced, never dropped.
    fn update(&self, report: &RenderReport) {
        let mut pages = self.0.write().unwrap_or_else(|e| e.into_inner());
        for (input, output) in report.outputs() {
            let Some(url) = output_url(&report.output_dir, &output) else {
                continue;
            };
            match pages.iter_mut().find(|(i, _)| *i == input) {
                Some(entry) => entry.1 = url,
                None => pages.push((input, url)),
            }
        }
    }

    /// The URL path of `input`'s page (`input` canonical).
    pub(crate) fn page_of(&self, input: &Path) -> Option<String> {
        self.0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(i, _)| i == input)
            .map(|(_, url)| url.clone())
    }
}

/// What the loop does with a page lookup it cannot answer from the index.
#[derive(Debug, PartialEq, Eq)]
enum LookupStep {
    Answer(PageAnswer),
    /// Render with this action, then answer.
    Render(Action),
}

/// The first step of a page lookup for the canonical `path`
/// (bd-0eu69rf6). `may_render` is the request's `wait`, and false in a
/// session that never re-renders. A rendered page is answered from the
/// index; what could never have a page here is refused without a render;
/// anything else renders with the action a change to `path` would cause,
/// so a lookup takes the same render path an edit does.
fn lookup_step(path: &Path, may_render: bool, pages: &PageIndex, last: &LastRender) -> LookupStep {
    if let Some(url) = pages.page_of(path) {
        return LookupStep::Answer(PageAnswer::rendered(url));
    }
    let not_an_input = LookupStep::Answer(PageAnswer::without_page(PageStatus::NotAnInput));
    if last.single_doc.as_deref().is_some_and(|doc| doc != path) {
        return not_an_input;
    }
    if !is_input_extension(path) || !path.is_file() {
        return not_an_input;
    }
    let action = classify(path, &last.ctx);
    if action == Action::Ignore {
        return not_an_input;
    }
    if !may_render {
        return LookupStep::Answer(PageAnswer::without_page(PageStatus::NoPage));
    }
    LookupStep::Render(action)
}

/// Answer `request` from what is rendered, or hand back the action that
/// renders its page; the reply then waits in `waiters` for the render
/// that runs it.
fn answer_lookup(
    request: PageRequest,
    watching: bool,
    pages: &PageIndex,
    last: &LastRender,
    waiters: &mut LookupWaiters,
) -> Option<Action> {
    // Canonical, to match the index and the watch context; a path that
    // does not resolve is not a file of ours.
    let path =
        quarto_system_runtime::canonicalize(&request.path).unwrap_or_else(|_| request.path.clone());
    match lookup_step(&path, request.wait && watching, pages, last) {
        LookupStep::Answer(answer) => {
            let _ = request.reply.send(answer);
            None
        }
        LookupStep::Render(action) => {
            info!(page = %path.display(), "rendering a page a lookup asked for");
            waiters.pending.push((path, request.reply));
            Some(action)
        }
    }
}

/// Lookups waiting for a render: those whose action is in `pending`, and
/// those whose action is the render in flight. A lookup only rides on a
/// render that *started* after it arrived, so the render it is answered
/// from includes its file.
#[derive(Default)]
struct LookupWaiters {
    pending: Vec<(PathBuf, tokio::sync::oneshot::Sender<PageAnswer>)>,
    in_flight: Vec<(PathBuf, tokio::sync::oneshot::Sender<PageAnswer>)>,
}

impl LookupWaiters {
    /// A render just started from `pending`: its waiters ride on it.
    fn started(&mut self) {
        self.in_flight.append(&mut self.pending);
    }

    /// The render in flight finished (`failed` when it aborted, panicked
    /// or reported errors). A page in the index answers; otherwise a
    /// failed render explains the absence, and a clean one means the file
    /// did not become a page of the project (excluded from it).
    fn finished(&mut self, pages: &PageIndex, failed: bool) {
        for (path, reply) in self.in_flight.drain(..) {
            let answer = match pages.page_of(&path) {
                Some(url) => PageAnswer::rendered(url),
                None if failed => PageAnswer::without_page(PageStatus::RenderFailed),
                None => PageAnswer::without_page(PageStatus::NotAnInput),
            };
            let _ = reply.send(answer);
        }
    }
}

/// Record one of the session's latencies as a [`perf_steps`] step, and
/// print it at once under `QUARTO_PERF_STATS=1`: a preview ends with
/// Ctrl-C, so there is no end-of-command moment to print it at.
///
/// [`perf_steps`]: quarto_core::project::perf_steps
fn record_latency(step: &'static str, label: &str, since: std::time::Instant) {
    record_latency_value(step, label, since.elapsed());
}

fn record_latency_value(step: &'static str, label: &str, elapsed: Duration) {
    quarto_core::project::perf_steps::record_step(
        step,
        u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX),
    );
    if std::env::var_os("QUARTO_PERF_STATS").is_some_and(|v| v == "1") {
        eprintln!("perf.preview {label}={}", elapsed.as_millis());
    }
}

/// Run one static-preview session until `stop` resolves: listen, render
/// the first page, serve, render the rest, watch and re-render (the
/// module docs have the order and why). Host-agnostic: it writes nothing to
/// stdout, never exits the process and installs no signal handlers;
/// everything a host needs arrives through `sink`.
pub(crate) async fn run_session(
    args: StaticArgs,
    sink: EventSink,
    stop: impl std::future::Future<Output = ()>,
) -> std::result::Result<(), SessionError> {
    let mut stop = std::pin::pin!(stop);
    // Time to ready and to the first page are measured from here: what
    // the user waits through after typing the command, less process
    // start-up.
    let session_start = std::time::Instant::now();
    let raw = args
        .path
        .clone()
        .unwrap_or_else(|| std::env::current_dir().expect("cwd"));
    let path = quarto_system_runtime::canonicalize(&raw)
        .with_context(|| format!("resolving {}", raw.display()))?;

    // Pages are served before the website search index is built: every
    // render leaves its search job with the indexer, which runs it
    // behind the session (bd-static-first-page-rgtdljr8).
    let mut indexer = SearchIndexer::new();
    let base_args = RenderArgs {
        deferred_search: Some(indexer.slot()),
        ..args.base_render_args()
    };
    let full_input = session_root(&path, &args.profile);

    // The resolved format decides whether this can be served, before any
    // render happens, so an epub project is refused without first
    // producing an epub.
    check_servable(&full_input, &base_args)?;

    let profile = cli_selection(&args.profile);
    // `preview.engine: off` (the hub preview's knob, shared here) turns
    // lazy execution off entirely: code cells stay inert.
    let policy_root = if full_input.is_dir() {
        full_input.clone()
    } else {
        full_input
            .parent()
            .map_or_else(|| full_input.clone(), Path::to_path_buf)
    };
    // `-M 'preview: {engine: off}'` wins over `_quarto.yml`, as in the live preview; an unknown
    // value is refused before anything is served.
    let project_policy =
        read_engine_policy_from_project(&policy_root, &native_runtime_for(&args.profile), profile);
    let overlay =
        metadata_flag::parse_metadata_flags(&base_args.metadata).map_err(|e| anyhow::anyhow!(e))?;
    let engine_off = engine_policy_with_overlay(project_policy, overlay.as_ref())
        .map_err(|e| anyhow::anyhow!(e))?
        == EnginePolicy::Off;
    // Q1's `project: preview:` keys are the defaults; CLI flags win
    // (plan Phase 4). `--no-watch` / `--no-navigate` / `--no-browser`
    // only ever turn things off, so a config `false` cannot be undone
    // from the command line — the same shape as Q1's flags.
    let defaults = read_static_preview_defaults_from_project(
        &policy_root,
        &native_runtime_for(&args.profile),
        profile,
    );
    for key in &defaults.unsupported {
        eprintln!(
            "warning: `project.preview.{key}` in _quarto.yml is not supported by \
             q2 preview --static and was ignored"
        );
    }
    let host = args
        .host
        .clone()
        .or_else(|| defaults.host.clone())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let open_browser =
        !args.no_browser && (args.browser.is_some() || defaults.browser.unwrap_or(true));
    let watching = !args.no_watch && defaults.watch_inputs.unwrap_or(true);
    let navigate = !args.no_navigate && defaults.navigate.unwrap_or(true);
    // Pages the user has viewed; the only ones that execute code.
    let mut executed: BTreeSet<PathBuf> = BTreeSet::new();

    // ── Server, before anything renders ────────────────────────────
    // Bind first, announce second: the listener is ours, so there is no
    // probe-then-rebind gap for another process to slip into (the
    // hub-mode preview has to probe because the hub binds internally).
    // Nothing is served until the gate opens, below.
    let requested_port = args.port.or(defaults.port).unwrap_or(0);
    let listener = match tokio::net::TcpListener::bind((host.as_str(), requested_port)).await {
        Ok(listener) => listener,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            return Err(anyhow::anyhow!(
                "port {requested_port} on {host} is already in use; pass --port 0 to let the OS \
             pick a free port, or omit --port for the default behaviour"
            )
            .into());
        }
        Err(e) => {
            return Err(anyhow::Error::from(e)
                .context(format!("binding {host}:{requested_port}"))
                .into());
        }
    };
    let port = listener
        .local_addr()
        .context("local_addr of the bound listener")?
        .port();
    let hub = ReloadHub::new();
    let gate = SiteGate::new();
    let pages = PageIndex::default();
    let (page_tx, mut page_rx) = tokio::sync::mpsc::channel::<PathBuf>(64);
    let (lookup_tx, mut lookup_rx) = tokio::sync::mpsc::channel::<PageRequest>(64);
    let page_lookup = PageLookup::new(lookup_tx);
    let router = build_router(
        StaticServerConfig {
            // The gate supplies both, once the first render reports.
            root: PathBuf::new(),
            default_file: None,
            page_requests: Some(page_tx),
            pdfjs: quarto_preview::embedded_pdfjs_tree(),
            page_lookup: Some(page_lookup.clone()),
            search_gate: Some(indexer.gate()),
            site_gate: Some(gate.clone()),
        },
        hub.clone(),
    );
    let (stop_server_tx, stop_server_rx) = tokio::sync::oneshot::channel::<()>();
    let serving = Serving {
        gate: gate.clone(),
        hub: hub.clone(),
        stop: Some(stop_server_tx),
        server: Some(tokio::spawn(serve(router, listener, async move {
            let _ = stop_server_rx.await;
        }))),
    };
    record_latency("preview.listening", "listening_ms", session_start);
    info!(%host, port, "q2 preview --static is listening; rendering the first page");
    sink(SessionEvent::Listening(SessionListening {
        host: host.clone(),
        port,
        url: format!("http://{host}:{port}{OPEN_PATH}"),
        open_browser,
    }));

    // ── First render ───────────────────────────────────────────────
    // Of a project: the one page the browser is about to ask for, when
    // the render finds one worth rendering alone (`FirstPage`); the rest
    // of the project then renders behind it, as the loop's first pass.
    // Otherwise, and for a single document: everything.
    let mut boot_args = RenderArgs {
        first_page: Some(FirstPage {
            requested: path.is_file().then(|| path.clone()),
        }),
        ..render_args_for(
            &Action::Full,
            &full_input,
            &base_args,
            false,
            policy_for(&executed, engine_off),
        )
    };
    let (report, first_page) = loop {
        let outcome = tokio::select! {
            outcome = render_blocking(boot_args.clone()) => outcome,
            // Stopped mid-boot: the render thread finishes on its own; its
            // output is left as is.
            () = &mut stop => return Ok(()),
        };
        let report = match outcome {
            RenderOutcome::Report(report) => *report,
            RenderOutcome::Abort(abort) => {
                // A browser tab opened ahead of this render is waiting
                // at the gate: it is told why no page is coming.
                gate.fail(strip_ansi_escapes(
                    &abort.user_message(&quarto_error_reporting::TextRenderOptions::plain()),
                ));
                serving.shut_down().await;
                return Err(SessionError::BootAbort {
                    abort,
                    args: boot_args,
                });
            }
            RenderOutcome::Panicked(message) => {
                return Err(anyhow::anyhow!("render panicked: {message}").into());
            }
        };
        let first_page = first_page_output(&boot_args, &report);
        if first_page.is_none() && is_first_page_render(&boot_args, &report) {
            // The one page did not render. There is nothing to show
            // ahead of the project, and the whole render says why.
            debug!("the first page did not render; rendering the whole project");
            boot_args.first_page = None;
            continue;
        }
        break (report, first_page);
    };
    // `Some`: one page is rendered and the rest of the project is not.
    let mut settle = first_page.as_ref().map(|page| {
        // The page the browser opens on is shown, as far as what
        // follows is concerned, before it loads. Nothing is rendering,
        // so these are the bytes it will get.
        let mut views = SettleViews::default();
        views.note(page);
        views
    });
    // A first-page render leaves the search index to the render of the
    // whole project that follows it.
    if settle.is_none() {
        indexer.after_render(true);
        if report.exit_nonzero {
            // Per-page failures are not fatal: the pages that rendered are
            // served and the browser panel shows the diagnostics (plan
            // § Error handling matrix, Q5).
            warn!("the initial render reported errors; serving what rendered");
        }
    }

    // ── Watcher and signals, before anything is served ─────────────
    // Order matters: the gate opens last. A client that gets a page may
    // edit a file at once, and macOS FSEvents only reports changes made
    // after the stream exists; likewise a Ctrl-C right after connecting
    // must find its handler installed.
    let mut watcher = if watching {
        Some(start_watcher(&report, &args.profile)?)
    } else {
        None
    };
    // Events are not edits: a render reading a file raises one on Linux
    // (`notify` subscribes to inotify OPEN), and editors touch files
    // without changing them. Seed with every input of the project (the
    // report lists them all, whatever it rendered) so that no render's
    // own reads trigger a re-render. Seeding is part of the
    // before-anything-is-served setup: an edit that lands before the
    // seed would become the baseline, and its event would then compare
    // equal and be dropped (bd-tp0yym04).
    let mut tracker = ContentTracker::default();
    tracker.seed(
        report
            .inputs
            .iter()
            .chain(report.config_sources.iter())
            .cloned(),
    );

    // ── Open the gate ──────────────────────────────────────────────
    // Where the browser lands: the requested page's output when a file
    // was named, else the root (which serves index.html or, failing
    // that, redirects to the first rendered page).
    let requested_page = if path.is_file() {
        output_of(&report, &path).and_then(|output| output_rel(&report.output_dir, &output))
    } else {
        None
    };
    let first_output = report
        .outputs()
        .first()
        .and_then(|(_, o)| output_rel(&report.output_dir, o));
    let landing_page = requested_page.clone().filter(|p| p != "index.html");
    record_failure(&hub, &report);
    pages.update(&report);
    let url = format!(
        "http://{host}:{port}/{}",
        landing_page.as_deref().map(encode_path).unwrap_or_default()
    );
    info!(%url, "starting q2 preview --static server");
    // The render loop's browser events, for the host too. Subscribed
    // before the first render of the loop can start; ends when the hub's
    // last sender drops at shutdown.
    let mut render_events = hub.subscribe();
    // Tell tools that hold a source file and no LSP connection where this
    // session is (bd-0eu69rf6). A project that cannot be written to only
    // loses the advertisement.
    let advert = SessionAdvert {
        version: ADVERT_VERSION,
        pid: std::process::id(),
        host: host.clone(),
        port,
        url: url.clone(),
        root: quarto_util::to_forward_slashes(&full_input),
        format: args.to.clone(),
        page_lookup: PAGE_PATH.to_string(),
    };
    if let Err(e) = advert.write(&report.project_dir) {
        warn!(error = %e, "could not advertise the session under .quarto/preview/");
    }
    let forward_sink = sink.clone();
    let forwarder = tokio::spawn(async move {
        loop {
            match render_events.recv().await {
                Ok(event) => forward_sink(SessionEvent::Render(event)),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    gate.serve(
        ServedSite {
            root: report.output_dir.clone(),
            requested_page: landing_page,
            default_file: requested_page.clone().or(first_output),
        },
        settle.is_some(),
    );
    record_latency("preview.ready", "ready_ms", session_start);
    sink(SessionEvent::Ready(SessionReady {
        url: url.clone(),
        host: host.clone(),
        port,
        output_dir: report.output_dir.clone(),
        project_dir: report.project_dir.clone(),
        input: full_input.clone(),
        watching,
        pages: pages.clone(),
        page_lookup,
    }));

    // ── Loop ───────────────────────────────────────────────────────
    let mut last = LastRender::from_report(&report);
    let mut pending = Action::Ignore;
    let mut in_flight: Option<Action> = None;
    let (done_tx, mut done_rx) = tokio::sync::mpsc::channel::<(Action, RenderOutcome)>(1);
    let mut waiters = LookupWaiters::default();
    let mut first_page_seen = false;
    // Lookups that arrived while the rest of the project was rendering:
    // answered once it has, from the whole project.
    let mut settle_lookups: Vec<PageRequest> = Vec::new();

    if settle.is_some() {
        // The rest of the project, behind the page that is being
        // served. Not announced to the browser as a re-render: it is
        // the end of start-up, and the page on show does not change.
        info!("rendering the rest of the project");
        in_flight = Some(Action::Full);
        let args = render_args_for(
            &Action::Full,
            &full_input,
            &base_args,
            last.consolidating_book,
            policy_for(&executed, engine_off),
        );
        let done_tx = done_tx.clone();
        tokio::spawn(async move {
            let outcome = render_blocking(args).await;
            let _ = done_tx.send((Action::Full, outcome)).await;
        });
    }
    // The page the browser opens on counts as viewed before it loads:
    // when it has code, its execution starts now, and the browser
    // either gets the executed page or an inert one plus a reload.
    // (With the project still rendering, that waits for it: see the
    // end of that render, below.)
    if settle.is_none()
        && !engine_off
        && let Some(page) = &requested_page
        && let Some(input) = last.input_for_output(&report.output_dir.join(page))
        && last.unexecuted.contains(&input)
    {
        executed.insert(input.clone());
        pending = Action::Subset(BTreeSet::from([input]));
    }
    if pending != Action::Ignore {
        start_render(
            &mut pending,
            &mut in_flight,
            &full_input,
            &base_args,
            last.consolidating_book,
            policy_for(&executed, engine_off),
            &hub,
            &done_tx,
        );
    }

    loop {
        tokio::select! {
            () = &mut stop => break,
            Some(output) = page_rx.recv() => {
                if !first_page_seen {
                    first_page_seen = true;
                    record_latency("preview.first_page", "first_page_ms", session_start);
                }
                if let Some(views) = &mut settle {
                    views.note(&output);
                }
                // First view of a page the last render left inert: it
                // joins the executed set and re-renders. Anything else
                // (no code, already executed, unknown output) is free.
                let Some(input) = last.input_for_output(&output) else { continue };
                if engine_off || !last.unexecuted.contains(&input) {
                    continue;
                }
                info!(page = %input.display(), "first view of a page with code; executing it");
                executed.insert(input.clone());
                pending = std::mem::replace(&mut pending, Action::Ignore)
                    .merge(Action::Subset(BTreeSet::from([input])));
                if in_flight.is_none() {
                    start_render(
                        &mut pending,
                        &mut in_flight,
                        &full_input,
                        &base_args,
            last.consolidating_book,
                        policy_for(&executed, engine_off),
                        &hub,
                        &done_tx,
                    );
                    waiters.started();
                }
            }
            event = watcher_recv(&mut watcher) => {
                let Some(WatchEvent::Modified(changed)) = event else {
                    // The watcher stopped; keep serving without it.
                    warn!("filesystem watcher stopped; further edits will not re-render");
                    watcher = None;
                    continue;
                };
                let action = classify(&changed, &last.ctx);
                if action == Action::Ignore {
                    continue;
                }
                if !tracker.changed(&changed) {
                    debug!(path = %changed.display(), "event without a content change; ignored");
                    continue;
                }
                // Mid-render, a `Full` from a path that is neither an
                // input nor config is presumed to be the render's own
                // write (an engine cache, a sidecar in an unexpected
                // place). Inputs and config are never dropped.
                if in_flight.is_some()
                    && action == Action::Full
                    && !last.ctx.inputs.contains(&changed)
                    && !is_input_extension(&changed)
                    && !is_config_like(&changed)
                {
                    debug!(path = %changed.display(), "dropping change that arrived mid-render");
                    continue;
                }
                debug!(path = %changed.display(), ?action, "change classified");
                pending = std::mem::replace(&mut pending, Action::Ignore).merge(action);
                if in_flight.is_none() {
                    start_render(
                        &mut pending,
                        &mut in_flight,
                        &full_input,
                        &base_args,
            last.consolidating_book,
                        policy_for(&executed, engine_off),
                        &hub,
                        &done_tx,
                    );
                    waiters.started();
                }
            }
            Some(request) = lookup_rx.recv() => {
                if settle.is_some() {
                    // One page is rendered; which pages the project has
                    // is known when the rest is.
                    settle_lookups.push(request);
                    continue;
                }
                if let Some(action) = answer_lookup(request, watching, &pages, &last, &mut waiters) {
                    pending = std::mem::replace(&mut pending, Action::Ignore).merge(action);
                    if in_flight.is_none() {
                        start_render(
                            &mut pending,
                            &mut in_flight,
                            &full_input,
                            &base_args,
                            last.consolidating_book,
                            policy_for(&executed, engine_off),
                            &hub,
                            &done_tx,
                        );
                        waiters.started();
                    }
                }
            }
            ok = indexer.job_ended() => {
                if ok {
                    hub.send(ReloadEvent::SearchIndex);
                }
                indexer.after_job(ok);
            }
            Some((ran, outcome)) = done_rx.recv() => {
                in_flight = None;
                let failed = match &outcome {
                    RenderOutcome::Report(report) => report.exit_nonzero,
                    RenderOutcome::Abort(_) | RenderOutcome::Panicked(_) => true,
                };
                if let Some(mut views) = settle.take() {
                    // The rest of the project is rendered: start-up is
                    // over. Views the server reported and the loop has
                    // not yet read belong to it.
                    while let Ok(output) = page_rx.try_recv() {
                        if !first_page_seen {
                            first_page_seen = true;
                            record_latency("preview.first_page", "first_page_ms", session_start);
                        }
                        views.note(&output);
                    }
                    // As after a first render of the whole project: its
                    // index is built even if pages failed.
                    indexer.after_render(matches!(outcome, RenderOutcome::Report(_)));
                    let reload = match outcome {
                        RenderOutcome::Report(report) => {
                            if report.exit_nonzero {
                                warn!("the initial render reported errors; serving what rendered");
                            }
                            record_failure(&hub, &report);
                            pages.update(&report);
                            last = LastRender::from_report(&report);
                            views.any_changed()
                        }
                        // Reported as a failed re-render is, to the
                        // terminal and the browser. The page rendered
                        // first is still served.
                        failure => {
                            finish_render(&ran, failure, navigate, &hub, &pages, &mut last);
                            false
                        }
                    };
                    record_latency("preview.settled", "settled_ms", session_start);
                    // A request waiting for a page of the rest gets it
                    // now, or its 404.
                    gate.settled();
                    // Pages shown meanwhile were shown inert, and the
                    // render that could say which of them have code had
                    // not run: they execute now.
                    if !engine_off {
                        let viewed: BTreeSet<PathBuf> = views
                            .outputs()
                            .filter_map(|output| last.input_for_output(output))
                            .filter(|input| last.unexecuted.contains(input))
                            .filter(|input| executed.insert(input.clone()))
                            .collect();
                        if !viewed.is_empty() {
                            pending = std::mem::replace(&mut pending, Action::Ignore)
                                .merge(Action::Subset(viewed));
                        }
                    }
                    if reload {
                        info!("a page on show changed in the full render; reloading");
                        hub.send(ReloadEvent::Reload { target: None });
                    }
                    for request in settle_lookups.drain(..) {
                        if let Some(action) =
                            answer_lookup(request, watching, &pages, &last, &mut waiters)
                        {
                            pending =
                                std::mem::replace(&mut pending, Action::Ignore).merge(action);
                        }
                    }
                } else {
                    // Before the browser hears of the render, so that by
                    // the time a reload is visible the search job it left
                    // has been queued or dropped.
                    match &outcome {
                        RenderOutcome::Report(report) if report.exit_nonzero => {
                            indexer.after_failed_render();
                        }
                        RenderOutcome::Report(_) => indexer.after_render(true),
                        RenderOutcome::Abort(_) | RenderOutcome::Panicked(_) => {
                            indexer.after_render(false);
                        }
                    }
                    finish_render(&ran, outcome, navigate, &hub, &pages, &mut last);
                    waiters.finished(&pages, failed);
                }
                if pending != Action::Ignore {
                    start_render(
                        &mut pending,
                        &mut in_flight,
                        &full_input,
                        &base_args,
            last.consolidating_book,
                        policy_for(&executed, engine_off),
                        &hub,
                        &done_tx,
                    );
                    waiters.started();
                }
            }
        }
    }

    // ── Shutdown ───────────────────────────────────────────────────
    if let Err(e) = advert.remove_if_ours(&report.project_dir) {
        warn!(error = %e, "could not remove the session's advertisement");
    }
    drop(watcher);
    forwarder.abort();
    serving.shut_down().await;
    if in_flight.is_some() {
        info!("a render was still running; its output is left as is");
    }
    Ok(())
}

/// Receive from the watcher, or wait forever when there is none
/// (`--no-watch`, or the watcher stopped).
async fn watcher_recv(watcher: &mut Option<FileWatcher>) -> Option<WatchEvent> {
    match watcher.as_mut() {
        Some(w) => w.recv().await,
        None => std::future::pending().await,
    }
}

/// Project mode watches the project root recursively (the policy
/// excludes the output and generated directories). A single document
/// outside a project watches the file plus its include / image closure,
/// non-recursively — the same allow-list the hub preview uses.
fn start_watcher(report: &RenderReport, profile: &[String]) -> Result<FileWatcher> {
    let mut config = WatchConfig::with_filter(WatchFilter::All);
    if let RenderTarget::SingleDoc(input) = &report.target {
        let root = report.project_dir.clone();
        let rel = input.strip_prefix(&root).map_or_else(
            |_| PathBuf::from(input.file_name().unwrap_or_default()),
            Path::to_path_buf,
        );
        let deps = quarto_preview::config::resolve_single_file_deps(
            &root,
            &rel,
            Arc::new(native_runtime_for(profile)),
        );
        config.single_file = Some(input.clone());
        config.single_file_deps = deps
            .qmd_files
            .iter()
            .chain(deps.binary_files.iter())
            .map(|d| root.join(d))
            .collect();
    }
    FileWatcher::new(&report.project_dir, config)
        .map_err(|e| anyhow::anyhow!("starting the filesystem watcher: {e}"))
}

/// Take the pending action and run it on the blocking thread.
fn start_render(
    pending: &mut Action,
    in_flight: &mut Option<Action>,
    full_input: &Path,
    base: &RenderArgs,
    is_consolidating_book: bool,
    execution_policy: ExecutionPolicy,
    hub: &ReloadHub,
    done_tx: &tokio::sync::mpsc::Sender<(Action, RenderOutcome)>,
) {
    let action = std::mem::replace(pending, Action::Ignore);
    let args = render_args_for(
        &action,
        full_input,
        base,
        is_consolidating_book,
        execution_policy,
    );
    // Logged as what will render; `in_flight` keeps the original action.
    match &rerender_action(is_consolidating_book, action.clone()) {
        Action::Subset(paths) => {
            let names: BTreeSet<String> = paths
                .iter()
                .map(|p| {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            info!(changed = ?names, "re-rendering changed inputs");
        }
        _ => info!("re-rendering the whole project"),
    }
    hub.send(ReloadEvent::RenderStart);
    *in_flight = Some(action.clone());
    let done_tx = done_tx.clone();
    tokio::spawn(async move {
        let outcome = render_blocking(args).await;
        let _ = done_tx.send((action, outcome)).await;
    });
}

/// Tell the server what to show at `/` when there is nothing to serve: the
/// diagnostics of a render that wrote no output (F5b-D3), cleared by one
/// that did.
fn record_failure(hub: &ReloadHub, report: &RenderReport) {
    if !report.outputs().is_empty() {
        hub.set_failure(None);
        return;
    }
    let text = report.diagnostics_text(quarto_util::output_style::StreamStyle::PLAIN);
    hub.set_failure(Some(if text.trim().is_empty() {
        "The render produced no output.".to_string()
    } else {
        text
    }));
}

/// Broadcast a finished render's result and refresh the loop's
/// snapshot of the last render.
fn finish_render(
    ran: &Action,
    outcome: RenderOutcome,
    navigate: bool,
    hub: &ReloadHub,
    pages: &PageIndex,
    last: &mut LastRender,
) {
    match outcome {
        RenderOutcome::Report(report) => {
            let counts = report.diagnostic_counts();
            let ok = !report.exit_nonzero;
            hub.send(ReloadEvent::RenderStop {
                ok,
                errors: counts.errors,
                warnings: counts.warnings,
                text: report.diagnostics_text(quarto_util::output_style::StreamStyle::PLAIN),
            });
            if ok {
                let target = match ran {
                    Action::Subset(paths) if navigate && paths.len() == 1 => paths
                        .iter()
                        .next()
                        .and_then(|input| output_url_for(&report, input)),
                    _ => None,
                };
                hub.send(ReloadEvent::Reload { target });
            }
            record_failure(hub, &report);
            pages.update(&report);
            *last = LastRender::from_report(&report);
        }
        RenderOutcome::Abort(abort) => {
            eprintln!(
                "{}",
                abort.user_message(&crate::commands::terminal_style::stderr_text_options())
            );
            // The browser gets the plain form. Still sanitized: an
            // `Other` abort can quote external tool output (a pandoc or
            // engine error) that carries its own escapes.
            let message = strip_ansi_escapes(
                &abort.user_message(&quarto_error_reporting::TextRenderOptions::plain()),
            );
            hub.set_failure(Some(message.clone()));
            hub.send(ReloadEvent::RenderStop {
                ok: false,
                errors: 1,
                warnings: 0,
                text: message,
            });
        }
        RenderOutcome::Panicked(message) => {
            eprintln!("Error: the render panicked: {message}");
            hub.set_failure(Some(format!("The render panicked: {message}")));
            hub.send(ReloadEvent::RenderStop {
                ok: false,
                errors: 1,
                warnings: 0,
                text: format!("The render panicked: {message}"),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, body: &str) {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    /// A project root (canonical) with the given `_quarto.yml`.
    fn project(yml: &str) -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::TempDir::new().unwrap();
        let root = temp.path().canonicalize().unwrap();
        write(&root, "_quarto.yml", yml);
        write(&root, "index.qmd", "# Home\n");
        (temp, root)
    }

    fn base(to: Option<&str>, metadata: &[&str], profile: &[&str]) -> RenderArgs {
        RenderArgs {
            to: to.map(str::to_string),
            metadata: metadata.iter().map(|s| s.to_string()).collect(),
            profile: profile.iter().map(|s| s.to_string()).collect(),
            ..RenderArgs::default()
        }
    }

    fn http_get(port: u16, path: &str) -> String {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET {path} HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    /// The session API without a terminal (bd-y723xoye): events reach the
    /// sink, the server serves, an edit re-renders, and `stop` ends it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_reports_ready_and_render_events_and_stops() {
        let (_temp, root) = project("project:\n  type: default\n");
        let events: Arc<std::sync::Mutex<Vec<SessionEvent>>> = Arc::default();
        let seen = events.clone();
        let sink: EventSink = Arc::new(move |e| seen.lock().unwrap().push(e));
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let args = StaticArgs {
            path: Some(root.join("index.qmd")),
            port: Some(0),
            host: None,
            no_browser: true,
            browser: None,
            no_watch: false,
            no_navigate: false,
            to: None,
            metadata: Vec::new(),
            profile: Vec::new(),
        };
        let session = tokio::spawn(run_session(args, sink, async move {
            let _ = stop_rx.await;
        }));

        let wait_for = |pred: &dyn Fn(&SessionEvent) -> bool| {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            loop {
                if let Some(e) = events.lock().unwrap().iter().find(|e| pred(e)) {
                    return e.clone();
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "timed out waiting for an event"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let SessionEvent::Ready(ready) = wait_for(&|e| matches!(e, SessionEvent::Ready(_))) else {
            unreachable!()
        };
        assert_eq!(ready.input, root);
        assert!(ready.watching);
        let port = ready.port;
        let page = tokio::task::spawn_blocking(move || http_get(port, "/index.html"))
            .await
            .unwrap();
        assert!(page.contains("Home"), "{page}");

        write(&root, "index.qmd", "# Home again\n");
        wait_for(&|e| matches!(e, SessionEvent::Render(ReloadEvent::Reload { .. })));

        stop_tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(30), session)
            .await
            .expect("the session stops")
            .unwrap()
            .expect("a clean stop");
    }

    /// A running session for the page-lookup tests (bd-0eu69rf6): its
    /// ready event, and what stops it.
    struct LookupSession {
        ready: SessionReady,
        stop: Option<tokio::sync::oneshot::Sender<()>>,
        task: tokio::task::JoinHandle<std::result::Result<(), SessionError>>,
    }

    impl LookupSession {
        async fn start(path: PathBuf, no_watch: bool) -> Self {
            let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<SessionReady>();
            let ready_tx = std::sync::Mutex::new(Some(ready_tx));
            let sink: EventSink = Arc::new(move |e| {
                if let SessionEvent::Ready(ready) = e
                    && let Some(tx) = ready_tx.lock().unwrap().take()
                {
                    let _ = tx.send(ready);
                }
            });
            let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
            let args = StaticArgs {
                path: Some(path),
                port: Some(0),
                host: None,
                no_browser: true,
                browser: None,
                no_watch,
                no_navigate: false,
                to: None,
                metadata: Vec::new(),
                profile: Vec::new(),
            };
            let task = tokio::spawn(run_session(args, sink, async move {
                let _ = stop_rx.await;
            }));
            let ready = tokio::time::timeout(Duration::from_secs(60), ready_rx)
                .await
                .expect("the session becomes ready")
                .expect("the session reports ready");
            Self {
                ready,
                stop: Some(stop_tx),
                task,
            }
        }

        async fn ask(&self, path: &Path, wait: bool) -> PageAnswer {
            self.ready
                .page_lookup
                .ask(path.to_path_buf(), wait)
                .await
                .expect("the session answers")
        }

        async fn stop(mut self) {
            let _ = self.stop.take().unwrap().send(());
            tokio::time::timeout(Duration::from_secs(30), self.task)
                .await
                .expect("the session stops")
                .unwrap()
                .expect("a clean stop");
        }
    }

    /// Phase 0 of bd-static-first-page-rgtdljr8: the two latencies the
    /// work is judged by are recorded as steps, once each. A second page
    /// view is not a second "first page".
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_records_time_to_ready_and_to_the_first_page_view() {
        use quarto_core::project::perf_steps::step_stats;
        let calls = |name: &str| {
            step_stats()
                .iter()
                .find(|s| s.name == name)
                .map_or(0, |s| s.calls)
        };
        let (_temp, root) = project("project:\n  type: default\n");
        let session = LookupSession::start(root.clone(), true).await;
        assert_eq!(calls("preview.ready"), 1);
        assert_eq!(calls("preview.first_page"), 0, "nothing was requested yet");

        let port = session.ready.port;
        for _ in 0..2 {
            let page = tokio::task::spawn_blocking(move || http_get(port, "/index.html"))
                .await
                .unwrap();
            assert!(page.contains("Home"), "{page}");
        }
        // The view reaches the session loop through a channel.
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while calls("preview.first_page") == 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "the first page view was never recorded"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        session.stop().await;
        assert_eq!(calls("preview.first_page"), 1);
        assert_eq!(calls("preview.ready"), 1);
    }

    // ── Phases 2 and 3 of bd-static-first-page-rgtdljr8 ────────────

    /// Every event a session sent, and what stops it.
    struct Recorded {
        events: Arc<std::sync::Mutex<Vec<SessionEvent>>>,
        stop: Option<tokio::sync::oneshot::Sender<()>>,
        task: tokio::task::JoinHandle<std::result::Result<(), SessionError>>,
    }

    impl Recorded {
        fn start(path: PathBuf) -> Self {
            let events: Arc<std::sync::Mutex<Vec<SessionEvent>>> = Arc::default();
            let seen = events.clone();
            let sink: EventSink = Arc::new(move |e| seen.lock().unwrap().push(e));
            let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
            let args = StaticArgs {
                path: Some(path),
                port: Some(0),
                host: None,
                no_browser: true,
                browser: None,
                no_watch: false,
                no_navigate: false,
                to: None,
                metadata: Vec::new(),
                profile: Vec::new(),
            };
            let task = tokio::spawn(run_session(args, sink, async move {
                let _ = stop_rx.await;
            }));
            Self {
                events,
                stop: Some(stop_tx),
                task,
            }
        }

        fn events(&self) -> Vec<SessionEvent> {
            self.events.lock().unwrap().clone()
        }

        /// The first event `pick` accepts, waiting for it.
        async fn wait_for<T>(&self, what: &str, pick: impl Fn(&SessionEvent) -> Option<T>) -> T {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            loop {
                if let Some(found) = self.events().iter().find_map(&pick) {
                    return found;
                }
                assert!(std::time::Instant::now() < deadline, "timed out: {what}");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }

        async fn listening(&self) -> SessionListening {
            self.wait_for("listening", |e| match e {
                SessionEvent::Listening(l) => Some(l.clone()),
                _ => None,
            })
            .await
        }

        async fn ready(&self) -> SessionReady {
            self.wait_for("ready", |e| match e {
                SessionEvent::Ready(r) => Some(r.clone()),
                _ => None,
            })
            .await
        }

        async fn stop(mut self) {
            let _ = self.stop.take().unwrap().send(());
            tokio::time::timeout(Duration::from_secs(30), self.task)
                .await
                .expect("the session stops")
                .unwrap()
                .expect("a clean stop");
        }
    }

    async fn get(port: u16, path: &'static str) -> String {
        tokio::task::spawn_blocking(move || http_get(port, path))
            .await
            .unwrap()
    }

    fn step_calls(name: &str) -> u64 {
        quarto_core::project::perf_steps::step_stats()
            .iter()
            .find(|s| s.name == name)
            .map_or(0, |s| s.calls)
    }

    async fn wait_until_settled() {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while step_calls("preview.settled") == 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "the project never finished rendering"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    fn three_page_website() -> (tempfile::TempDir, PathBuf) {
        let (temp, root) = project("project:\n  type: website\nwebsite:\n  title: Site\n");
        write(
            &root,
            "about.qmd",
            "---\ntitle: About\n---\n\nAbout zeppelins.\n",
        );
        write(
            &root,
            "notes/deep.qmd",
            "---\ntitle: Deep\n---\n\nDeep notes.\n",
        );
        (temp, root)
    }

    /// The port is open, and the host is told where to send a browser,
    /// before the first render reports: the browser's start-up overlaps
    /// the render instead of following it. The URL it is sent to waits
    /// for the render and lands on the page the session was started on.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_listens_before_it_renders_and_sends_the_browser_to_its_page() {
        let (_temp, root) = three_page_website();
        let session = Recorded::start(root.join("notes/deep.qmd"));

        let listening = session.listening().await;
        assert!(
            listening.url.ends_with("/__q2-preview/open"),
            "{}",
            listening.url
        );
        assert!(!listening.open_browser, "--no-browser");
        // Asked at once, with the render in whatever state it is in.
        let answer = get(listening.port, "/__q2-preview/open").await;
        assert!(answer.starts_with("HTTP/1.0 302"), "{answer}");
        assert!(
            answer
                .to_lowercase()
                .contains("location: ../notes/deep.html"),
            "{answer}"
        );

        let events = session.events();
        let at = |pred: &dyn Fn(&SessionEvent) -> bool| events.iter().position(pred);
        let listening_at = at(&|e| matches!(e, SessionEvent::Listening(_))).unwrap();
        let ready_at = at(&|e| matches!(e, SessionEvent::Ready(_))).expect("ready by now");
        assert!(listening_at < ready_at);
        let ready = session.ready().await;
        assert_eq!(ready.port, listening.port);
        assert!(ready.url.ends_with("/notes/deep.html"), "{}", ready.url);
        session.stop().await;
    }

    /// A project session renders the page the browser is about to ask
    /// for, serves it, and renders the rest behind it. Nothing of that
    /// second render reaches the browser: the page it shows did not
    /// change. A page of the rest is served as soon as it exists.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_project_session_serves_its_first_page_and_renders_the_rest_behind_it() {
        let (_temp, root) = three_page_website();
        let session = Recorded::start(root.clone());
        let ready = session.ready().await;
        assert_eq!(step_calls("preview.ready"), 1);

        assert!(get(ready.port, "/").await.contains("Home"));
        // Whether or not it is rendered yet: a request for a page that
        // is on its way waits for it.
        assert!(
            get(ready.port, "/notes/deep.html")
                .await
                .contains("Deep notes.")
        );
        assert!(get(ready.port, "/about.html").await.contains("zeppelins"));
        wait_until_settled().await;
        assert_eq!(step_calls("preview.settled"), 1);
        assert!(
            get(ready.port, "/nowhere.html")
                .await
                .starts_with("HTTP/1.0 404"),
            "once the project is rendered a missing page is just missing"
        );
        assert_eq!(
            ready.pages.page_of(&root.join("about.qmd")).as_deref(),
            Some("/about.html"),
            "the host's page index fills in"
        );
        let render_events = |session: &Recorded| {
            session
                .events()
                .into_iter()
                .filter_map(|e| match e {
                    SessionEvent::Render(e) if e != ReloadEvent::SearchIndex => Some(e),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            render_events(&session),
            Vec::new(),
            "the first page is the same page in the full render: no reload"
        );

        // From here on it is the session it always was.
        write(
            &root,
            "about.qmd",
            "---\ntitle: About\n---\n\nAbout dirigibles.\n",
        );
        session
            .wait_for("the edit's reload", |e| match e {
                SessionEvent::Render(ReloadEvent::Reload { target }) => Some(target.clone()),
                _ => None,
            })
            .await;
        assert!(get(ready.port, "/about.html").await.contains("dirigibles"));
        session.stop().await;
    }

    /// A lookup that arrives while the rest of the project renders waits
    /// for it, instead of answering from the one page rendered so far.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lookup_made_while_the_project_renders_is_answered_from_the_whole_project() {
        let (_temp, root) = three_page_website();
        let session = Recorded::start(root.clone());
        let ready = session.ready().await;
        let answer = ready
            .page_lookup
            .ask(root.join("notes/deep.qmd"), false)
            .await
            .expect("the session answers");
        assert_eq!(answer, PageAnswer::rendered("/notes/deep.html".into()));
        session.stop().await;
    }

    /// The first render of a session that cannot render at all ends it,
    /// as before, and the port that was opened ahead of it is closed.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_whose_first_render_aborts_ends_and_closes_its_port() {
        let (_temp, root) = three_page_website();
        write(&root, "_quarto.yml", "project: [unclosed\n");
        let mut session = Recorded::start(root.clone());
        let listening = session.listening().await;
        let ended = tokio::time::timeout(Duration::from_secs(60), &mut session.task)
            .await
            .expect("the session ends")
            .unwrap();
        assert!(
            matches!(ended, Err(SessionError::BootAbort { .. })),
            "{ended:?}"
        );
        assert!(
            std::net::TcpStream::connect(("127.0.0.1", listening.port)).is_err(),
            "nothing listens any more"
        );
        assert!(
            !session
                .events()
                .iter()
                .any(|e| matches!(e, SessionEvent::Ready(_)))
        );
    }

    #[test]
    fn settle_views_report_a_page_whose_bytes_changed_since_it_was_shown() {
        let temp = tempfile::TempDir::new().unwrap();
        let root = temp.path().to_path_buf();
        write(&root, "a.html", "one");
        write(&root, "b.html", "two");
        let mut views = SettleViews::default();
        views.note(&root.join("a.html"));
        views.note(&root.join("b.html"));
        assert!(!views.any_changed(), "nothing was rewritten");

        // Rewritten with the same bytes, as a full render rewrites the
        // page that was rendered first.
        write(&root, "a.html", "one");
        assert!(!views.any_changed());

        write(&root, "b.html", "two, executed");
        assert!(views.any_changed());

        // A page shown twice keeps the bytes of its first showing.
        let mut views = SettleViews::default();
        views.note(&root.join("a.html"));
        write(&root, "a.html", "one, changed");
        views.note(&root.join("a.html"));
        assert!(views.any_changed());
        assert_eq!(views.outputs().count(), 1);
    }

    /// Phase 1 of bd-static-first-page-rgtdljr8: a website session
    /// serves its pages without waiting for the search index, builds the
    /// index behind them, and rebuilds it only when an edit changes what
    /// the index covers.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_website_session_builds_its_search_index_behind_the_pages() {
        use quarto_core::project::perf_steps::step_stats;
        let searches = || {
            step_stats()
                .iter()
                .find(|s| s.name == "preview.search")
                .map_or(0, |s| s.calls)
        };
        let wait_until = |what: &str, cond: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while !cond() {
                assert!(std::time::Instant::now() < deadline, "timed out: {what}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let (_temp, root) = project("project:\n  type: website\nwebsite:\n  title: Site\n");
        write(
            &root,
            "about.qmd",
            "---\ntitle: About\n---\n\nAbout zeppelins.\n",
        );

        let events: Arc<std::sync::Mutex<Vec<SessionEvent>>> = Arc::default();
        let seen = events.clone();
        let sink: EventSink = Arc::new(move |e| seen.lock().unwrap().push(e));
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let args = StaticArgs {
            path: Some(root.clone()),
            port: Some(0),
            host: None,
            no_browser: true,
            browser: None,
            no_watch: false,
            no_navigate: false,
            to: None,
            metadata: Vec::new(),
            profile: Vec::new(),
        };
        let session = tokio::spawn(run_session(args, sink, async move {
            let _ = stop_rx.await;
        }));
        let reloads = || {
            events
                .lock()
                .unwrap()
                .iter()
                .filter(|e| matches!(e, SessionEvent::Render(ReloadEvent::Reload { .. })))
                .count()
        };
        let mut port = 0;
        wait_until("ready", &|| {
            events
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, SessionEvent::Ready(_)))
        });
        for e in events.lock().unwrap().iter() {
            if let SessionEvent::Ready(ready) = e {
                port = ready.port;
            }
        }

        // The page is there; the index follows on its own.
        assert!(http_get(port, "/about.html").contains("zeppelins"));
        wait_until("the first index", &|| searches() == 1);
        let manifest = "/site_libs/quarto-search/manifest.json";
        assert!(root.join("_site/site_libs/quarto-search/pagefind").is_dir());
        assert!(http_get(port, manifest).starts_with("HTTP/1.0 200"));

        // An edit that changes no indexed text re-renders the page and
        // leaves the index alone. The job is queued or dropped before
        // the reload is announced, so there is nothing to wait out.
        write(
            &root,
            "about.qmd",
            "---\ntitle: About\n---\n\nAbout zeppelins.\n\n\n",
        );
        wait_until("the first reload", &|| reloads() == 1);
        wait_until("the indexer to settle", &|| {
            http_get(port, manifest).starts_with("HTTP/1.0 200")
        });
        assert_eq!(searches(), 1, "nothing the index covers changed");

        // An edit to the text rebuilds it.
        write(
            &root,
            "about.qmd",
            "---\ntitle: About\n---\n\nAbout dirigibles.\n",
        );
        wait_until("the second reload", &|| reloads() == 2);
        wait_until("the second index", &|| searches() == 2);
        assert!(http_get(port, manifest).starts_with("HTTP/1.0 200"));

        stop_tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(30), session)
            .await
            .expect("the session stops")
            .unwrap()
            .expect("a clean stop");
    }

    fn no_page(status: PageStatus) -> PageAnswer {
        PageAnswer::without_page(status)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_lookup_answers_a_rendered_page_from_the_index() {
        let (_temp, root) = project("project:\n  type: default\n");
        write(&root, "notes/about.qmd", "# About\n");
        let session = LookupSession::start(root.clone(), false).await;

        let answer = session.ask(&root.join("notes/about.qmd"), false).await;
        assert_eq!(answer, PageAnswer::rendered("/notes/about.html".into()));
        // A non-canonical spelling of the same file finds the same page.
        let dotted = root.join("notes").join("..").join("notes/about.qmd");
        assert_eq!(session.ask(&dotted, false).await, answer);
        session.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_lookup_refuses_what_is_not_an_input_without_rendering() {
        let (_temp, root) = project("project:\n  type: default\n");
        write(&root, "notes.txt", "not a document\n");
        write(&root, ".hidden/a.qmd", "# Hidden\n");
        let elsewhere = tempfile::TempDir::new().unwrap();
        let outside_dir = elsewhere.path().canonicalize().unwrap();
        write(&outside_dir, "x.qmd", "# X\n");
        let outside = outside_dir.join("x.qmd");
        let session = LookupSession::start(root.clone(), false).await;

        for path in [
            root.join("notes.txt"),
            root.join(".hidden/a.qmd"),
            root.join("missing.qmd"),
            outside,
        ] {
            assert_eq!(
                session.ask(&path, true).await,
                no_page(PageStatus::NotAnInput),
                "{}",
                path.display()
            );
        }
        session.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn wait_renders_a_new_file_and_answers_with_its_page() {
        let (_temp, root) = project("project:\n  type: default\n");
        let session = LookupSession::start(root.clone(), false).await;

        write(&root, "plans/new.qmd", "# New plan\n");
        let answer = session.ask(&root.join("plans/new.qmd"), true).await;
        assert_eq!(answer, PageAnswer::rendered("/plans/new.html".into()));
        let html = std::fs::read_to_string(root.join("plans/new.html")).unwrap();
        assert!(html.contains("New plan"), "{html}");
        session.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn wait_on_an_excluded_file_renders_and_answers_not_an_input() {
        let (_temp, root) = project("project:\n  type: default\n");
        let session = LookupSession::start(root.clone(), false).await;
        write(&root, "_partial.qmd", "# Partial\n");
        assert_eq!(
            session.ask(&root.join("_partial.qmd"), true).await,
            no_page(PageStatus::NotAnInput)
        );
        session.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn wait_on_a_page_that_fails_to_render_answers_render_failed() {
        let (_temp, root) = project("project:\n  type: default\n");
        let session = LookupSession::start(root.clone(), false).await;
        write(
            &root,
            "broken.qmd",
            "---\nfilters:\n  - no-such-filter.lua\n---\n\nHi\n",
        );
        assert_eq!(
            session.ask(&root.join("broken.qmd"), true).await,
            no_page(PageStatus::RenderFailed)
        );
        session.stop().await;
    }

    /// `--no-watch` promises never to re-render, so `wait` does not
    /// render either: an input it has no page for is `no-page`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_no_watch_session_answers_no_page_even_with_wait() {
        let (_temp, root) = project("project:\n  type: default\n");
        let session = LookupSession::start(root.clone(), true).await;
        write(&root, "later.qmd", "# Later\n");
        for wait in [false, true] {
            assert_eq!(
                session.ask(&root.join("later.qmd"), wait).await,
                no_page(PageStatus::NoPage),
                "wait={wait}"
            );
        }
        assert!(!root.join("later.html").exists());
        session.stop().await;
    }

    /// The session advertises itself under `.quarto/preview/` while it
    /// runs, and takes the advertisement away when it stops (bd-0eu69rf6).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_advertises_itself_while_it_runs() {
        let (_temp, root) = project("project:\n  type: default\n");
        let session = LookupSession::start(root.join("index.qmd"), false).await;
        let path = quarto_preview::static_mode::SessionAdvert::path(&root);
        let advert: quarto_preview::static_mode::SessionAdvert =
            serde_json::from_slice(&std::fs::read(&path).expect("advertised")).unwrap();
        assert_eq!(advert.pid, std::process::id());
        assert_eq!(advert.port, session.ready.port);
        assert_eq!(advert.host, session.ready.host);
        assert_eq!(advert.url, session.ready.url);
        // The session's own canonical form (no `\\?\` prefix on Windows).
        let session_root = quarto_system_runtime::canonicalize(&root).unwrap();
        assert_eq!(advert.root, quarto_util::to_forward_slashes(&session_root));
        assert_eq!(advert.page_lookup, "/__q2-preview/page");
        session.stop().await;
        assert!(!path.exists(), "removed on a clean stop");
    }

    /// A lone document's session serves that document only.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_single_document_session_has_no_other_pages() {
        let temp = tempfile::TempDir::new().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        write(&dir, "a.qmd", "# A\n");
        write(&dir, "b.qmd", "# B\n");
        let session = LookupSession::start(dir.join("a.qmd"), false).await;
        assert_eq!(
            session.ask(&dir.join("a.qmd"), false).await,
            PageAnswer::rendered("/a.html".into())
        );
        assert_eq!(
            session.ask(&dir.join("b.qmd"), true).await,
            no_page(PageStatus::NotAnInput)
        );
        session.stop().await;
    }

    #[tokio::test]
    async fn an_unservable_format_is_a_session_error_with_a_plain_message() {
        let (_temp, root) = project("project:\n  type: default\nformat: epub\n");
        let sink: EventSink = Arc::new(|_| {});
        let args = StaticArgs {
            path: Some(root),
            port: Some(0),
            host: None,
            no_browser: true,
            browser: None,
            no_watch: true,
            no_navigate: false,
            to: None,
            metadata: Vec::new(),
            profile: Vec::new(),
        };
        let err = run_session(args, sink, std::future::pending())
            .await
            .expect_err("epub cannot be previewed");
        assert!(
            err.plain_message().contains("epub"),
            "{}",
            err.plain_message()
        );
    }

    #[test]
    fn output_urls_are_percent_encoded() {
        let dir = Path::new("/site");
        assert_eq!(
            output_url(dir, &dir.join("posts").join("C#-notes?.html")).as_deref(),
            Some("/posts/C%23-notes%3F.html")
        );
        assert_eq!(
            output_url(dir, &dir.join("my page.html")).as_deref(),
            Some("/my%20page.html")
        );
        assert_eq!(output_url(dir, Path::new("/elsewhere/a.html")), None);
    }

    #[test]
    fn servable_formats_pass_the_gate() {
        for key in [
            "html",
            "revealjs",
            "dashboard",
            "emiljs",
            "typst",
            "my-extension-format",
        ] {
            assert!(check_servable_format(key, None).is_ok(), "{key}");
        }
    }

    /// Plan 8.1: `pdf` and `beamer` are servable when they build a PDF (`output-ext` unset or
    /// `pdf`); `latex` and a `pdf` whose `output-ext` makes a `.tex` are not a page view.
    #[test]
    fn tex_pdf_formats_pass_the_gate_only_when_they_build_a_pdf() {
        for key in ["pdf", "beamer"] {
            assert!(check_servable_format(key, None).is_ok(), "{key}");
            assert!(check_servable_format(key, Some("pdf")).is_ok(), "{key}");
            let err = check_servable_format(key, Some("tex"))
                .expect_err("a .tex output is not a page view")
                .to_string();
            assert!(err.contains("output-ext"), "{key}: {err}");
        }
        let err = check_servable_format("latex", None)
            .expect_err("latex writes a .tex")
            .to_string();
        assert!(err.contains("not supported with --static"), "{err}");
        // typst ignores the extension: its source-only output is the live preview's concern.
        assert!(check_servable_format("typst", Some("typ")).is_ok());
    }

    #[test]
    fn the_gate_reads_output_ext_through_the_early_metadata() {
        // A standalone document is judged by its own front matter.
        let temp = tempfile::TempDir::new().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        write(&dir, "ok.qmd", "---\nformat: pdf\n---\n\nHi\n");
        write(
            &dir,
            "tex.qmd",
            "---\nformat:\n  pdf:\n    output-ext: tex\n---\n\nHi\n",
        );
        write(&dir, "beam.qmd", "---\nformat: beamer\n---\n\nHi\n");
        write(&dir, "latex.qmd", "---\nformat: latex\n---\n\nHi\n");
        let b = base(None, &[], &[]);
        assert!(check_servable(&dir.join("ok.qmd"), &b).is_ok());
        assert!(check_servable(&dir.join("beam.qmd"), &b).is_ok());
        assert!(check_servable(&dir.join("tex.qmd"), &b).is_err());
        assert!(check_servable(&dir.join("latex.qmd"), &b).is_err());

        // A project root is judged by the project's format and its `output-ext`.
        let (_t, root) = project("project:\n  type: default\nformat: pdf\n");
        assert!(check_servable(&root, &b).is_ok());
        let (_t, root) =
            project("project:\n  type: default\nformat:\n  pdf:\n    output-ext: tex\n");
        assert!(check_servable(&root, &b).is_err());
    }

    #[test]
    fn unservable_formats_are_refused_by_name() {
        for to in ["docx", "pptx", "epub"] {
            let err = check_servable_format(to, None)
                .expect_err("format should be refused")
                .to_string();
            assert!(
                err.contains("not supported with --static"),
                "{to}: unexpected message {err}"
            );
            assert!(
                err.contains(to),
                "{to}: message should name the format: {err}"
            );
        }
    }

    #[test]
    fn the_gate_judges_the_project_format() {
        for fmt in ["epub", "docx", "pptx"] {
            let (_t, root) = project(&format!("project:\n  type: book\nformat: {fmt}\n"));
            assert_eq!(
                resolved_format(&root, &base(None, &[], &[]))
                    .map(|(key, _)| key)
                    .as_deref(),
                Some(fmt)
            );
            assert!(
                check_servable(&root, &base(None, &[], &[])).is_err(),
                "{fmt}"
            );
        }
        for fmt in ["html", "typst", "revealjs"] {
            let (_t, root) = project(&format!("project:\n  type: book\nformat: {fmt}\n"));
            assert!(
                check_servable(&root, &base(None, &[], &[])).is_ok(),
                "{fmt}"
            );
        }
    }

    #[test]
    fn the_gate_judges_a_file_inside_the_project_by_the_project_root() {
        let (_t, root) = project("project:\n  type: book\nformat: epub\n");
        // `run` maps a file inside a project to the project root first.
        assert!(check_servable(&root, &base(None, &[], &[])).is_err());
    }

    #[test]
    fn to_and_scalar_metadata_format_reach_the_gate() {
        let (_t, root) = project("project:\n  type: book\nformat: html\n");
        assert!(check_servable(&root, &base(Some("epub"), &[], &[])).is_err());
        assert!(check_servable(&root, &base(None, &["format:epub"], &[])).is_err());
        // `--to` beats a scalar `-M format:` (FR2).
        assert!(check_servable(&root, &base(Some("html"), &["format:epub"], &[])).is_ok());
        assert_eq!(
            resolved_format_key(&root, &base(None, &["format:typst"], &[])).as_deref(),
            Some("typst")
        );
    }

    #[test]
    fn pseudo_format_to_still_passes_the_gate() {
        let (_t, root) = project("project:\n  type: website\n");
        assert!(check_servable(&root, &base(Some("q2-preview"), &[], &[])).is_ok());
    }

    #[test]
    fn a_standalone_document_is_judged_by_its_own_format() {
        let temp = tempfile::TempDir::new().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        write(&dir, "a.qmd", "---\nformat: docx\n---\n\nhi\n");
        write(&dir, "b.qmd", "---\nformat: html\n---\n\nhi\n");
        assert!(check_servable(&dir.join("a.qmd"), &base(None, &[], &[])).is_err());
        assert!(check_servable(&dir.join("b.qmd"), &base(None, &[], &[])).is_ok());
        // `-M format:typst` selects typst over the document's own (FR2).
        assert_eq!(
            resolved_format_key(&dir.join("b.qmd"), &base(None, &["format:typst"], &[])).as_deref(),
            Some("typst")
        );
    }

    #[test]
    fn a_profile_can_supply_the_project_format() {
        let (_t, root) = project("project:\n  type: book\nformat: html\n");
        write(&root, "_quarto-epub.yml", "format: epub\n");
        assert!(check_servable(&root, &base(None, &[], &[])).is_ok());
        assert!(check_servable(&root, &base(None, &[], &["epub"])).is_err());
    }

    #[test]
    fn a_resolver_error_is_left_to_the_render() {
        let (_t, root) = project("project:\n  type: book\nformat: html\n");
        // A malformed `-M`, and a profile that does not exist: the gate
        // passes and the render reports the specific error.
        assert_eq!(
            resolved_format_key(&root, &base(None, &["nocolon"], &[])),
            None
        );
        assert!(check_servable(&root, &base(None, &["nocolon"], &[])).is_ok());
        assert!(check_servable(&root, &base(None, &[], &["no-such-profile"])).is_ok());
    }

    #[test]
    fn rerender_action_table() {
        let one = Action::Subset(BTreeSet::from([PathBuf::from("/p/a.qmd")]));
        // A consolidating book re-renders whole.
        assert_eq!(rerender_action(true, one.clone()), Action::Full);
        assert_eq!(rerender_action(true, Action::Full), Action::Full);
        assert_eq!(rerender_action(true, Action::Ignore), Action::Ignore);
        // html books and typst websites keep the per-document re-render.
        assert_eq!(rerender_action(false, one.clone()), one);
        assert_eq!(rerender_action(false, Action::Full), Action::Full);
        assert_eq!(rerender_action(false, Action::Ignore), Action::Ignore);
    }

    /// `q2 preview --static` is an authoring view, and every re-render
    /// (built from the base args) stays one (bd-2hy80x1j).
    #[test]
    fn static_preview_renders_are_authoring_views() {
        let args = StaticArgs {
            path: None,
            port: None,
            host: None,
            no_browser: true,
            browser: None,
            no_watch: true,
            no_navigate: false,
            to: None,
            metadata: Vec::new(),
            profile: Vec::new(),
        };
        let base = args.base_render_args();
        assert_eq!(base.audience, RenderAudience::Authoring);
        let rerender = render_args_for(
            &Action::Full,
            Path::new("/p"),
            &base,
            false,
            ExecutionPolicy::All,
        );
        assert_eq!(rerender.audience, RenderAudience::Authoring);
        assert_eq!(RenderArgs::default().audience, RenderAudience::Reading);
    }

    #[test]
    fn subset_actions_render_the_changed_inputs_and_full_renders_the_target() {
        let a = PathBuf::from("/p/a.qmd");
        let b = PathBuf::from("/p/b.qmd");
        let subset = Action::Subset([a.clone(), b.clone()].into_iter().collect());
        let html = base(Some("html"), &[], &[]);
        let args = render_args_for(&subset, Path::new("/p"), &html, false, ExecutionPolicy::All);
        assert_eq!(args.inputs, vec!["/p/a.qmd", "/p/b.qmd"]);
        assert_eq!(args.to.as_deref(), Some("html"));
        assert_eq!(args.execution_policy, ExecutionPolicy::All);
        let args = render_args_for(
            &Action::Full,
            Path::new("/p"),
            &base(None, &[], &[]),
            false,
            ExecutionPolicy::None,
        );
        assert_eq!(args.inputs, vec!["/p"]);
        assert_eq!(args.to, None);
        assert_eq!(args.execution_policy, ExecutionPolicy::None);
    }

    #[test]
    fn a_consolidating_book_re_renders_the_project_for_a_subset() {
        let subset = Action::Subset(BTreeSet::from([PathBuf::from("/p/a.qmd")]));
        let args = render_args_for(
            &subset,
            Path::new("/p"),
            &base(None, &[], &[]),
            true,
            ExecutionPolicy::All,
        );
        assert_eq!(args.inputs, vec!["/p"]);
    }

    #[test]
    fn render_flags_reach_every_render() {
        let flags = base(Some("typst"), &["toc:true", "format:typst"], &["a", "b"]);
        let subset = Action::Subset(BTreeSet::from([PathBuf::from("/p/a.qmd")]));
        for action in [Action::Full, subset] {
            let args = render_args_for(
                &action,
                Path::new("/p"),
                &flags,
                false,
                ExecutionPolicy::All,
            );
            assert_eq!(args.to.as_deref(), Some("typst"));
            assert_eq!(args.metadata, vec!["toc:true", "format:typst"]);
            assert_eq!(args.profile, vec!["a", "b"]);
        }
    }

    #[tokio::test]
    async fn the_action_recorded_as_in_flight_stays_the_subset() {
        let one = PathBuf::from("/definitely/not/here/a.qmd");
        let mut pending = Action::Subset(BTreeSet::from([one]));
        let expected = pending.clone();
        let mut in_flight = None;
        let hub = ReloadHub::new();
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        start_render(
            &mut pending,
            &mut in_flight,
            Path::new("/definitely/not/here"),
            &base(None, &[], &[]),
            true,
            ExecutionPolicy::None,
            &hub,
            &tx,
        );
        assert_eq!(pending, Action::Ignore);
        assert_eq!(in_flight, Some(expected.clone()));
        // The render itself was the whole project (it aborts: no such path),
        // but `finish_render` is handed the original subset.
        let (ran, _outcome) = rx.recv().await.expect("render finished");
        assert_eq!(ran, expected);
    }

    #[test]
    fn policy_is_the_viewed_set_unless_the_project_turns_execution_off() {
        let viewed: BTreeSet<PathBuf> = BTreeSet::from([PathBuf::from("/p/a.qmd")]);
        assert_eq!(
            policy_for(&viewed, false),
            ExecutionPolicy::Only(viewed.clone())
        );
        assert_eq!(policy_for(&viewed, true), ExecutionPolicy::None);
        assert_eq!(
            policy_for(&BTreeSet::new(), false),
            ExecutionPolicy::Only(BTreeSet::new()),
            "nothing viewed yet: nothing executes"
        );
    }
}
