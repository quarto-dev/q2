//! `q2 preview` server — wraps quarto-hub and serves the embedded
//! q2-preview-spa bundle.
//!
//! Phase A scope (bd-mflk): one process listening on one port serves
//! both the SPA (at `/` + asset paths via fallback) AND the hub's
//! API/auth/ws routes (`/api/*`, `/auth/*`, `/ws`). The hub registers
//! its samod ws endpoint at `/ws` only (not `/`) so the SPA's
//! `index.html` can own `/`; that's controlled via
//! `HubConfig::register_root_ws = false`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result};
use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use quarto_core::engine::EngineRegistry;
use quarto_hub::{StorageManager, context::HubConfig, server, watch::WatchFilter};
use quarto_system_runtime::SystemRuntime;

pub mod asset_manifest;
pub mod cache;
pub mod capture_driver;
pub mod config;
pub mod deps;
pub mod diagnostics;
pub mod import_route;
pub mod join_frontend;
pub mod pdf_preview;
pub mod re_execute;
pub mod record_lookup;
pub mod render_download;
pub mod render_flags;
pub mod render_helper;
pub mod share;
pub mod static_mode;

pub use render_flags::RenderFlags;

#[cfg(test)]
mod route_tests;
#[cfg(test)]
pub(crate) mod test_support;

pub use asset_manifest::{
    AssetMode, AssetsBlock, EmbeddedManifests, TunnelReason, decide_asset_mode, embedded_manifest,
    embedded_manifests,
};
pub use config::EnginePolicy;

/// The SPA bundle embedded at build time as an identity-only tar.zst
/// archive (bd-rem4bpee). See `build.rs` for how the source directory
/// is chosen (real `q2-preview-spa/dist/` if present, else a
/// placeholder) and archived. One file is NOT in here: the Vite-hashed
/// ~36 MB render WASM, stripped at build time so it rides the binary
/// exactly once via [`SHARED_WASM_REL`].
static EMBEDDED_SPA: EmbeddedBundle =
    EmbeddedBundle::new(include_bytes!(env!("QUARTO_PREVIEW_EMBED_ARCHIVE")));

/// The hub-client editor bundle embedded for `--ui editor` (live-share
/// plan Phase 4, bd-jt1etjbn), same archive treatment. See `build.rs`:
/// the real `hub-client/dist-preview-embed/` when built (with files
/// byte-identical to the viewer dist stripped — those are served
/// through [`EMBEDDED_SPA`] by [`lookup_embedded`]), else a
/// placeholder pointing at `cargo xtask build-hub-client-embed`.
static EMBEDDED_EDITOR: EmbeddedBundle =
    EmbeddedBundle::new(include_bytes!(env!("QUARTO_HUB_CLIENT_EMBED_ARCHIVE")));

/// An embedded SPA bundle: identity files only, held in the binary as
/// a tar.zst archive and decompressed into a lookup map on first
/// access (bd-rem4bpee). Lazy so `q2 render` — which never serves
/// assets — pays nothing: no CPU, no RSS.
struct EmbeddedBundle {
    archive: &'static [u8],
    files: OnceLock<HashMap<String, Box<[u8]>>>,
}

impl EmbeddedBundle {
    const fn new(archive: &'static [u8]) -> Self {
        EmbeddedBundle {
            archive,
            files: OnceLock::new(),
        }
    }

    fn files(&'static self) -> &'static HashMap<String, Box<[u8]>> {
        self.files
            .get_or_init(|| decode_embedded_archive(self.archive))
    }

    /// The bundle's file at `rel` (a `/`-separated, dist-relative
    /// path), when present.
    fn get(&'static self, rel: &str) -> Option<&'static [u8]> {
        self.files().get(rel).map(|b| &**b)
    }

    /// All dist-relative paths in the bundle. Test seam: the serving
    /// paths only ever look files up, never iterate.
    #[cfg(test)]
    fn paths(&'static self) -> impl Iterator<Item = &'static str> {
        self.files().keys().map(String::as_str)
    }
}

/// Decode an embedded tar.zst bundle into its path → bytes map. The
/// archive is written by this crate's own build.rs, so a decode
/// failure is a build bug, not a runtime condition — hence the
/// expects.
fn decode_embedded_archive(archive: &'static [u8]) -> HashMap<String, Box<[u8]>> {
    let decoder =
        zstd::stream::read::Decoder::new(archive).expect("embedded tar.zst must initialize");
    let mut tar = tar::Archive::new(decoder);
    let mut files = HashMap::new();
    let entries = tar.entries().expect("embedded tar.zst must list entries");
    for entry in entries {
        let mut entry = entry.expect("embedded tar.zst entry must parse");
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .expect("embedded tar.zst entry path must be valid")
            .to_string_lossy()
            .into_owned();
        let mut bytes = Vec::with_capacity(entry.header().size().unwrap_or(0) as usize);
        std::io::Read::read_to_end(&mut entry, &mut bytes)
            .expect("embedded tar.zst entry must decode");
        files.insert(rel, bytes.into_boxed_slice());
    }
    files
}

/// Optional override pointing at a SPA bundle on disk. Set once at
/// `run()` start and read on every SPA-fallback invocation. Process-
/// wide because the SPA fallback handler is stateless from axum's POV
/// (it composes onto a router whose typed state is `Arc<HubContext>`,
/// so adding handler state would require nested routers).
static SPA_DIR_OVERRIDE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Is a `SPA_DIR_OVERRIDE` disk directory active this session? The
/// config handler omits the `assets` block when it is (disk-served
/// bytes are not described by the embedded manifest), and a `--join`
/// guest tunnels everything (live-share plan Phase 2, design
/// decision 5).
pub fn spa_dir_override_active() -> bool {
    matches!(SPA_DIR_OVERRIDE.get(), Some(Some(_)))
}

/// Map of `resources:`-declared output-relative paths → their absolute source
/// file on disk, used by [`artifact_resource_handler`] to SERVE embedded-example
/// decks (and their `slides_files/…` sidecars) at the artifact-rooted path the
/// preview iframe requests. Resolved once at `run()` from the project's
/// `resources:` set (the publish trust boundary, bd-teh4hbli); empty when there
/// is no project / no resources. CLI/disk-only — diskless hub-client embeds are
/// the service-worker workstream. (bd-kjrpya2d)
static RESOURCE_DISK_MAP: OnceLock<std::collections::HashMap<String, PathBuf>> = OnceLock::new();

/// Whether this preview session allows edits made in the preview UI to
/// persist to disk (bd-ov4gqk3m). Set once at `run()` from
/// [`PreviewConfig::allow_edit`] and served to the SPA via
/// `GET /api/preview/config` so it can enable/disable its edit surface.
/// Same first-writer-wins OnceLock pattern as the other handler state
/// above (one preview server per process; nextest isolates tests).
static ALLOW_EDIT: OnceLock<bool> = OnceLock::new();

/// Which embedded frontend this session serves (`--ui`, Phase 4
/// bd-jt1etjbn). Set once at `run()` from [`PreviewConfig::ui`] and
/// read by the SPA fallback handler. Same OnceLock pattern as above.
static PREVIEW_UI: OnceLock<PreviewUi> = OnceLock::new();

/// Editor-mode boot params for `--join` guests (bd-7htq16rx): the
/// share-route coordinates the host's own boot URL is built from.
/// Stashed by the CLI's editor-mode `on_ready` via [`set_editor_boot`]
/// and served at `GET /api/preview/config` as `editorBoot`, so a guest
/// can build the same share URL (with `ephemeral=true`) against its
/// local proxy origin and land straight in the document instead of
/// the project-set setup screen. Both `Serialize` (the host serves it)
/// and `Deserialize` (the `q2 preview --join` CLI parses it) — one
/// wire-shape definition, no drift.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorBootInfo {
    /// Index document id, exactly as `HubContext::index().document_id()`
    /// returns it (the guest-side URL builder strips any `automerge:`
    /// prefix, same as the host's).
    pub index_doc_id: String,
    /// The share route's `file` param — a `.qmd` path in the project.
    pub file: String,
    /// Project name shown in the guest's editor UI.
    pub name: String,
}

/// The session's editor boot params. Set once by the editor-mode
/// caller's `on_ready` (which fires before the listener serves, so no
/// client can fetch config ahead of it) and read by
/// `preview_config_handler`. Same first-writer-wins OnceLock pattern
/// as the other handler state above.
static EDITOR_BOOT: OnceLock<EditorBootInfo> = OnceLock::new();

/// Stash the editor-mode boot params so `GET /api/preview/config` can
/// hand them to `--join` guests (bd-7htq16rx). Editor-mode callers
/// invoke this from their `on_ready` when a share file was picked;
/// viewer mode and `--no-project` editor boots never do, and their
/// config answers without `editorBoot`.
pub fn set_editor_boot(info: EditorBootInfo) {
    let _ = EDITOR_BOOT.set(info);
}

/// Which embedded frontend the preview server serves (`--ui`,
/// live-share plan Phase 4, bd-jt1etjbn).
///
/// The flag *substitutes* which embedded dist the SPA fallback serves —
/// it is not additive — and it never changes the disk write policy:
/// UI × write policy is a real 2×2, so `--ui editor` without
/// `--allow-edit` is a deliberate sandbox mode (guests' edits drive the
/// live session; the host's disk stays authoritative).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PreviewUi {
    /// The read-only preview SPA (q2-preview-spa) — the default.
    #[default]
    Viewer,
    /// The full hub-client editor.
    Editor,
}

/// Whether the preview follows git (`--git`, GE-4, G33). Experimental.
///
/// `Track` means this preview owns the project's pointer: the hub keeps
/// documents in step with git checkouts. `Ignore` is the behavior from
/// before git epochs existed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewGit {
    /// Do not follow git (the default).
    #[default]
    Ignore,
    /// Follow git: the hub owns the project's pointer.
    Track,
}

/// Runtime configuration for the preview server.
#[derive(Clone)]
pub struct PreviewConfig {
    /// Host to bind to. Defaults to `127.0.0.1`.
    pub host: String,
    /// Port to bind to. `0` lets the OS pick a free port.
    pub port: u16,
    /// Project root to watch + serve. Files in the VFS come from here.
    pub project_root: Option<PathBuf>,
    /// bd-tnm3k: single-file mode. When `Some(rel)`, the hub indexes
    /// only `project_root.join(rel)` and watches just that one file,
    /// instead of walking `project_root`. Set by the CLI when the
    /// user passes a `.qmd` path with no `_quarto.yml` ancestor; the
    /// parent directory becomes `project_root`, and this field
    /// records the file's basename so discovery + watcher stay
    /// narrow (a project_root of `~/Downloads` must not pull in
    /// sibling files).
    pub single_file: Option<PathBuf>,
    /// Directory the hub's samod store + lockfile live in. Typically a
    /// `tempfile::TempDir` so each `q2 preview` is ephemeral. The
    /// caller owns the `TempDir` so it survives until `run()` returns.
    pub data_dir: PathBuf,
    /// If set, serve SPA assets from this directory at runtime instead
    /// of the embedded bundle. Same pattern as `QUARTO_TRACE_VIEWER_DIR`
    /// for the trace viewer; lets UI iteration skip Rust rebuilds.
    pub spa_dir_override: Option<PathBuf>,
    /// Optional engine registry override forwarded to the Phase C.1
    /// capture driver. Tests substitute a passthrough engine here so
    /// the integration suite doesn't need a real R / Python runtime.
    /// Production callers leave this `None` to use the default
    /// (`markdown` + native engines).
    pub engine_registry: Option<std::sync::Arc<EngineRegistry>>,
    /// Engine policy resolved from `preview.engine` in the project's
    /// `_quarto.yml` (Phase C.6). Default is [`EnginePolicy::Manual`],
    /// matching pre-C.6 behaviour. The CLI reads this once at session
    /// start via [`config::read_engine_policy_from_project`]; tests
    /// substitute directly.
    pub engine_policy: EnginePolicy,
    /// The ordered record sources (RIU-2): where a document's record may come from, first
    /// wins. `-M 'execute: {record-sources: ...}'` sets it; the default is
    /// [`RecordSources::preview_default`](quarto_core::record::RecordSources::preview_default).
    pub record_sources: quarto_core::record::RecordSources,
    /// Resources-scoped `.html` files (project-root-relative) to carry
    /// into the VFS as text, so the preview iframe post-processor can
    /// inline embedded example decks via `srcdoc` (bd-kjrpya2d). The CLI
    /// resolves this once at session start via
    /// [`config::resolve_project_resource_html`]; tests leave it empty.
    /// Empty for single-file mode (no `_quarto.yml`, so no `resources:`).
    pub resource_html_files: Vec<PathBuf>,
    /// Directory for the Phase C.7 capture filesystem cache. When
    /// `None`, the cache lives at `<data_dir>/captures/` — same
    /// per-session lifetime as `data_dir` itself. Tests substitute a
    /// dedicated tempdir; future cross-session reuse (per-project
    /// location) is a Phase D follow-up.
    pub cache_dir: Option<PathBuf>,
    /// Allow edits made in the preview UI to persist to the files on
    /// disk (bd-ov4gqk3m). Set by the `--allow-edit` CLI flag.
    ///
    /// When `false` (the default), the preview is read-only end to end:
    /// the SPA disables its edit surface (it learns the setting from
    /// `GET /api/preview/config`), and — defense in depth — the hub
    /// runs with [`quarto_hub::sync::DiskWritePolicy::ReadOnly`] so
    /// document changes from *any* connected client can never be
    /// written back to the user's files.
    pub allow_edit: bool,
    /// Share this preview session over an end-to-end encrypted iroh
    /// tunnel (`--share`, bd-jhvkwosw). When set, [`run`] starts a
    /// [`share::ShareSession`] targeting `host:port` on a background
    /// task once the server reaches `on_ready` — the tunnel's relay
    /// wait never delays the host's own preview — and prints the join
    /// banner when the tunnel is up. A tunnel start failure is
    /// reported on stderr but does not fail the preview. The tunnel is
    /// shut down after the server exits (before the CLI drops its
    /// ephemeral `TempDir`). Requires a pre-resolved (non-zero) `port`
    /// — the CLI probes one before calling in.
    pub share: bool,
    /// Which embedded frontend to serve (`--ui`, Phase 4 bd-jt1etjbn):
    /// the read-only preview SPA (default) or the full hub-client
    /// editor. Orthogonal to `allow_edit` — the UI choice never changes
    /// the disk write policy.
    pub ui: PreviewUi,
    /// `--git` (GE-4, G33): whether the hub tracks git checkouts.
    pub git: PreviewGit,
    /// `--to`, `-M` and `--profile` (F8). Default: none of them.
    pub render: RenderFlags,
    /// Mirror a project from an existing sync server instead of serving a
    /// local one (`--hub-url`, bd-yq3awhmw). Requires `project_root: None`.
    pub upstream: Option<quarto_hub::upstream::UpstreamConfig>,
}

/// Run the preview server. Returns when the server is shut down (ctrl-c
/// or SIGTERM, handled inside `quarto_hub::server::run_server_with`).
pub async fn run(config: PreviewConfig) -> Result<()> {
    run_with_on_ready(config, |_ctx| {}).await
}

/// Like [`run`], but also fires `extra_on_ready` with `Arc<HubContext>`
/// once the hub has settled and the eager-capture driver has been
/// spawned. The extra callback runs *after* the driver is enqueued so
/// integration tests can stash the context (e.g. via a oneshot
/// channel) and poll for capture-sidecar state through real samod /
/// IndexDocument reads instead of re-implementing the protocol.
///
/// Library callers embedding q2 preview can also use this seam to
/// attach their own startup logic (metrics, logs, custom listeners).
/// Production CLI usage goes through [`run`] which passes a no-op.
pub async fn run_with_on_ready<F>(config: PreviewConfig, extra_on_ready: F) -> Result<()>
where
    F: FnOnce(Arc<quarto_hub::HubContext>) + Send + 'static,
{
    // Stash the SPA override before serving so the fallback handler
    // can read it. `set` is idempotent — calling `run()` twice in the
    // same process (uncommon but possible in tests) is harmless: the
    // first call's override wins.
    let _ = SPA_DIR_OVERRIDE.set(config.spa_dir_override.clone());

    // F8: the render flags (`--to`, `-M`, `--profile`) are session state
    // like the settings above; stash them before anything below builds a
    // native runtime, since every native site goes through
    // `render_flags::native_runtime()`.
    render_flags::set(config.render.clone());
    // OPR-6: under `--share` the host's record source list is the ceiling for what a guest's
    // render request may read (`execute: record-sources` in the document or the request).
    render_helper::set_record_sources_ceiling(config.share.then(|| config.record_sources.clone()));

    // bd-kjrpya2d: resolve the project's `resources:` set to (output-relative
    // → disk path) so the artifact route can SERVE embedded-example decks +
    // their `slides_files/…` from disk. Best-effort; empty for single-file /
    // no-resources / no-project. Resolved once here (the resources are static
    // for the session).
    let resource_map: std::collections::HashMap<String, PathBuf> = config
        .project_root
        .as_deref()
        .map(|root| {
            config::resolve_project_resource_files(root, &render_flags::native_runtime(), None)
                .into_iter()
                .collect()
        })
        .unwrap_or_default();
    let _ = RESOURCE_DISK_MAP.set(resource_map);

    // bd-b9kzg: initialize the per-server diagnostic sink so the
    // HTTP handler (`/api/preview/diagnostics`) and migrating
    // callsites (capture_driver, deps, re_execute) share one
    // page-keyed store. Same first-writer-wins OnceLock pattern;
    // tests inject pre-built sinks by setting SINK before calling
    // run_with_on_ready.
    diagnostics::set_sink(std::sync::Arc::new(diagnostics::DiagnosticSink::new()));

    // bd-ov4gqk3m: stash the edit-permission bit for the
    // `/api/preview/config` handler before the server starts serving.
    let _ = ALLOW_EDIT.set(config.allow_edit);

    // Phase 4 (bd-jt1etjbn): stash the UI choice for the SPA fallback
    // handler before the server starts serving.
    let _ = PREVIEW_UI.set(config.ui);

    // Fire-and-forget: warm the render WASM's runtime gzip off the
    // serving path (see prewarm_shared_wasm_gz) so the session's first
    // WASM fetch doesn't stall on ~36 MB of compression. Skipped under
    // an SPA disk override, where the embedded gz is never served.
    if !matches!(SPA_DIR_OVERRIDE.get(), Some(Some(_))) {
        let ui = config.ui;
        tokio::task::spawn_blocking(move || prewarm_shared_wasm_gz(ui));
    }

    let storage = build_storage(&config).context("building storage manager")?;

    // Epic E9: remove request directories a crashed or killed server left in
    // `.quarto/preview-out/`. Aged, so a second `q2 preview` on the same
    // project keeps its live ones. Single-file mode's root can be a large
    // unrelated directory, so it checks only its own `.quarto/` and never walks.
    if let Some(root) = config.project_root.clone() {
        let single_file = config.single_file.is_some();
        tokio::task::spawn_blocking(move || {
            let max_age = quarto_core::preview_out::SWEEP_MAX_AGE;
            if single_file {
                quarto_core::preview_out::sweep_project_preview_out(&root, max_age);
            } else {
                quarto_core::preview_out::sweep_preview_out(&root, max_age);
            }
        });
    }
    let hub_config = build_hub_config(&config);

    // Phase C.1 hook: once the hub context is ready, spawn the eager
    // capture driver on a blocking worker so the multi-threaded tokio
    // runtime stays free for the HTTP listener and the file watcher.
    // The pipeline futures inside the driver are intentionally `?Send`
    // (see `.claude/rules/wasm.md`); `pollster::block_on` runs them
    // on the spawned thread without requiring `Send`.
    let engine_registry = config.engine_registry.clone();
    // One config carries everything that decides whether and how the engine may run: the
    // policy, the record sources, the writer gate (read from the environment here and nowhere
    // else) and the cache root. The driver and the staleness hook take it by reference; the
    // re-execute handler receives it as an axum `Extension`.
    let re_execute_cfg = config::ReExecuteConfig {
        policy: config.engine_policy,
        sources: config.record_sources.clone(),
        share: config.share,
        record_gate: quarto_core::engine::capture_files::record_writing_enabled(
            quarto_core::engine::capture_files::WriterSurface::Preview,
        ),
        cache_dir: config
            .cache_dir
            .clone()
            .unwrap_or_else(|| config.data_dir.join("captures")),
    };
    // Live-share gate (bd-jhvkwosw): the share task below starts its
    // tunnel only once the server reaches `on_ready`, so the production
    // preset's relay wait never delays the host's own preview, and the
    // join banner prints after the boot URL in every UI mode.
    let (share_ready_tx, share_ready_rx) = tokio::sync::watch::channel(false);

    let registry_for_on_ready = engine_registry.clone();
    let cfg_for_on_ready = re_execute_cfg.clone();
    let project_root_for_scripts = config.project_root.clone();
    let on_ready: server::OnReadyCallback = Box::new(move |ctx| {
        let registry = registry_for_on_ready;
        let cfg = cfg_for_on_ready;
        let runtime: Arc<dyn SystemRuntime> = Arc::new(render_flags::native_runtime());
        let ctx_for_driver = ctx.clone();
        tokio::task::spawn_blocking(move || {
            // bd-w348iu63 (plan D7): run the project's `pre-render`
            // scripts once, at boot, before the eager captures — a
            // script may generate data the engines read. Deliberately
            // never re-run (not on file edits, not on `_quarto.yml`
            // changes; restart the preview to re-run), and
            // post-render scripts don't run in preview at all — both
            // documented deviations from Quarto 1.
            if let Some(root) = &project_root_for_scripts {
                run_boot_pre_render_scripts(root);
            }
            let result = pollster::block_on(capture_driver::record_eager_captures(
                ctx_for_driver,
                runtime,
                registry,
                &cfg,
            ));
            if let Err(e) = result {
                tracing::warn!(error = %e, "eager capture driver failed");
            }
        });
        // Fire the extra hook after the driver is enqueued so callers
        // can rely on it being either in-flight or already done.
        extra_on_ready(ctx);
        // Unblock the live-share tunnel task (a no-op send when not
        // sharing). After `extra_on_ready` so the CLI's editor-mode
        // boot URL prints before the join banner.
        let _ = share_ready_tx.send(true);
    });

    // Phase C.2 hook: after sync_file updates samod with the new
    // bytes, recompute capture staleness against the existing sidecar
    // entry. Like the C.1 driver, the staleness recompute runs the
    // pipeline (non-Send futures), so it dispatches via
    // spawn_blocking + pollster::block_on. Errors are logged.
    //
    // notify-rs (the underlying file watcher on macOS / Linux) emits
    // canonicalized paths from FSEvents/inotify, but `StorageManager`
    // stores the project root as the caller supplied it. Canonicalize
    // both sides before strip_prefix so the comparison holds when the
    // caller passes `/tmp/foo` and the watcher reports
    // `/private/tmp/foo` (the same symlink-resolution issue
    // `sync_file_by_path` already has — see canonicalize note in
    // tests/staleness.rs).
    let registry_for_on_file_changed = engine_registry.clone();
    let cfg_for_on_file_changed = re_execute_cfg.clone();
    let on_file_changed: server::OnFileChangedCallback = Arc::new(move |ctx, abs_path| {
        let Some(project_root_raw) = ctx.storage().project_root().map(|p| p.to_path_buf()) else {
            return;
        };
        let project_root = project_root_raw.canonicalize().unwrap_or(project_root_raw);
        let abs_path_canonical = abs_path.canonicalize().unwrap_or(abs_path);
        let Ok(rel) = abs_path_canonical.strip_prefix(&project_root) else {
            return;
        };
        let rel_path = rel.to_string_lossy().to_string();
        let runtime: Arc<dyn SystemRuntime> = Arc::new(render_flags::native_runtime());
        let registry = registry_for_on_file_changed.clone();
        let cfg = cfg_for_on_file_changed.clone();
        tokio::task::spawn_blocking(move || {
            let result = pollster::block_on(capture_driver::recompute_staleness(
                ctx, runtime, &rel_path, registry, &cfg,
            ));
            if let Err(e) = result {
                tracing::warn!(error = %e, rel_path = %rel_path, "staleness recompute failed");
            }
        });
    });

    // bd-jhvkwosw (live-share Phase 2): when sharing, the tunnel runs
    // on a background task gated on the server's `on_ready` (signaled
    // in the callback above) rather than started inline here. The
    // ticket's inputs (host, port, token, endpoint addr) all exist
    // already, but the production preset's relay wait can run to ~10 s
    // when no relay is reachable — too long to keep the host's own
    // preview from binding and serving. A tunnel start failure is
    // reported on stderr by the task and no longer fails the preview.
    let share_task = if config.share {
        anyhow::ensure!(
            config.port != 0,
            "--share requires a resolved port; the CLI probes a free one before starting \
             the server, library callers must do the same"
        );
        Some(share::spawn_share_task(
            quarto_p2p::TunnelHostConfig::default(),
            config.host.clone(),
            config.port,
            config.allow_edit,
            config::engine_can_run(config.engine_policy, &config.record_sources),
            share_ready_rx,
            |banner| println!("\n{banner}\n"),
        ))
    } else {
        None
    };

    let server_result = server::run_server_with(
        storage,
        hub_config,
        Some(move |router| extend_with_preview(router).layer(axum::Extension(re_execute_cfg))),
        Some(on_ready),
        Some(on_file_changed),
    )
    .await;

    // bd-jhvkwosw: tunnel teardown joins the graceful-shutdown path —
    // after the server (and its final filesystem sync) exits, before
    // the CLI drops its ephemeral TempDir. In normal operation the task
    // finished long ago (it completes once the tunnel is up) and the
    // session shuts down gracefully here; a task still parked on the
    // gate or in its relay wait is aborted instead of awaited, so a
    // Ctrl-C during startup doesn't hang on the ~10 s timeouts.
    // Failure is logged, not fatal; the process is exiting either way.
    if let Some(task) = share_task {
        if task.is_finished() {
            match task.await {
                Ok(Some(session)) => {
                    if let Err(e) = session.shutdown().await {
                        tracing::warn!(error = %e, "live-share tunnel shutdown failed");
                    }
                }
                // The gate never fired (the server failed before
                // on_ready) or the tunnel start failed (already
                // reported on stderr by the task).
                Ok(None) => {}
                Err(e) => tracing::warn!(error = %e, "live-share tunnel task failed"),
            }
        } else {
            task.abort();
        }
    }

    server_result.context("quarto-hub server failed")?;
    Ok(())
}

/// bd-w348iu63: run the project's `project.pre-render` scripts once at
/// preview boot. Failures are reported but never fatal — the preview
/// keeps serving (matching Q1 preview's catch-and-continue), and the
/// fix-it path is "repair the script, restart `q2 preview`".
fn run_boot_pre_render_scripts(project_root: &std::path::Path) {
    use quarto_core::ProjectContext;
    use quarto_core::project::render_scripts;

    let runtime = render_flags::native_runtime();
    let project = match ProjectContext::discover(project_root, &runtime) {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(error = %e, "pre-render scripts: project discovery failed");
            return;
        }
    };
    // Not part of any render summary, so the project's `diagnostics:`
    // policy is applied here (bd-i72u0l3v).
    let mut config_diagnostics: Vec<_> =
        render_scripts::underscore_typo_diagnostics(&project.config)
            .into_iter()
            .chain(quarto_core::project::project_kind_diagnostics(
                &project.config,
            ))
            .chain(project.config.config_diagnostics.iter().cloned())
            .collect();
    quarto_core::diagnostic_policy::DiagnosticPolicy::for_project(&project.config)
        .apply(&mut config_diagnostics);
    for diagnostic in config_diagnostics {
        eprintln!(
            "{}",
            diagnostic.to_text_with_options(None, &stderr_text_options())
        );
    }
    if project.config.pre_render_scripts.is_empty() {
        return;
    }
    let input_files: Vec<PathBuf> = project
        .files
        .iter()
        .map(|f| {
            f.input
                .strip_prefix(&project.dir)
                .map_or_else(|_| f.input.clone(), |r| r.to_path_buf())
        })
        .collect();
    let script_env =
        quarto_core::project::environment::subprocess_env_for_project(&runtime, &project);
    let ctx = render_scripts::RenderScriptsContext {
        project_dir: &project.dir,
        output_dir: &project.output_dir,
        config_path: project.config.config_path.as_deref(),
        extension_manifest_paths: &project.config.extension_manifest_paths,
        profile_config_paths: &project.config.profile_config_paths,
        quarto_profile: quarto_core::project::project_profile::quarto_profile_env_value(
            &project.config.active_config_profiles,
        ),
        render_all: true,
        quiet: false,
        file_count: input_files.len(),
        project_env: &script_env,
    };
    if let Err(parse_error) = render_scripts::run_render_scripts(
        render_scripts::ScriptPhase::PreRender,
        &project.config.pre_render_scripts,
        &ctx,
        &input_files,
    ) {
        eprintln!("{}", parse_error.render_with(&stderr_text_options()));
        eprintln!(
            "note: the preview keeps serving; fix the script and restart `q2 preview` to re-run it."
        );
    }
}

/// Construct the StorageManager. `project_root` decides project vs
/// standalone mode; either way, `config.data_dir` is the storage root.
///
/// Secrets are always ephemeral (bd-tp1l6a0w): the preview is a
/// short-lived embedded hub — loopback only, no auth, per-session data
/// dir by default — so the server/session secrets live in memory only.
/// Nothing is persisted to `hub.json`, and the hub's multi-instance
/// secret-pinning warning does not apply.
fn build_storage(config: &PreviewConfig) -> Result<StorageManager> {
    match &config.project_root {
        Some(root) => StorageManager::new_with_data_dir_ephemeral(root, &config.data_dir)
            .map_err(|e| anyhow::anyhow!("storage init failed: {e}")),
        None => StorageManager::new_standalone_ephemeral(&config.data_dir)
            .map_err(|e| anyhow::anyhow!("storage init failed: {e}")),
    }
}

/// The host's Ctrl-C line: a plain preview vs. an active `--share`
/// session (whose guests lose their tunnel when the host exits).
fn shutdown_message(share: bool) -> &'static str {
    if share {
        "Received Ctrl-C, ending the shared session…"
    } else {
        "Received Ctrl-C, shutting down the preview…"
    }
}

fn build_hub_config(config: &PreviewConfig) -> HubConfig {
    // bd-9cyza5vy: in single-file mode (no `_quarto.yml`), the deck's
    // transitive dependencies aren't found by a dir walk. Resolve the full
    // closure once — included `.qmd` (text) + referenced images (binary) — by
    // running the renderer's own include-expansion natively (quarto-preview has
    // the qmd parser + quarto-core). Supersedes the old direct-image-only
    // `resolve_single_file_assets`.
    let single_file_deps = match (
        config.project_root.as_deref(),
        config.single_file.as_deref(),
    ) {
        (Some(root), Some(rel)) => config::resolve_single_file_deps(
            root,
            rel,
            std::sync::Arc::new(render_flags::native_runtime()),
        ),
        _ => config::SingleFileDeps::default(),
    };

    HubConfig {
        port: config.port,
        host: config.host.clone(),
        peers: Vec::new(),
        // Phase A is engine-less, but file-watching is what makes
        // `q2 preview` responsive to edits — keep it on.
        watch_enabled: true,
        watch_debounce_ms: 500,
        // Phase B.1 (bd-z529): preview wants config / metadata / image /
        // .tsx edits to trigger re-render, not just .qmd. Hub keeps the
        // default narrow filter for backwards compatibility.
        watch_filter: WatchFilter::PreviewBroad,
        // bd-tnm3k: forward single-file mode to the hub so discovery
        // and the watcher stay scoped to the one file the user named.
        single_file: config.single_file.clone(),
        // bd-kjrpya2d: resources-scoped `.html` (embedded example decks)
        // resolved at session start, carried into the VFS as text so the
        // preview iframe post-processor can inline them via `srcdoc`.
        resource_files: config.resource_html_files.clone(),
        // bd-kpuweafo / bd-9cyza5vy: sibling images the deck references —
        // including images inside `{{< include >}}`d files — sync into the VFS
        // like project mode (resolved above via the real expansion pass).
        single_file_assets: single_file_deps.binary_files,
        // bd-9cyza5vy: the deck's transitive `{{< include >}}` closure, synced
        // as invisible text deps so includes expand in the WASM pipeline.
        single_file_text_deps: single_file_deps.qmd_files,
        // Light periodic sync — the user can Ctrl-C any time, and
        // shutdown does a final sync anyway. 5 seconds is a reasonable
        // crash-resilience window for a *preview* invocation.
        sync_interval_secs: Some(5),
        // Preview never wants OIDC: the server binds to loopback only
        // and lives only as long as the foreground CLI invocation.
        auth_config: None,
        allow_insecure_auth: false,
        // SPA owns `/`; hub gets `/ws` only.
        register_root_ws: false,
        // bd-ov4gqk3m: browser edits reach the user's files only when
        // `--allow-edit` was given. Without it the hub is
        // disk-authoritative — document changes from any connected
        // client are never written back to disk.
        disk_write_policy: if config.allow_edit {
            quarto_hub::sync::DiskWritePolicy::WriteBack
        } else {
            quarto_hub::sync::DiskWritePolicy::ReadOnly
        },
        // Host-side Ctrl-C acknowledgment, symmetric with the guest's
        // line in the CLI's run_join. The hub's signal task prints it
        // before teardown begins, so a fast shutdown can't exit the
        // process before the line appears (bd-wj9smyxg).
        shutdown_message: Some(shutdown_message(config.share).to_string()),
        // Preview stays on TCP+WS: browsers can't dial unix sockets.
        socket_path: None,
        socket_group: None,
        socket_allow_uid: Vec::new(),
        upstream: config.upstream.clone(),
        git_tracking: match config.git {
            PreviewGit::Ignore => quarto_hub::git_epochs::GitTracking::Ignore,
            PreviewGit::Track => quarto_hub::git_epochs::GitTracking::Track,
        },
    }
}

/// Hub-router extension that adds the SPA fallback. Anything that
/// doesn't match a hub route (`/api/*`, `/auth/*`, `/ws`, …) falls
/// through to this handler, which serves `index.html` for unknown
/// paths so client-side routing works.
///
/// Pub-visible because the smoke test exercises it directly without
/// spinning up a real hub.
pub fn extend_with_spa<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.fallback(spa_handler)
}

/// Hub-router extension used by the q2 preview server: the SPA
/// fallback (above) plus the Phase C.5 `POST /api/preview/re-execute`
/// endpoint. The route shares the hub's `SharedContext` state via
/// the standard `State<SharedContext>` extractor in the handler.
pub fn extend_with_preview(
    router: Router<quarto_hub::context::SharedContext>,
) -> Router<quarto_hub::context::SharedContext> {
    router
        // bd-kjrpya2d: serve `resources:`-declared embedded-example decks (+
        // their `slides_files/…`) from disk at the artifact-rooted path the
        // embed iframe requests. Takes precedence over the SPA fallback for
        // this prefix; non-resource paths fall through to the SPA index.
        .route(
            "/.quarto/project-artifacts/{*rest}",
            get(artifact_resource_handler),
        )
        .route(
            "/api/preview/re-execute",
            post(re_execute::re_execute_handler),
        )
        // Phase D.6 (bd-kw93.12): SPA fetches the active page's
        // include-shortcode dep set here so it can filter unrelated
        // sibling edits out of `onFileContent`-driven re-renders.
        .route("/api/preview/deps", get(deps::deps_handler))
        // pandoc-wasm H4b (D7): "Download as" for the embedded hub, which
        // carries no pandoc.wasm; renders natively and returns the file.
        // grown by hub-parity Plan 9 into the general download route (odt,
        // typst source and PDF, authorship, captures, scope); the body limit
        // rises to the shared render limit.
        .route(
            "/api/preview/render",
            post(render_download::render_handler).layer(axum::extract::DefaultBodyLimit::max(
                render_helper::BODY_LIMIT,
            )),
        )
        // Plan 9: the inline, supersede-aware PDF for the preview pane.
        .route(
            "/api/preview/pdf",
            post(pdf_preview::pdf_handler).layer(axum::extract::DefaultBodyLimit::max(
                render_helper::BODY_LIMIT,
            )),
        )
        // Plan 7 (P7-D1): document import for the embed; native pandoc runs the
        // reader. The body limit rises to the source cap on this route only.
        .route(
            "/api/preview/import",
            post(import_route::import_handler).layer(axum::extract::DefaultBodyLimit::max(
                import_route::BODY_LIMIT,
            )),
        )
        // bd-b9kzg: SPA fetches accumulated server-side diagnostics
        // (capture-driver / deps-parse / re-execute failures) per
        // page. Merged with the WASM render's own `result.warnings`
        // in the overlay.
        .route(
            "/api/preview/diagnostics",
            get(diagnostics::diagnostics_handler),
        )
        // bd-ov4gqk3m: session-level preview settings the SPA reads
        // once at boot — currently just `allowEdit`, which gates the
        // inline block-editing surface.
        .route("/api/preview/config", get(preview_config_handler))
        // GE-4 (G33): the "paused for git" indicator polls this.
        .route("/api/preview/git-status", get(git_status_handler))
        .fallback(spa_handler)
}

// ─── Handlers ────────────────────────────────────────────────────────────────

/// `GET /api/preview/git-status` (GE-4, G33): whether the hub follows
/// git, whether the gate is closed (`paused`), whether a decision is
/// waiting for the quiet window (`pending`), the names of the markers
/// holding the gate, and the last 20 decisions. Exactly the shape
/// `HubContext::git_status` returns (GE-1 fixes it); web clients show an
/// indicator only.
async fn git_status_handler(
    axum::extract::State(ctx): axum::extract::State<quarto_hub::context::SharedContext>,
) -> Response {
    axum::Json(ctx.git_status()).into_response()
}

/// `GET /api/preview/config` — session-level preview settings the SPA
/// reads once at boot (bd-ov4gqk3m). `allowEdit` mirrors the
/// `--allow-edit` CLI flag; the SPA uses it to enable or fully disable
/// the inline block-editing surface, and the server independently
/// enforces the same setting via [`quarto_hub::sync::DiskWritePolicy`].
///
/// `editorBoot` (bd-7htq16rx) is present only on editor-UI sessions
/// that stashed their share-route boot params via [`set_editor_boot`];
/// `q2 preview --join` reads it through the tunnel to build the
/// guest's boot URL. The viewer SPA ignores the field.
async fn preview_config_handler() -> Response {
    let allow_edit = ALLOW_EDIT.get().copied().unwrap_or(false);
    let mut body = serde_json::json!({ "allowEdit": allow_edit });
    if let Some(boot) = EDITOR_BOOT.get() {
        body["editorBoot"] = serde_json::to_value(boot).expect("EditorBootInfo always serializes");
    }
    // F8: `--to` / `-M` for the browser's renders. Absent when neither
    // flag was given, so a flagless session answers as it always did.
    if let Some(render) = render_flags::get().config_block() {
        body["render"] = render;
    }
    // Live-share plan Phase 2 (bd-ee2fqm95, design decision 5):
    // advertise the embedded bundles' manifest hashes so a `--join`
    // guest can serve byte-identical assets locally. Omitted entirely
    // under SPA_DIR_OVERRIDE — disk-served bytes are not described by
    // the embedded manifest. Fields whose embed has no manifest
    // (placeholder) are absent; a guest treats any absence as
    // "tunnel everything".
    if !spa_dir_override_active() {
        let manifests = asset_manifest::embedded_manifests();
        body["assets"] = serde_json::to_value(AssetsBlock {
            viewer: manifests.viewer,
            editor: manifests.editor,
        })
        .expect("AssetsBlock always serializes");
    }
    axum::Json(body).into_response()
}

/// The UI mode this session serves. Defaults to the viewer when `run()`
/// hasn't stashed a choice (e.g. handler-level tests composing routers
/// directly via [`extend_with_spa`]).
fn current_ui() -> PreviewUi {
    PREVIEW_UI.get().copied().unwrap_or_default()
}

/// The dist-relative path of the Vite-hashed render WASM when the
/// build embedded a real dist carrying exactly one (recorded by
/// `build.rs`; plan `claude-notes/plans/2026-10-13-wasm-embed-dedupe.md`).
/// That file is NOT in [`EMBEDDED_SPA`]'s archive — `build.rs` strips
/// it so the ~36 MB WASM rides the q2 binary exactly once, embedded by
/// the `quarto-wasm-embed` crate (shared with `q2 mcp`'s launcher).
/// [`lookup_embedded`] serves the shared bytes at exactly this path.
const SHARED_WASM_REL: Option<&str> = option_env!("QUARTO_PREVIEW_SHARED_WASM_REL");

/// Resolve `rel` against the embedded bundles for the given UI mode.
///
/// Editor mode looks in the editor embed first, then falls back to the
/// viewer embed — the dedupe seam (Phase 4, bd-jt1etjbn): `build.rs`
/// strips editor-dist files byte-identical to the viewer dist, so
/// shared content-hashed assets are embedded once, in the viewer
/// bundle. Viewer mode never reads the editor embed.
///
/// The final fallback is the shared render-WASM embed
/// ([`SHARED_WASM_REL`]): the hashed WASM path resolves to
/// `quarto-wasm-embed`'s bytes in both UI modes, while any other
/// (e.g. stale-hash) WASM path misses as before.
fn lookup_embedded(ui: PreviewUi, rel: &str) -> Option<&'static [u8]> {
    match ui {
        PreviewUi::Viewer => EMBEDDED_SPA.get(rel),
        PreviewUi::Editor => EMBEDDED_EDITOR.get(rel).or_else(|| EMBEDDED_SPA.get(rel)),
    }
    .or_else(|| {
        if SHARED_WASM_REL == Some(rel) {
            quarto_wasm_embed::wasm_bytes()
        } else {
            None
        }
    })
}

/// The editor embed's `index.html`, when present (real dist or
/// placeholder). Pub-visible test seam: the editor-mode integration
/// test asserts the served body equals this, pinning that `--ui editor`
/// actually flips which embed the fallback serves.
pub fn embedded_editor_index_html() -> Option<&'static str> {
    EMBEDDED_EDITOR
        .get("index.html")
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
}

/// Whether the embedded hub-client editor bundle matches its sources,
/// judged at the last build of this crate (`build.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorEmbedStatus {
    /// Built from the sources as they were when this binary was built.
    Fresh,
    /// The sources changed after the bundle was built.
    Stale,
    /// The bundle has no build stamp (built by hand, or by an older xtask).
    Unstamped,
    /// The stamp exists but is not a valid stamp.
    Unreadable,
    /// No real bundle is embedded (fresh clone), or the check could not
    /// run. The placeholder page already names the fix.
    Placeholder,
}

impl EditorEmbedStatus {
    /// Parse the `QUARTO_EDITOR_EMBED_STATUS` value `build.rs` emits.
    pub fn parse(s: &str) -> Self {
        match s {
            "fresh" => Self::Fresh,
            "stale" => Self::Stale,
            "unstamped" => Self::Unstamped,
            "unreadable" => Self::Unreadable,
            _ => Self::Placeholder,
        }
    }

    /// The warning `q2 preview --ui editor` prints at startup, or
    /// `None` when there is nothing to say.
    pub fn warning(self) -> Option<String> {
        const FIX: &str = "cargo xtask build-hub-client-embed && cargo build --bin q2";
        let problem = match self {
            Self::Fresh | Self::Placeholder => return None,
            Self::Stale => "was built from older hub-client sources than this checkout has",
            Self::Unstamped | Self::Unreadable => {
                "has no valid build stamp, so it cannot be checked against the sources"
            }
        };
        Some(format!(
            "warning: the embedded editor UI {problem}; it may not match this \
             binary. Rebuild it with:\n    {FIX}"
        ))
    }
}

/// The embedded editor bundle's status. See [`EditorEmbedStatus`].
pub fn editor_embed_status() -> EditorEmbedStatus {
    EditorEmbedStatus::parse(env!("QUARTO_EDITOR_EMBED_STATUS"))
}

/// The note announced when `--ui editor` runs without `--allow-edit`
/// (the sandbox composition): session edits sync live to every
/// connected client, but the host's disk stays authoritative — a
/// host-side filesystem change converges the document back to disk
/// content (`quarto-hub/src/sync.rs`), and nothing persists.
pub fn editor_ephemeral_note(allow_edit: bool) -> Option<&'static str> {
    (!allow_edit)
        .then_some("session edits are ephemeral — pass --allow-edit to persist edits to disk")
}

async fn spa_handler(req: axum::http::Request<axum::body::Body>) -> Response {
    let ctx = AssetRequestCtx {
        accept_encoding: req.headers().get(header::ACCEPT_ENCODING),
        is_head: req.method() == Method::HEAD,
    };
    let path = req.uri().path();
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };

    if let Some(Some(override_dir)) = SPA_DIR_OVERRIDE.get() {
        return serve_from_disk(override_dir, rel, ctx).await;
    }

    let ui = current_ui();
    if is_pdfjs_path(rel) {
        return pdfjs_embedded_response(ui, rel, ctx);
    }
    // Try the exact path first (an asset like `assets/index-<hash>.js`).
    if let Some(file) = lookup_embedded(ui, rel) {
        return asset_response(rel, Bytes::from_static(file), embedded_gz(ui, rel), ctx);
    }
    // SPA fallback: any non-asset path gets `index.html` for client-
    // side routing.
    if let Some(index) = lookup_embedded(ui, "index.html") {
        return asset_response(
            "index.html",
            Bytes::from_static(index),
            embedded_gz(ui, "index.html"),
            ctx,
        );
    }
    (StatusCode::NOT_FOUND, "no spa").into_response()
}

/// Runtime-generated gzip bytes for an embedded asset (bd-rem4bpee).
/// The archive embed is identity-only — the precompressed `.gz`
/// siblings stay out of the binary — so the first gzip-accepted
/// request for a compressible file pays the compression, cached per
/// (UI, path) thereafter (`Bytes`, so a cache hit is a refcount bump,
/// not a copy of the ~10 MB WASM gzip). Level 9 matches the
/// precompress pass's `Z_BEST_COMPRESSION` — except above
/// [`LARGE_ASSET_GZIP_THRESHOLD`], where level 6 buys back most of the
/// CPU for a fraction of a percent of bytes. Files the precompress
/// pass skips (already-compressed containers) report None, exactly as
/// when the `.gz` siblings were embedded.
fn embedded_gz(ui: PreviewUi, rel: &str) -> Option<Bytes> {
    if !gz_compressible(rel) {
        return None;
    }
    let identity = lookup_embedded(ui, rel)?;
    let cache = GZ_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (ui, rel.to_string());
    if let Some(hit) = cache.lock().expect("gz cache poisoned").get(&key) {
        return Some(hit.clone());
    }
    let level = if identity.len() as u64 > LARGE_ASSET_GZIP_THRESHOLD {
        // On the ~36 MB render WASM, level 9 costs ~1.7 s of CPU for
        // bytes within 0.6% of level 6's ~0.7 s (measured 2026-10-13).
        flate2::Compression::new(6)
    } else {
        flate2::Compression::best()
    };
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), level);
    std::io::Write::write_all(&mut encoder, identity).expect("gzip encode is infallible");
    let gz = Bytes::from(encoder.finish().expect("gzip finish is infallible"));
    cache
        .lock()
        .expect("gz cache poisoned")
        .insert(key, gz.clone());
    Some(gz)
}

/// Above this identity size, runtime gzip uses level 6 instead of 9:
/// the size penalty on the large assets is a fraction of a percent
/// while the CPU saving is most of the compression time.
const LARGE_ASSET_GZIP_THRESHOLD: u64 = 8 * 1024 * 1024;

/// Prewarm the render WASM's runtime gzip so the browser's first fetch
/// of the session doesn't stall on compressing ~36 MB (bd-rem4bpee
/// regenerates gz responses at runtime; the `.gz` sibling is never
/// embedded). Best-effort and off the serving path: a request that
/// races the prewarm simply computes alongside it.
fn prewarm_shared_wasm_gz(ui: PreviewUi) {
    if let Some(rel) = SHARED_WASM_REL {
        let _ = embedded_gz(ui, rel);
    }
}

/// The runtime gzip cache: (UI, dist-relative path) → gzip bytes.
/// Lookup-only, never iterated (the coding.md HashMap carve-out).
static GZ_CACHE: OnceLock<Mutex<HashMap<(PreviewUi, String), Bytes>>> = OnceLock::new();

/// The gzip skip set: already-compressed containers that never got a
/// `.gz` sibling. Parsed from `scripts/gzip-skip-extensions.txt`, the
/// single source of truth shared with `scripts/precompress-dist.mjs`
/// (which reads the same file at build time) — the runtime gzip path
/// cannot drift from the disk-served wire contract. Lookup-only,
/// never iterated (the coding.md HashMap carve-out).
fn gz_skip_extensions() -> &'static HashSet<&'static str> {
    static SKIP: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SKIP.get_or_init(|| {
        include_str!(concat!(env!("OUT_DIR"), "/gzip-skip-extensions.txt"))
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect()
    })
}

fn gz_compressible(rel: &str) -> bool {
    let ext = rel.rsplit('.').next().unwrap_or("");
    !gz_skip_extensions().contains(ext.to_ascii_lowercase().as_str())
}

/// Serve a `resources:`-declared file from disk at the artifact-rooted path the
/// preview iframe requests (`/.quarto/project-artifacts/<output-relative>`), so
/// embedded-example decks (+ their linked `slides_files/…`) load like a real
/// served page — relative asset resolution and all. (bd-kjrpya2d)
///
/// `rest` is the axum-decoded wildcard (the `<output-relative>` suffix). Only
/// paths in [`RESOURCE_DISK_MAP`] (the declared `resources:` set) are served —
/// the publish trust boundary (bd-teh4hbli); any other `/.quarto/…` path falls
/// through to the SPA index, exactly as before this route existed.
async fn artifact_resource_handler(
    axum::extract::Path(rest): axum::extract::Path<String>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let ctx = AssetRequestCtx {
        accept_encoding: headers.get(header::ACCEPT_ENCODING),
        is_head: method == Method::HEAD,
    };
    if let Some(map) = RESOURCE_DISK_MAP.get()
        && let Some(disk) = map.get(&rest)
        && let Ok(bytes) = tokio::fs::read(disk).await
    {
        return asset_response(&rest, Bytes::from(bytes), disk_gz(disk).await, ctx);
    }
    serve_spa_index(ctx).await
}

/// Is `rel` (a dist-relative path, no leading `/`) inside the bundled pdf.js tree?
fn is_pdfjs_path(rel: &str) -> bool {
    rel == "pdfjs" || rel.starts_with("pdfjs/")
}

/// The one locale file every non-en-US viewer.ftl request is answered with.
const PDFJS_FALLBACK_LOCALE_FILE: &str = "pdfjs/web/locale/en-US/viewer.ftl";

/// Decide which file answers a request for `rel` under `pdfjs/` (P4-D1), given `has`, "does the
/// served tree contain this dist-relative path". Every server of the pdf.js tree (the SPA handler,
/// the `--preview-dir` disk path, the `--join` frontend, the static server) goes through here.
///
/// - an existing path is served as is;
/// - `pdfjs/web/locale/<x>/viewer.ftl` for a locale the tree lacks (the preview binary ships only
///   `en-US`) is answered with the `en-US` file, because pdf.js does not fall back to English by
///   itself and shows empty toolbar labels when the file is missing;
/// - anything else is `None`: the caller answers 404 (not `index.html`).
pub fn resolve_pdfjs_rel(rel: &str, has: impl Fn(&str) -> bool) -> Option<String> {
    if !is_pdfjs_path(rel) {
        return None;
    }
    if has(rel) {
        return Some(rel.to_string());
    }
    let locale = rel
        .strip_prefix("pdfjs/web/locale/")?
        .strip_suffix("/viewer.ftl")?;
    if locale.is_empty() || locale.contains('/') {
        return None;
    }
    has(PDFJS_FALLBACK_LOCALE_FILE).then(|| PDFJS_FALLBACK_LOCALE_FILE.to_string())
}

/// A lookup into a pdf.js tree for the static server: a dist-relative path (`pdfjs/web/viewer.html`)
/// to its bytes. A closure so tests can serve a small in-memory tree on a placeholder build.
pub type PdfjsTree = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// The pdf.js tree embedded in this binary (the preview SPA's pruned copy), or `None` on a
/// placeholder build that carries none.
pub fn embedded_pdfjs_tree() -> Option<PdfjsTree> {
    EMBEDDED_SPA.get("pdfjs/web/viewer.html")?;
    Some(Arc::new(|rel| EMBEDDED_SPA.get(rel).map(<[u8]>::to_vec)))
}

fn pdfjs_not_found() -> Response {
    (StatusCode::NOT_FOUND, "not found").into_response()
}

/// The `/pdfjs/...` branch of [`spa_handler`] for the embedded bundles.
fn pdfjs_embedded_response(ui: PreviewUi, rel: &str, ctx: AssetRequestCtx<'_>) -> Response {
    let Some(served) = resolve_pdfjs_rel(rel, |r| lookup_embedded(ui, r).is_some()) else {
        return pdfjs_not_found();
    };
    let file = lookup_embedded(ui, &served).expect("resolve_pdfjs_rel checked presence");
    asset_response(
        &served,
        Bytes::from_static(file),
        embedded_gz(ui, &served),
        ctx,
    )
}

/// Serve the SPA `index.html` (override dir if set, else the embedded bundle).
/// The index branch of [`spa_handler`], shared with the artifact route's
/// fall-through (a non-resource `/.quarto/…` path got `index.html` before this
/// route existed, so preserve that).
async fn serve_spa_index(ctx: AssetRequestCtx<'_>) -> Response {
    if let Some(Some(override_dir)) = SPA_DIR_OVERRIDE.get() {
        return serve_from_disk(override_dir, "index.html", ctx).await;
    }
    let ui = current_ui();
    if let Some(index) = lookup_embedded(ui, "index.html") {
        return asset_response(
            "index.html",
            Bytes::from_static(index),
            embedded_gz(ui, "index.html"),
            ctx,
        );
    }
    (StatusCode::NOT_FOUND, "no spa").into_response()
}

async fn serve_from_disk(root: &std::path::Path, rel: &str, ctx: AssetRequestCtx<'_>) -> Response {
    let served;
    let rel = if is_pdfjs_path(rel) {
        // Under `/pdfjs/` a miss is a 404 (or the en-US locale alias), never `index.html`.
        match resolve_pdfjs_rel(rel, |r| root.join(r).is_file()) {
            Some(r) => {
                served = r;
                served.as_str()
            }
            None => return pdfjs_not_found(),
        }
    } else {
        rel
    };
    let abs = root.join(rel);
    match tokio::fs::read(&abs).await {
        Ok(bytes) => asset_response(rel, Bytes::from(bytes), disk_gz(&abs).await, ctx),
        Err(_) => {
            // Fallback to index.html for client-side routing.
            let index = root.join("index.html");
            match tokio::fs::read(&index).await {
                Ok(bytes) => {
                    asset_response("index.html", Bytes::from(bytes), disk_gz(&index).await, ctx)
                }
                Err(e) => (StatusCode::NOT_FOUND, e.to_string()).into_response(),
            }
        }
    }
}

/// The precompressed `<file>.gz` sibling of a disk-served file, when
/// present (a dev override dir only has them after an xtask build).
async fn disk_gz(abs: &std::path::Path) -> Option<Bytes> {
    let mut sibling = abs.as_os_str().to_os_string();
    sibling.push(".gz");
    tokio::fs::read(PathBuf::from(sibling))
        .await
        .ok()
        .map(Bytes::from)
}

/// Request-side context for [`asset_response`] content negotiation.
/// Phase 3's join frontend drives the same helper from its raw
/// head-peek, so header, encoding-negotiation, and HEAD semantics live
/// here alone (plan design decisions 2–3 — never fork this logic).
#[derive(Clone, Copy, Default)]
struct AssetRequestCtx<'a> {
    /// Raw `Accept-Encoding` value, when the request carried one.
    accept_encoding: Option<&'a HeaderValue>,
    /// HEAD: emit the negotiated headers (incl. `Content-Length`) with
    /// an empty body.
    is_head: bool,
}

/// The wire parts of an asset response: status, the full header set,
/// and the (possibly empty, for HEAD) body. The axum handlers wrap
/// these in a `Response`; Phase 3's join frontend serializes them onto
/// its raw loopback connection. One builder — header,
/// encoding-negotiation, and HEAD semantics live here alone (plan
/// design decisions 2–3: never fork this logic).
struct AssetResponseParts {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

/// Build the response for a served asset. Owns every header the asset
/// path sets: Content-Type; the cache contract (mirrors
/// `scripts/local-prod-server.mjs` — Vite's content-hashed `assets/*`
/// are immutable, everything else revalidates); gzip content
/// negotiation against a precompressed `<file>.gz` sibling (Phase 1:
/// `.gz`-only, no `.br` — maximum compatibility); and HEAD semantics.
fn asset_response(
    rel: &str,
    bytes: Bytes,
    gz_bytes: Option<Bytes>,
    ctx: AssetRequestCtx<'_>,
) -> Response {
    let parts = asset_response_parts(rel, bytes, gz_bytes, ctx);
    (parts.status, parts.headers, parts.body).into_response()
}

fn asset_response_parts(
    rel: &str,
    bytes: Bytes,
    gz_bytes: Option<Bytes>,
    ctx: AssetRequestCtx<'_>,
) -> AssetResponseParts {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, content_type_for(rel));
    headers.insert(
        header::CACHE_CONTROL,
        if rel.starts_with("assets/") {
            HeaderValue::from_static("public, max-age=31536000, immutable")
        } else {
            HeaderValue::from_static("no-cache")
        },
    );
    // The representation varies on Accept-Encoding whether or not this
    // particular response is the encoded one, so Vary is unconditional.
    headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));

    let body = match (accepts_gzip(ctx.accept_encoding), gz_bytes) {
        (true, Some(gz)) => {
            headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            gz
        }
        _ => bytes,
    };
    // Explicit Content-Length: a HEAD response (empty body) must still
    // describe the representation's size.
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&body.len().to_string()).expect("valid Content-Length"),
    );
    let body = if ctx.is_head { Bytes::new() } else { body };
    AssetResponseParts {
        status: StatusCode::OK,
        headers,
        body,
    }
}

/// Does the `Accept-Encoding` value permit gzip? Token match is
/// case-insensitive; `gzip;q=0` is an explicit refusal (RFC 7231
/// §5.3.4). Deliberately no wildcard (`*`) handling: every browser that
/// speaks gzip names it explicitly.
fn accepts_gzip(value: Option<&HeaderValue>) -> bool {
    let Some(value) = value else { return false };
    let Ok(value) = value.to_str() else {
        return false;
    };
    value.split(',').any(|entry| {
        let mut parts = entry.split(';');
        if !parts
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("gzip")
        {
            return false;
        }
        !parts.any(|param| {
            let param = param.trim();
            let Some(q) = param
                .strip_prefix("q=")
                .or_else(|| param.strip_prefix("Q="))
            else {
                return false;
            };
            q.trim().parse::<f32>().is_ok_and(|q| q <= 0.0)
        })
    })
}

fn content_type_for(path: &str) -> HeaderValue {
    // The canonical table lives in the spa-manifest crate (the asset
    // manifest records it, and Phase 3's local serving must reproduce
    // it exactly — `WebAssembly.compileStreaming` needs
    // `application/wasm`).
    HeaderValue::from_static(spa_manifest::content_type_for(path))
}

/// Diagnostic render options for this process's stderr, per the style
/// resolved once at startup (`quarto_util::output_style`, bd-be8ve52f).
fn stderr_text_options() -> quarto_error_reporting::TextRenderOptions {
    let style = quarto_util::output_style::get().stderr;
    quarto_error_reporting::TextRenderOptions::default()
        .color(style.color)
        .hyperlinks(style.hyperlinks)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ──────────────────────────────────────────────────────────────
    // pdf.js serving (hub-parity Plan 4, P4-D1): the path decision is
    // a pure function over "does the tree contain X", so it is tested
    // on an in-memory tree (EMBEDDED_SPA is the placeholder in
    // `test-suite.yml`).
    // ──────────────────────────────────────────────────────────────

    fn pdfjs_tree() -> HashSet<&'static str> {
        HashSet::from([
            "index.html",
            "pdfjs/web/viewer.html",
            "pdfjs/build/pdf.mjs",
            "pdfjs/web/locale/locale.json",
            "pdfjs/web/locale/en-US/viewer.ftl",
        ])
    }

    #[test]
    fn pdfjs_existing_paths_are_served_as_is() {
        let tree = pdfjs_tree();
        for rel in [
            "pdfjs/web/viewer.html",
            "pdfjs/build/pdf.mjs",
            "pdfjs/web/locale/en-US/viewer.ftl",
        ] {
            assert_eq!(
                resolve_pdfjs_rel(rel, |r| tree.contains(r)).as_deref(),
                Some(rel)
            );
        }
    }

    #[test]
    fn pdfjs_missing_locale_viewer_ftl_is_answered_with_en_us() {
        let tree = pdfjs_tree();
        for rel in [
            "pdfjs/web/locale/de-DE/viewer.ftl",
            "pdfjs/web/locale/zh-CN/viewer.ftl",
        ] {
            assert_eq!(
                resolve_pdfjs_rel(rel, |r| tree.contains(r)).as_deref(),
                Some("pdfjs/web/locale/en-US/viewer.ftl")
            );
        }
    }

    #[test]
    fn pdfjs_other_missing_paths_are_not_found() {
        let tree = pdfjs_tree();
        for rel in [
            "pdfjs",
            "pdfjs/",
            "pdfjs/nope.js",
            "pdfjs/web/locale/de-DE/other.ftl",
            "pdfjs/web/locale//viewer.ftl",
            "pdfjs/web/locale/a/b/viewer.ftl",
            "assets/index.js", // not under pdfjs/: the caller never asks
        ] {
            assert_eq!(resolve_pdfjs_rel(rel, |r| tree.contains(r)), None, "{rel}");
        }
    }

    #[test]
    fn pdfjs_locale_alias_needs_the_en_us_file() {
        let tree = HashSet::from(["pdfjs/web/viewer.html"]);
        assert_eq!(
            resolve_pdfjs_rel("pdfjs/web/locale/de-DE/viewer.ftl", |r| tree.contains(r)),
            None
        );
    }

    // ──────────────────────────────────────────────────────────────
    // Phase 4 (bd-jt1etjbn): `--ui` never touches the write policy.
    // UI × write policy is a real 2×2 — `--ui editor` without
    // `--allow-edit` is the deliberate sandbox mode (session edits
    // sync live, disk stays authoritative).
    // ──────────────────────────────────────────────────────────────

    fn test_config(ui: PreviewUi, allow_edit: bool) -> PreviewConfig {
        PreviewConfig {
            render: Default::default(),
            upstream: None,
            host: "127.0.0.1".to_string(),
            port: 0,
            project_root: None,
            single_file: None,
            data_dir: PathBuf::from("unused"),
            spa_dir_override: None,
            engine_registry: None,
            engine_policy: EnginePolicy::Manual,
            record_sources: quarto_core::record::RecordSources::preview_default(),
            resource_html_files: Vec::new(),
            cache_dir: None,
            allow_edit,
            share: false,
            ui,
            git: PreviewGit::default(),
        }
    }

    #[test]
    fn preview_git_defaults_to_ignore() {
        assert_eq!(PreviewGit::default(), PreviewGit::Ignore);
    }

    #[test]
    fn hub_config_git_track_sets_the_hub_option_and_ignore_leaves_it_off() {
        use quarto_hub::git_epochs::GitTracking;
        let plain = build_hub_config(&test_config(PreviewUi::Viewer, false));
        assert_eq!(plain.git_tracking, GitTracking::Ignore);
        let mut tracking = test_config(PreviewUi::Viewer, false);
        tracking.git = PreviewGit::Track;
        assert_eq!(build_hub_config(&tracking).git_tracking, GitTracking::Track);
    }

    #[test]
    fn shutdown_message_marks_shared_sessions() {
        // The share variant tells the host (and anyone watching) that
        // guests are about to lose their tunnel.
        assert!(shutdown_message(true).contains("ending the shared session"));
        assert!(shutdown_message(false).contains("shutting down the preview"));
    }

    #[test]
    fn hub_config_carries_ctrl_c_shutdown_message() {
        let plain = build_hub_config(&test_config(PreviewUi::Viewer, false));
        assert_eq!(
            plain.shutdown_message.as_deref(),
            Some("Received Ctrl-C, shutting down the preview…")
        );
        let mut sharing = test_config(PreviewUi::Viewer, false);
        sharing.share = true;
        let shared = build_hub_config(&sharing);
        assert_eq!(
            shared.shutdown_message.as_deref(),
            Some("Received Ctrl-C, ending the shared session…")
        );
    }

    #[test]
    fn ui_choice_never_changes_disk_write_policy() {
        use quarto_hub::sync::DiskWritePolicy;
        for ui in [PreviewUi::Viewer, PreviewUi::Editor] {
            let read_only = build_hub_config(&test_config(ui, false));
            assert!(
                matches!(read_only.disk_write_policy, DiskWritePolicy::ReadOnly),
                "{ui:?} without --allow-edit must stay ReadOnly"
            );
            let write_back = build_hub_config(&test_config(ui, true));
            assert!(
                matches!(write_back.disk_write_policy, DiskWritePolicy::WriteBack),
                "{ui:?} with --allow-edit must write back"
            );
        }
    }

    #[test]
    fn editor_ephemeral_note_emitted_only_without_allow_edit() {
        let note = editor_ephemeral_note(false)
            .expect("editor without --allow-edit must emit the ephemeral-session note");
        assert!(
            note.contains("session edits are ephemeral"),
            "note must say what happens: {note}"
        );
        assert!(
            note.contains("--allow-edit"),
            "note must name the fix: {note}"
        );
        assert!(
            editor_ephemeral_note(true).is_none(),
            "no note when edits persist to disk"
        );
    }

    // ──────────────────────────────────────────────────────────────
    // Phase 4: embedded-editor asset lookup + the wasm dedupe
    // contract. The editor embed is stripped of files byte-identical
    // to the viewer embed at the same relative path (build.rs), and
    // the runtime lookup routes those paths to the viewer's copy —
    // that is how one ~38 MB WASM serves both frontends.
    // ──────────────────────────────────────────────────────────────

    #[test]
    fn editor_lookup_serves_editor_index_with_react_mount() {
        let file = lookup_embedded(PreviewUi::Editor, "index.html")
            .expect("the editor embed always has an index.html (real dist or placeholder)");
        let expected = EMBEDDED_EDITOR
            .get("index.html")
            .expect("editor embed index.html");
        assert_eq!(
            file, expected,
            "editor mode must serve the *editor* embed's index, never the viewer's"
        );
        let html = std::str::from_utf8(file).expect("index.html is UTF-8");
        assert!(
            html.contains(r#"id="root""#),
            "even the placeholder must carry the React mount point:\n{html}"
        );
    }

    #[test]
    fn viewer_lookup_never_reads_the_editor_embed() {
        // Viewer mode is Phase-A behavior, byte for byte: any file that
        // exists only in the editor embed must miss in viewer mode.
        for rel in EMBEDDED_EDITOR.paths() {
            if EMBEDDED_SPA.get(rel).is_some() {
                continue; // viewer legitimately has its own copy
            }
            assert!(
                lookup_embedded(PreviewUi::Viewer, rel).is_none(),
                "viewer mode must not serve editor-only asset {rel}"
            );
        }
    }

    #[test]
    fn editor_lookup_falls_back_to_viewer_embed_for_shared_assets() {
        // The dedupe routing: every viewer file the editor embed does
        // not shadow must resolve through the editor lookup with the
        // viewer's bytes. On a placeholder tree the shared set is empty
        // and this loop body never runs; on a built tree the ~38 MB
        // wasm_quarto_hub_client_bg-*.wasm is the load-bearing case.
        for rel in EMBEDDED_SPA.paths() {
            if EMBEDDED_EDITOR.get(rel).is_some() {
                continue; // editor's own copy wins; covered elsewhere
            }
            let served = lookup_embedded(PreviewUi::Editor, rel)
                .unwrap_or_else(|| panic!("shared asset {rel} must fall back to the viewer embed"));
            assert_eq!(
                served,
                EMBEDDED_SPA.get(rel).expect("viewer file"),
                "fallback for {rel} must serve the viewer's bytes"
            );
        }
    }

    // ──────────────────────────────────────────────────────────────
    // Shared render-WASM embed (plan 2026-10-13): the ~36 MB
    // `wasm_quarto_hub_client_bg-*.wasm` is stripped from the viewer
    // archive and served from quarto-wasm-embed, so the q2 binary
    // carries the WASM exactly once (q2 mcp's launcher shares it).
    // ──────────────────────────────────────────────────────────────

    #[test]
    fn stripped_wasm_path_resolves_to_the_shared_embed() {
        let Some(rel) = SHARED_WASM_REL else {
            eprintln!("placeholder or dirty tree (no single hashed wasm); skipping");
            return;
        };
        let shared = quarto_wasm_embed::wasm_bytes()
            .expect("a stripped tree implies the shared crate embedded the wasm");
        assert!(
            EMBEDDED_SPA.get(rel).is_none(),
            "{rel} must be stripped from the viewer archive — one copy in the binary"
        );
        for ui in [PreviewUi::Viewer, PreviewUi::Editor] {
            let served = lookup_embedded(ui, rel)
                .unwrap_or_else(|| panic!("{ui:?} must resolve the stripped wasm path"));
            assert_eq!(served, shared, "{ui:?} must serve the shared embed bytes");
        }
    }

    #[test]
    fn stale_hashed_wasm_path_still_misses() {
        // A URL hashed by an earlier build must not resolve to the
        // current wasm — content-addressed caching depends on the miss.
        let bogus = "assets/wasm_quarto_hub_client_bg-DEADbeef00.wasm";
        if SHARED_WASM_REL == Some(bogus) {
            return; // cannot happen (not a real hash); keeps the intent honest
        }
        assert!(lookup_embedded(PreviewUi::Viewer, bogus).is_none());
        assert!(lookup_embedded(PreviewUi::Editor, bogus).is_none());
    }

    #[test]
    fn prewarm_populates_the_wasm_gz_cache() {
        let Some(rel) = SHARED_WASM_REL else {
            eprintln!("placeholder or dirty tree (no single hashed wasm); skipping");
            return;
        };
        quarto_wasm_embed::wasm_bytes()
            .expect("a stripped tree implies the shared crate embedded the wasm");
        prewarm_shared_wasm_gz(PreviewUi::Viewer);
        let cache = GZ_CACHE.get().expect("prewarm initializes the gz cache");
        assert!(
            cache
                .lock()
                .expect("gz cache poisoned")
                .contains_key(&(PreviewUi::Viewer, rel.to_string())),
            "the WASM gzip must be cached after prewarm"
        );
    }

    // ──────────────────────────────────────────────────────────────
    // tar.zst archive embed (bd-rem4bpee): the bundles embed as
    // identity-only tar.zst archives, decompressed lazily on first
    // asset request; gzip responses are generated at runtime, so no
    // `.gz` sibling may ride along in the binary.
    // ──────────────────────────────────────────────────────────────

    #[test]
    fn embedded_bundles_hold_no_gz_siblings() {
        for (label, bundle) in [("viewer", &EMBEDDED_SPA), ("editor", &EMBEDDED_EDITOR)] {
            for rel in bundle.paths() {
                assert!(
                    !rel.ends_with(".gz"),
                    "{label} embed carries precompressed sibling {rel} — \
                     the archive embed is identity-only"
                );
            }
        }
    }

    #[test]
    fn gz_compressible_mirrors_the_precompress_skip_set() {
        // The runtime gzip path must match the precompress pass's skip
        // set exactly: those files never had a `.gz` sibling, so
        // gzipping them at runtime would change the wire contract. Both
        // sides parse `scripts/gzip-skip-extensions.txt`; derive the
        // skipped cases from that file so an edit to it is tested
        // automatically, and assert the precompress script still
        // consumes the file (guards against someone re-inlining a
        // private list there).
        let precompress_src = include_str!("../../../scripts/precompress-dist.mjs");
        assert!(
            precompress_src.contains("gzip-skip-extensions.txt"),
            "precompress-dist.mjs must read the shared skip-set file"
        );
        let skip_file = include_str!(concat!(env!("OUT_DIR"), "/gzip-skip-extensions.txt"));
        let mut skipped_count = 0;
        for ext in skip_file
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            skipped_count += 1;
            assert!(
                !gz_compressible(&format!("a.{ext}")),
                "{ext} is an already-compressed container"
            );
        }
        assert!(
            skipped_count >= 10,
            "skip file parsed suspiciously few entries ({skipped_count}) — parser broken?"
        );
        for compressible in [
            "a.js", "a.css", "a.wasm", "a.html", "a.svg", "a.ttf", "a.json",
        ] {
            assert!(
                gz_compressible(compressible),
                "{compressible} must be gzipped at runtime"
            );
        }
    }

    #[test]
    fn embedded_gz_gunzips_to_identity() {
        // index.html exists on both tree states (real dist and
        // placeholder), so this runs everywhere.
        let identity = lookup_embedded(PreviewUi::Viewer, "index.html")
            .expect("index.html is always embedded");
        let gz = embedded_gz(PreviewUi::Viewer, "index.html").expect("index.html is compressible");
        let mut decoded = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(gz.as_ref()), &mut decoded)
            .expect("runtime-generated gz gunzips");
        assert_eq!(
            decoded, identity,
            "runtime gz must decode to the identity bytes"
        );
    }

    #[test]
    fn embedded_gz_none_for_already_compressed_types() {
        // Holds on both tree states: the extension check precedes any
        // lookup, so even a missing file must report None here.
        assert!(embedded_gz(PreviewUi::Viewer, "assets/x.woff2").is_none());
        assert!(embedded_gz(PreviewUi::Viewer, "assets/x.png").is_none());
    }

    #[test]
    fn editor_embed_holds_no_byte_identical_duplicates_of_viewer_files() {
        // The build.rs strip contract behind the dedupe: anything
        // byte-identical at the same rel path in both dists must have
        // been stripped from the editor embed (it is served via the
        // viewer fallback instead). Guards against a naive double-embed
        // quietly re-adding ~38 MB to the binary.
        for rel in EMBEDDED_EDITOR.paths() {
            if let Some(viewer_bytes) = EMBEDDED_SPA.get(rel) {
                assert_ne!(
                    viewer_bytes,
                    EMBEDDED_EDITOR.get(rel).expect("editor file"),
                    "{rel} is byte-identical in both embeds — build.rs should have stripped it \
                     from the editor embed"
                );
            }
        }
    }

    #[test]
    fn editor_embed_warning_names_the_fix_only_when_there_is_a_problem() {
        use super::EditorEmbedStatus as S;
        assert_eq!(S::Fresh.warning(), None);
        assert_eq!(S::Placeholder.warning(), None);
        for bad in [S::Stale, S::Unstamped, S::Unreadable] {
            let w = bad.warning().expect("a problem status warns");
            assert!(w.contains("cargo xtask build-hub-client-embed"), "{w}");
            assert!(w.contains("cargo build --bin q2"), "{w}");
        }
        assert!(S::Stale.warning().unwrap().contains("older"));
    }

    #[test]
    fn editor_embed_status_parses_what_build_rs_emits() {
        use super::EditorEmbedStatus as S;
        assert_eq!(S::parse("fresh"), S::Fresh);
        assert_eq!(S::parse("stale"), S::Stale);
        assert_eq!(S::parse("unstamped"), S::Unstamped);
        assert_eq!(S::parse("unreadable"), S::Unreadable);
        assert_eq!(S::parse("placeholder"), S::Placeholder);
        assert_eq!(S::parse("garbage"), S::Placeholder);
    }
}
