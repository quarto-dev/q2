//! `q2 preview` — Q2 replacement for the TypeScript Quarto `quarto
//! preview` command.
//!
//! Phase A (bd-mflk): boots an ephemeral hub server, serves the
//! q2-preview SPA on the same port, prints the launch URL, and
//! blocks until Ctrl-C. The hub's samod ws is at `/ws`; the SPA's
//! React mount is at `/`. The SPA fetches the project's index
//! document id from hub's `/health` endpoint at boot, then connects
//! samod through `/ws`.

use std::net::TcpListener as StdTcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use quarto_preview::{
    EnginePolicy, PreviewConfig,
    config::{
        engine_policy_with_overlay, read_engine_policy_from_project, resolve_project_resource_html,
    },
};
use tempfile::TempDir;
use tracing::info;

/// Concrete shape passed through from clap.
///
/// Mirrors the Phase A flag set in `claude-notes/plans/2026-05-13-q2-
/// preview-phase-a.md` §A.1.
pub struct PreviewArgs {
    /// Project root or single file to preview. Default: current dir.
    pub path: Option<PathBuf>,
    /// Port to listen on. Default: probe an OS-assigned free port.
    pub port: Option<u16>,
    /// Host to bind to. Default: 127.0.0.1 (loopback only).
    pub host: Option<String>,
    /// Skip the browser-open step.
    pub no_browser: bool,
    /// Open the preview in this browser instead of the system
    /// default (`--browser <name>`). clap makes it conflict with
    /// `--no-browser`, so the two never both reach here.
    pub browser: Option<String>,
    /// Override the ephemeral samod storage dir. Default: a fresh
    /// `tempfile::TempDir` that's deleted on shutdown.
    pub data_dir: Option<PathBuf>,
    /// Override the embedded SPA bundle with a disk path. Mirrors
    /// `QUARTO_TRACE_VIEWER_DIR`.
    pub preview_dir: Option<PathBuf>,
    /// Run standalone (no local project mode).
    pub no_project: bool,
    /// Allow edits made in the preview UI to be written back to the
    /// files on disk (bd-ov4gqk3m). Off by default: without it the
    /// preview is read-only end to end.
    pub allow_edit: bool,
    /// Share this preview session over an end-to-end encrypted iroh
    /// tunnel (bd-jhvkwosw). The server prints a `q2preview…` join
    /// string; the HTTP port itself stays loopback-bound.
    pub share: bool,
    /// Which embedded frontend the server serves (`--ui`, live-share
    /// plan Phase 4, bd-jt1etjbn): the read-only preview SPA (default)
    /// or the full hub-client editor. Never changes the write policy.
    pub ui: quarto_preview::PreviewUi,
    /// `--to`, as `q2 render --to` (F8). Applies to the viewer UI only.
    pub to: Option<String>,
    /// `-M/--metadata` arguments, unparsed, as `q2 render -M` (F8).
    pub metadata: Vec<String>,
    /// `--profile` values, as `q2 render --profile` (F8).
    pub profile: Vec<String>,
    /// `--hub-url` and `--project` (bd-yq3awhmw): mirror that project from
    /// an existing sync server instead of serving a local directory.
    pub upstream: Option<(String, String)>,
}

/// `--to`, `-M` and `--profile` belong to the read-only viewer: the editor
/// has its own settings UI, so the combination is refused instead of
/// silently ignored (F8-D1). clap cannot condition a conflict on the value
/// of `--ui`, so the dispatch calls this.
pub fn reject_render_flags_with_editor(
    ui: quarto_preview::PreviewUi,
    to: Option<&str>,
    metadata: &[String],
    profile: &[String],
) -> Result<()> {
    if ui != quarto_preview::PreviewUi::Editor {
        return Ok(());
    }
    if to.is_some() {
        refuse("--to")?;
    }
    if !metadata.is_empty() {
        // The server applies the host-policy TeX keys itself, so the editor accepts those and
        // only those (plan 8.4); any other key needs an editor-side overlay (bd-y9t3phy4).
        let overlay = quarto_core::metadata_flag::parse_metadata_flags(metadata)
            .map_err(|e| anyhow::anyhow!(e))?;
        if !only_host_policy_keys(overlay.as_ref()) {
            refuse("-M/--metadata")?;
        }
    }
    if !profile.is_empty() {
        refuse("--profile")?;
    }
    Ok(())
}

fn refuse(flag: &str) -> Result<()> {
    let accepted = quarto_preview::host_tex::HOST_KEYS.join(", ");
    anyhow::bail!(
        "{flag} does not combine with --ui editor: the editor has its own settings UI. The only \
         -M keys the editor accepts are the TeX host-policy keys ({accepted}); use the default \
         --ui viewer for anything else"
    )
}

/// Every key of the `-M` overlay is a host-policy TeX key, at the top level or under
/// `format.<name>.`.
fn only_host_policy_keys(overlay: Option<&serde_json::Value>) -> bool {
    use quarto_preview::host_tex::is_host_key;
    let Some(serde_json::Value::Object(map)) = overlay else {
        return true;
    };
    map.iter().all(|(k, v)| match (k.as_str(), v) {
        ("format", serde_json::Value::Object(formats)) => formats
            .values()
            .all(|f| matches!(f, serde_json::Value::Object(m) if m.keys().all(|k| is_host_key(k)))),
        (k, _) => is_host_key(k),
    })
}

/// Parse and vet the render flags of a viewer session (F8-D1, D3, D4, D6).
///
/// A malformed `-M` is an error here, before the server starts. When any
/// flag is given, the resolved format is judged by the same servable gate
/// as `--static` (an epub, docx or pptx format is refused, once). Startup
/// notices go to stderr: `book-scope` is ignored by the live preview, and
/// `--profile` reaches the native routes only.
fn resolve_render_flags(
    to: &Option<String>,
    metadata: &[String],
    profile: &[String],
    project_root: Option<&Path>,
    single_file: Option<&Path>,
) -> Result<quarto_preview::RenderFlags> {
    let overlay = quarto_core::metadata_flag::parse_metadata_flags(metadata)
        .map_err(|e| anyhow::anyhow!(e))?;
    let flags = quarto_preview::RenderFlags {
        to: to.clone(),
        metadata: overlay,
        profile: profile.to_vec(),
    };
    if to.is_none() && metadata.is_empty() && profile.is_empty() {
        return Ok(flags);
    }
    if let Some(root) = project_root {
        let input = match single_file {
            Some(rel) => root.join(rel),
            None => root.to_path_buf(),
        };
        let base = super::render::RenderArgs {
            to: to.clone(),
            metadata: metadata.to_vec(),
            profile: profile.to_vec(),
            ..super::render::RenderArgs::default()
        };
        super::preview_static::check_servable(&input, &base)?;
    }
    if let Some(serde_json::Value::Object(map)) = &flags.metadata
        && map.contains_key("book-scope")
    {
        eprintln!(
            "note: `-M book-scope` is ignored by the live preview, which renders one page at a time"
        );
    }
    if !profile.is_empty() {
        eprintln!(
            "note: --profile applies to the native routes (PDF, downloads, project settings); \
             the browser's html preview renders from the synced project and ignores it"
        );
    }
    Ok(flags)
}

/// The host's record source list for `q2 preview`: `-M 'execute: {record-sources: ...}'`, else
/// the preview default (`cache,q2,engine`). A document's own `execute: record-sources` is read
/// per document later; under `--share` this list is the ceiling it may not widen. Called before
/// anything is printed or bound, so a bad entry fails at the start.
fn resolve_record_sources(
    metadata: Option<&serde_json::Value>,
    project_root: Option<&Path>,
    profile: &[String],
) -> Result<quarto_core::record::RecordSources> {
    use quarto_core::record::{CommandSources, host_record_sources};
    let cwd = std::env::current_dir().context("reading the working directory")?;
    let base = project_root.unwrap_or(&cwd);
    let resolved = host_record_sources(
        metadata,
        base,
        base,
        &quarto_preview::render_flags::native_runtime_for(profile),
        &CommandSources::PREVIEW,
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    for note in &resolved.notes {
        eprintln!("info: {}", note.text);
    }
    Ok(resolved.sources)
}

/// The whole-compile TeX budget of a preview, from `QUARTO_PREVIEW_TEX_TIMEOUT` (D33): whole
/// seconds, `0` for no deadline, 600 seconds when unset. Anything else stops the server from
/// starting, with a message that names the accepted form.
fn parse_tex_timeout(raw: Option<&str>) -> Result<Option<std::time::Duration>> {
    let Some(raw) = raw else {
        return Ok(Some(quarto_preview::DEFAULT_TEX_DEADLINE));
    };
    match raw.parse::<u64>() {
        Ok(0) => Ok(None),
        Ok(secs) => Ok(Some(std::time::Duration::from_secs(secs))),
        Err(_) => anyhow::bail!(
            "QUARTO_PREVIEW_TEX_TIMEOUT must be whole seconds (for example 1200), or 0 for no \
             deadline; got `{raw}`"
        ),
    }
}

/// [`parse_tex_timeout`] on the process environment.
fn tex_timeout_from_env() -> Result<Option<std::time::Duration>> {
    match std::env::var("QUARTO_PREVIEW_TEX_TIMEOUT") {
        Ok(raw) => parse_tex_timeout(Some(&raw)),
        Err(std::env::VarError::NotPresent) => parse_tex_timeout(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            anyhow::bail!("QUARTO_PREVIEW_TEX_TIMEOUT must be whole seconds, not non-Unicode text")
        }
    }
}

/// Warn when `engine` is listed under `preview.engine: off`: the engine will not run (the
/// guard itself lives in the preview crate).
/// `preview.engine: auto` runs a document's code on every save. Under `--share` a guest with
/// edit access changes the document, so their edits would run on the host.
fn warn_auto_under_share(share: bool, policy: EnginePolicy) {
    if share && policy == EnginePolicy::Auto {
        tracing::warn!("`preview.engine` is `auto` under `--share`: guest edits run host code");
        eprintln!(
            "warning: `preview.engine` is `auto` and this preview is shared: a guest's edits \
             to a document will run its code on this machine"
        );
    }
}

/// Startup messages for a shared preview that can compile TeX (plan 8.4, D34): live share is a
/// full-trust mode, and the host's `-M latex-auto-install:true` opens package installation to
/// guests' documents.
fn tex_share_notices(share: bool, tex_found: bool, auto_install: Option<bool>) -> Vec<String> {
    let mut out = Vec::new();
    if !share {
        return out;
    }
    if tex_found {
        out.push(
            "note: this preview is shared and TeX is installed: guests' documents are compiled \
             with TeX on this machine, which can read any file TeX can read. Share only with \
             people you trust"
                .to_string(),
        );
    }
    if auto_install == Some(true) {
        out.push(
            "warning: `-M latex-auto-install:true` and this preview is shared: a guest's \
             document can make this machine install TeX packages"
                .to_string(),
        );
    }
    out
}

fn warn_engine_under_off(list: &quarto_core::record::RecordSources, policy: EnginePolicy) {
    if policy == EnginePolicy::Off && list.contains_engine() {
        tracing::warn!(
            "`engine` is in `execute: record-sources` but `preview.engine` is `off`: the engine will not run"
        );
        eprintln!(
            "warning: `engine` is in `execute: record-sources` but `preview.engine` is `off`; \
             the engine will not run"
        );
    }
}

pub fn execute(args: PreviewArgs) -> Result<()> {
    // Multi-threaded runtime for the same reasons quarto hub uses
    // one: samod, websockets, file watching, periodic sync.
    let runtime = tokio::runtime::Runtime::new()?;
    // bd-hxhnnlzs: hold a kernel scope for the server's lifetime. It is a
    // retaining scope (bd-i7yz08uh): each previewed document keeps its own
    // warm kernel, with its state, for its next re-render, as Quarto 1's
    // keepalive daemon does. It drops after `block_on` returns (the hub
    // server resolves SIGINT/SIGTERM/Ctrl-C into a graceful return),
    // outside the runtime — so kernels get the polite `shutdown_request`
    // path before the kill backstop.
    let _kernel_scope = quarto_core::engine::jupyter::kernel_scope_retaining();
    runtime.block_on(run(args))
}

/// Guest-mode argument shape for `q2 preview --join <TICKET>` (live-share
/// plan Phase 3, bd-6y0p1bne). Deliberately tiny: the guest has no local
/// project, hub, or disk surface — clap rejects every host-mode flag.
pub struct JoinArgs {
    /// The `q2preview…` join string printed by `q2 preview --share`.
    pub ticket: String,
    /// Local proxy port. Default: OS-assigned.
    pub port: Option<u16>,
    /// Local proxy bind host. Default: 127.0.0.1.
    pub host: Option<String>,
    /// Skip the browser-open step.
    pub no_browser: bool,
    /// Open the session in this browser instead of the system
    /// default (`--browser <name>`).
    pub browser: Option<String>,
}

pub fn execute_join(args: JoinArgs) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(run_join(args))
}

/// `q2 preview --print-asset-manifest-hashes` (hidden): print the
/// top-level hash of each embedded SPA asset manifest, one per line.
/// Release CI runs this on every per-platform build and fails the
/// release on drift — a cross-platform hash mismatch is safe at
/// runtime (guests tunnel) but silently disables local asset serving
/// for cross-platform share pairs (live-share plan Phase 2,
/// bd-ee2fqm95). `none` means the embed is a placeholder carrying no
/// manifest.
pub fn print_asset_manifest_hashes() -> Result<()> {
    fn fmt(hash: &Option<String>) -> &str {
        hash.as_deref().unwrap_or("none")
    }
    let manifests = quarto_preview::embedded_manifests();
    println!("viewer: {}", fmt(&manifests.viewer));
    println!("editor: {}", fmt(&manifests.editor));
    Ok(())
}

async fn run(args: PreviewArgs) -> Result<()> {
    // Project mode is the default (epic plan Q5); --no-project is
    // the explicit standalone-server escape hatch. Canonicalize so
    // log lines and error messages don't show whatever relative form
    // the user typed.
    // Phase D.2 (bd-kw93.13): split out the "what file did the user
    // ask for" signal from the project root. `initial_page` is None
    // unless we can confidently identify a specific page to seed in
    // the SPA — typically: user gave a file inside a _quarto.yml
    // project, OR the project root has an `index.qmd`.
    // bd-yq3awhmw: `--hub-url` runs the hub standalone and mirrors the
    // remote project; clap has already rejected a path and --no-project.
    let upstream = args
        .upstream
        .as_ref()
        .map(
            |(url, project)| -> Result<quarto_hub::upstream::UpstreamConfig> {
                Ok(quarto_hub::upstream::UpstreamConfig {
                    url: url.clone(),
                    index_doc_id: parse_project_ref(project)?,
                    token_source: None,
                    record: Default::default(),
                })
            },
        )
        .transpose()?;
    let (project_root, initial_page, single_file) = if args.no_project || upstream.is_some() {
        if args.path.is_some() {
            anyhow::bail!("--no-project and a positional path are mutually exclusive");
        }
        (None, None, None)
    } else {
        let raw = args
            .path
            .unwrap_or_else(|| std::env::current_dir().expect("cwd"));
        let canonical = quarto_system_runtime::canonicalize(&raw)
            .with_context(|| format!("resolving project root {}", raw.display()))?;
        let resolved = resolve_project_and_initial_page(&canonical)?;
        (
            Some(resolved.root),
            resolved.initial_page,
            resolved.single_file,
        )
    };

    // F8: `--to`, `-M` and `--profile`. A malformed `-M` fails here, before
    // any port is probed or server started; an unservable format is refused
    // once, up front, as `--static` does.
    let render_flags = resolve_render_flags(
        &args.to,
        &args.metadata,
        &args.profile,
        project_root.as_deref(),
        single_file.as_deref(),
    )?;

    let record_sources = resolve_record_sources(
        render_flags.metadata.as_ref(),
        project_root.as_deref(),
        &render_flags.profile,
    )?;
    // Read once, before anything is bound, so a bad value fails at the start.
    let tex_deadline = tex_timeout_from_env()?;

    // Each invocation gets a fresh `TempDir` by default — when this
    // `_temp` binding drops at function end (or after Ctrl-C), the
    // directory + its samod store are removed. `--data-dir` lets the
    // user reuse a persistent dir if they need crash-resilience
    // across restarts.
    let (data_dir, _temp): (PathBuf, Option<TempDir>) = match args.data_dir {
        Some(p) => (p, None),
        None => {
            let temp =
                TempDir::with_prefix("q2-preview-").context("creating ephemeral data dir")?;
            (temp.path().to_path_buf(), Some(temp))
        }
    };

    let host = args.host.unwrap_or_else(|| "127.0.0.1".to_string());

    // Resolve port. `0` would let the OS pick at bind time, but we
    // want to print the URL *before* the long-running server starts,
    // which means knowing the port up front. Pre-bind a throwaway
    // TcpListener at the chosen port (or 0), capture the resolved
    // value, drop the listener — there's a tiny race where another
    // process could steal the port before run_server rebinds, but
    // for a foreground developer tool that's an acceptable trade-off.
    // `--port 0` and an absent `--port` are equivalent: both mean
    // "let the OS pick a free port." We probe up front so the URL
    // we print is reachable.
    let port = match args.port {
        Some(0) | None => probe_free_port(&host)?,
        Some(p) => p,
    };

    // Phase D.1 (bd-kw93.8): when the user pinned a *specific* port,
    // pre-probe to produce a friendlier error than the raw bind
    // failure that bubbles out of `run_server_with`. There's a tiny
    // race between this probe and the server's actual bind (another
    // process could steal the port), but the failure mode there is
    // the same opaque bind error we get today, so we're strictly
    // better off. `--port 0` is the documented "let the OS pick"
    // escape hatch — that takes the `probe_free_port` path so the
    // printed URL carries the real bound port instead of `:0`.
    if let Some(p) = args.port
        && p != 0
    {
        validate_explicit_port(&host, p)?;
    }

    // Phase D.2: encode the initial page (if any) as `?page=<rel>`
    // so the SPA's `pickInitialPage` helper can seed `activeFile`.
    //
    // Phase 4 (bd-jt1etjbn): only viewer mode can print its boot URL
    // here. The editor boot URL is the hub-client share route, which
    // needs the index document id — that only exists once the hub is
    // up, so editor mode defers the print + browser-open into the
    // server's `on_ready` callback below (which fires after the bind but
    // before the listener serves, the same print-before-accept contract as
    // here).
    match args.ui {
        quarto_preview::PreviewUi::Viewer => {
            let url = build_boot_url(&host, port, initial_page.as_deref());
            info!(%url, "starting q2 preview server");
            println!();
            println!("  q2 preview");
            if let Some(up) = &upstream {
                println!("  {}", mirror_note(up, args.allow_edit));
            }
            println!("  → {url}");
            println!();

            // Phase D.1 (bd-kw93.8): actually open a browser tab, gated on
            // the server accepting connections (bd-a6dvrdg1 — see
            // `spawn_browser_open_when_ready`). Failure to open is logged +
            // non-fatal (the URL is already printed for copy-paste).
            // Suppressed by --no-browser.
            if !args.no_browser {
                spawn_browser_open_when_ready(host.clone(), port, url, args.browser.clone());
            }
        }
        quarto_preview::PreviewUi::Editor => {
            info!("starting q2 preview server (editor UI)");
            println!();
            println!("  q2 preview — editor UI");
            if let Some(warning) = quarto_preview::editor_embed_status().warning() {
                eprintln!("{warning}");
            }
            if let Some(up) = &upstream {
                println!("  {}", mirror_note(up, args.allow_edit));
            } else if let Some(note) = quarto_preview::editor_ephemeral_note(args.allow_edit) {
                println!("  {note}");
            }
        }
    }

    // Phase C.6: read `preview.engine` from `_quarto.yml` so the
    // driver knows whether to skip eager execution (`off`) or auto-
    // re-execute on edits (`auto`). Single-file projects with no
    // `_quarto.yml` get `Manual` (the safe pre-C.6 default).
    // Every native site goes through the factory, so `--profile` reaches
    // them all (F8-D6).
    let session_runtime = quarto_preview::render_flags::native_runtime_for(&render_flags.profile);
    let project_policy = match project_root.as_deref() {
        Some(root) => read_engine_policy_from_project(root, &session_runtime, None),
        None => EnginePolicy::Manual,
    };
    // `-M 'preview: {engine: auto}'` wins over `_quarto.yml`, and is the only way a standalone
    // document (no `_quarto.yml`) gets anything but `manual`. An unknown value fails here.
    let engine_policy = engine_policy_with_overlay(project_policy, render_flags.metadata.as_ref())
        .map_err(|e| anyhow::anyhow!(e))?;
    warn_auto_under_share(args.share, engine_policy);
    for line in tex_share_notices(
        args.share,
        args.share && quarto_core::stage::stages::tex_engine_available(),
        quarto_preview::host_tex::HostTexPolicy::from_overlay(
            render_flags.metadata.as_ref(),
            args.share,
        )
        .settings
        .latex_auto_install,
    ) {
        eprintln!("{line}");
    }
    info!(?engine_policy, "resolved preview engine policy");
    warn_engine_under_off(&record_sources, engine_policy);

    // bd-kjrpya2d (part 2): resolve the `.html` files made visible by
    // `project.resources:` so the hub carries them into the VFS source
    // tree. The preview iframe post-processor reads them there and
    // inlines embedded example decks via `srcdoc` (there is no disk
    // server to answer the iframe's request in preview). Single-file
    // mode has no `_quarto.yml`, hence no project resources.
    let resource_html_files = match project_root.as_deref() {
        Some(root) => resolve_project_resource_html(root, &session_runtime, None),
        None => Vec::new(),
    };
    info!(
        resource_html_count = resource_html_files.len(),
        "resolved resources-scoped .html for VFS sync"
    );

    let config = PreviewConfig {
        host,
        port,
        project_root,
        single_file,
        initial_page: initial_page.clone(),
        data_dir,
        spa_dir_override: args.preview_dir,
        // CLI uses the default engine registry; tests substitute a
        // passthrough engine via the integration-test surface.
        engine_registry: None,
        engine_policy,
        record_sources,
        tex_deadline,
        resource_html_files,
        // Phase C.7: derive the capture cache dir from `data_dir`
        // (per-session; tracked as a follow-up for per-project reuse).
        cache_dir: None,
        allow_edit: args.allow_edit,
        share: args.share,
        ui: args.ui,
        render: render_flags,
        upstream,
    };

    // Host-side Ctrl-C acknowledgment, symmetric with the guest's line
    // in run_join: printed by the hub's own signal task via
    // `HubConfig::shutdown_message` (set in quarto-preview's
    // build_hub_config from `args.share`). Printing there — on the
    // shutdown critical path — keeps a fast teardown from exiting the
    // process before the line appears (bd-wj9smyxg).
    match args.ui {
        quarto_preview::PreviewUi::Viewer => quarto_preview::run(config).await,
        quarto_preview::PreviewUi::Editor => {
            // Phase 4 (bd-jt1etjbn): the share-route boot URL needs the
            // index doc id, which exists only server-side. `on_ready`
            // channels it back: build the URL there, print it, and gate
            // the browser-open on the same accept probe viewer mode uses.
            let host_for_ready = config.host.clone();
            let project_name = config
                .project_root
                .as_deref()
                .and_then(|r| r.file_name())
                .map_or_else(
                    || "q2 preview".to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
            let no_browser = args.no_browser;
            let browser = args.browser.clone();
            quarto_preview::run_with_on_ready(config, move |ctx| {
                let paths: Vec<String> = ctx.index().get_all_files().into_keys().collect();
                let url = match pick_editor_file(initial_page.as_deref(), &paths) {
                    Some(file) => {
                        // bd-7htq16rx: hand `--join` guests the same
                        // boot params via /api/preview/config so they
                        // boot the share route (skipping the project-set
                        // setup screen) instead of the editor's root
                        // route, which can never join the document.
                        quarto_preview::set_editor_boot(quarto_preview::EditorBootInfo {
                            index_doc_id: ctx.index().document_id(),
                            file: file.clone(),
                            name: project_name.clone(),
                        });
                        build_editor_boot_url(
                            &host_for_ready,
                            port,
                            &ctx.index().document_id(),
                            &file,
                            &project_name,
                        )
                    }
                    None => {
                        // No `.qmd` to seed the share route with (e.g.
                        // --no-project): boot to the editor's project
                        // selector instead of a broken share link.
                        tracing::warn!(
                            "no .qmd file found to open in the editor; \
                             booting to the project selector"
                        );
                        format!("http://{host_for_ready}:{port}/")
                    }
                };
                info!(%url, "editor UI ready");
                println!("  → {url}");
                println!();
                if !no_browser {
                    spawn_browser_open_when_ready(
                        host_for_ready.clone(),
                        port,
                        url,
                        browser.clone(),
                    );
                }
            })
            .await
        }
    }
}

/// Guest path (live-share plan Phase 3, bd-6y0p1bne): parse the join
/// string, dial the host over iroh, serve the session on a local
/// loopback proxy, and report connection status until Ctrl-C. Bypasses
/// project resolution, the TempDir, and the hub entirely — the *host's*
/// preview server serves everything through the tunnel.
#[derive(Debug)]
enum JoinStatusUpdate {
    Print(String),
    CleanExit(&'static str),
    Rejected,
}

fn join_status_update(status: quarto_p2p::TunnelStatus) -> JoinStatusUpdate {
    match status {
        quarto_p2p::TunnelStatus::Connected(kind) => {
            JoinStatusUpdate::Print(format!("● connected via {kind}"))
        }
        quarto_p2p::TunnelStatus::Reconnecting => {
            JoinStatusUpdate::Print("○ connection lost — reconnecting…".to_string())
        }
        quarto_p2p::TunnelStatus::Rejected => JoinStatusUpdate::Rejected,
        quarto_p2p::TunnelStatus::Ended => JoinStatusUpdate::CleanExit(
            "the host ended the shared session — this join string is no longer active",
        ),
    }
}

async fn run_join(args: JoinArgs) -> Result<()> {
    let ticket: quarto_p2p::PreviewShareTicket = args.ticket.trim().parse().map_err(|e| {
        anyhow::anyhow!(
            "invalid join string ({e})\n\
             Expected the `q2preview…` string printed by `q2 preview --share` on the \
             host machine. Copy the whole string — it is long and may wrap across \
             several terminal lines."
        )
    })?;

    let host = args.host.unwrap_or_else(|| "127.0.0.1".to_string());
    // An explicit --port gets the friendly availability check. Port 0 /
    // absent means the OS assigns one; unlike host mode there is no
    // pre-probe — `TunnelClient::bind` reports the port it bound.
    if let Some(p) = args.port
        && p != 0
    {
        validate_explicit_port(&host, p)?;
    }
    let requested_port = args.port.unwrap_or(0);
    let local = tokio::net::lookup_host((host.as_str(), requested_port))
        .await
        .ok()
        .and_then(|mut addrs| addrs.next())
        .ok_or_else(|| anyhow::anyhow!("could not resolve --host {host}"))?;

    println!();
    println!("  q2 preview — joining a shared session (end-to-end encrypted via iroh)");

    // The initial dial happens inside `connect`: an unreachable host is a
    // clear error right here, not a silent background retry.
    let conn = quarto_p2p::TunnelClient::connect(quarto_p2p::TunnelClientConfig::default(), ticket)
        .await
        .map_err(join_bind_error)?;

    // Preflight over raw bi-streams *before* binding the local port
    // (live-share payload plan Phase 3, design decision 6 — no browser
    // connection can arrive before the serving mode is fixed).
    // Readiness = the first successful GET /health *through the
    // tunnel*: a bare TCP accept (host mode's readiness signal) would
    // lie here — the local proxy accepts even when the host is
    // unreachable — so only an end-to-end HTTP roundtrip proves the
    // session is usable. The config fetch then carries both the
    // editor-mode boot params (bd-7htq16rx) and the asset manifest
    // hashes (bd-ee2fqm95).
    const READY_TIMEOUT: Duration = Duration::from_secs(15);
    let config = if wait_until_healthy(&conn, READY_TIMEOUT).await {
        info!("shared session healthy through the tunnel");
        fetch_preview_config(&conn).await
    } else {
        // We still consider a >15s startup a bug; printing the root
        // URL anyway (rather than never) preserves the old behavior as
        // a floor, and the warning gives the slow start visibility
        // instead of leaving it silent. The mode decision below maps a
        // missing config to full tunneling.
        tracing::warn!(
            timeout_secs = READY_TIMEOUT.as_secs(),
            "shared session did not answer /health within the timeout; \
             the URL below may need a manual reload"
        );
        None
    };
    // Editor-UI hosts carry their share-route boot params in
    // /api/preview/config: boot the guest to the same share URL the
    // host printed, ephemeral flag included, so hub-client skips
    // project-set onboarding and joins the document. Viewer-mode and
    // older hosts answer without `editorBoot` and keep the root URL.
    let boot = config.as_ref().and_then(|c| c.valid_editor_boot());
    // Live-share plan Phases 2–3 (bd-ee2fqm95, bd-tl2j8js8): decide
    // whether this guest's embedded SPA bundle is byte-identical to
    // the host's (manifest hash match) and assets can be served
    // locally. The session UI is the editor iff the host advertised
    // editorBoot (design decision 5).
    let ui = if boot.is_some() {
        quarto_preview::PreviewUi::Editor
    } else {
        quarto_preview::PreviewUi::Viewer
    };
    let mode = quarto_preview::decide_asset_mode(
        config.as_ref().and_then(|c| c.assets.as_ref()),
        ui,
        &quarto_preview::embedded_manifests(),
        quarto_preview::spa_dir_override_active(),
    );
    info!("{}", mode.log_line());

    // Bind the local end only now that the mode is fixed: the L7 join
    // frontend on a hash match (assets served from this binary, only
    // the dynamic traffic tunneled), the plain splice otherwise.
    // `Local` implies this binary has a manifest (the decision compared
    // its hash), but a missing one falls back to the splice regardless.
    let local_serving = match mode {
        quarto_preview::AssetMode::Local => quarto_preview::embedded_manifest(ui)
            .map(|manifest| quarto_preview::join_frontend::LocalServing::Embedded { ui, manifest }),
        quarto_preview::AssetMode::Tunnel(_) => None,
    };
    let (bound, session) = match local_serving {
        Some(serving) => {
            let (addr, handle) = quarto_preview::join_frontend::bind(conn, local, serving)
                .await
                .map_err(join_bind_error)?;
            println!("  ● serving UI assets locally (host manifest hash match)");
            (addr, JoinSession::Frontend(handle))
        }
        None => {
            let (addr, handle) = conn.bind(local).await.map_err(join_bind_error)?;
            (addr, JoinSession::Tunnel(handle))
        }
    };

    let url = build_guest_boot_url(&bound, config.as_ref());

    println!("  → {url}");
    println!();
    println!("  Press Ctrl-C to leave the session.");
    println!();

    if !args.no_browser {
        open_browser_or_log(&url, args.browser.as_deref());
    }

    // Report status transitions ("connected via relay", "reconnecting…")
    // until Ctrl-C — or fail fast when the host rejects the token.
    let mut status = session.status();
    let status_reporter = async move {
        loop {
            match join_status_update(*status.borrow_and_update()) {
                JoinStatusUpdate::Print(message) => println!("  {message}"),
                JoinStatusUpdate::CleanExit(message) => {
                    println!("  ○ {message}");
                    return Ok(());
                }
                JoinStatusUpdate::Rejected => {
                    return Err(anyhow::anyhow!(
                        "the host rejected this join string — the share session has \
                         ended or was restarted with a new string.\n\
                         Ask the host for a fresh `q2 preview --share` join string."
                    ));
                }
            }
            if status.changed().await.is_err() {
                // Sender gone = tunnel client shut down; stop reporting.
                return Ok(());
            }
        }
    };

    let outcome = tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            println!();
            println!("  Received Ctrl-C, leaving the shared session…");
            Ok(())
        }
        reported = status_reporter => reported,
    };

    if let Err(e) = session.shutdown().await {
        tracing::warn!(error = %e, "tunnel client shutdown failed");
    }
    outcome
}

/// The join session's local serving end (live-share payload plan Phase
/// 3): either the L7 join frontend (manifest hash match — assets served
/// from this binary, dynamic traffic tunneled) or the plain splice
/// (full tunnel). Same status/shutdown surface.
enum JoinSession {
    Frontend(quarto_preview::join_frontend::JoinFrontendHandle),
    Tunnel(quarto_p2p::TunnelClientHandle),
}

impl JoinSession {
    fn status(&self) -> tokio::sync::watch::Receiver<quarto_p2p::TunnelStatus> {
        match self {
            JoinSession::Frontend(handle) => handle.status(),
            JoinSession::Tunnel(handle) => handle.status(),
        }
    }

    async fn shutdown(self) -> Result<(), quarto_p2p::TunnelError> {
        match self {
            JoinSession::Frontend(handle) => handle.shutdown().await,
            JoinSession::Tunnel(handle) => handle.shutdown().await,
        }
    }
}

/// Map a tunnel bind failure to actionable CLI guidance.
fn join_bind_error(e: quarto_p2p::TunnelError) -> anyhow::Error {
    use quarto_p2p::TunnelError;
    match e {
        TunnelError::Connect(src) => anyhow::anyhow!(
            "could not reach the share host ({src})\n\
             Check that `q2 preview --share` is still running on the host machine \
             and that both machines are online, then retry with the same join string."
        ),
        TunnelError::Proxy(src) => anyhow::anyhow!(
            "could not bind the local proxy port: {src}\n\
             Pass --port 0 to let the OS pick a free port."
        ),
        other => anyhow::Error::new(other).context("starting the tunnel client"),
    }
}

/// Poll `GET /health` through the tunnel until it answers 200 — i.e.
/// the host's preview hub answered end to end — or `total_timeout`
/// elapses. Join mode's readiness gate; same backoff shape and
/// open-anyway-on-timeout contract as [`wait_until_accepting`].
async fn wait_until_healthy(conn: &quarto_p2p::TunnelConnection, total_timeout: Duration) -> bool {
    const INITIAL_BACKOFF: Duration = Duration::from_millis(50);
    const MAX_BACKOFF: Duration = Duration::from_secs(1);
    // A tunnel roundtrip can legitimately take a relay RTT, but one
    // wedged attempt must not eat the whole budget.
    const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(5);

    let deadline = tokio::time::Instant::now() + total_timeout;
    let mut backoff = INITIAL_BACKOFF;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return false;
        }
        if health_get_ok(conn, remaining.min(ATTEMPT_TIMEOUT)).await {
            return true;
        }

        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return false;
        }
        tokio::time::sleep(backoff.min(remaining)).await;
        backoff = (backoff * 8 / 5).min(MAX_BACKOFF);
    }
}

/// One raw HTTP/1.1 `GET /health` through the tunnel; `true` iff the
/// status line comes back 200.
async fn health_get_ok(conn: &quarto_p2p::TunnelConnection, budget: Duration) -> bool {
    tunnel_get(conn, "/health", budget)
        .await
        .is_some_and(|response| response.starts_with(b"HTTP/1.1 200"))
}

/// One raw HTTP/1.1 GET through the tunnel (a fresh token-prefixed
/// stream); the full response bytes. Hand-rolled so the CLI doesn't
/// grow an HTTP client dependency for these one-line probes. Any
/// failure — open, write, read, timeout — is `None`.
///
/// `open_stream_with_budget` runs to completion (never cancelled
/// mid-open: a stream reset before its token lands is treated by the
/// host as an auth failure and closes the whole connection); the
/// timeout races only the HTTP exchange, where a cancel is an ordinary
/// stream reset.
async fn tunnel_get(
    conn: &quarto_p2p::TunnelConnection,
    path: &str,
    budget: Duration,
) -> Option<Vec<u8>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (send, recv) = conn.open_stream_with_budget(budget).await?;
    let mut stream = tokio::io::join(recv, send);
    let exchange = async move {
        stream
            .write_all(
                format!(
                    "GET {path} HTTP/1.1\r\nHost: q2-preview-join\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .ok()?;
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.ok()?;
        Some(response)
    };
    tokio::time::timeout(budget, exchange).await.ok()?
}

/// The `/api/preview/config` wire shape as the join path consumes it:
/// the editor-mode boot params (bd-7htq16rx) and the Phase 2 `assets`
/// manifest-hash block (bd-ee2fqm95). Unknown fields are ignored, so
/// older/newer hosts inter-operate.
#[derive(serde::Deserialize)]
struct PreviewConfigWire {
    #[serde(rename = "editorBoot")]
    editor_boot: Option<quarto_preview::EditorBootInfo>,
    #[serde(rename = "initialPage")]
    initial_page: Option<String>,
    assets: Option<quarto_preview::AssetsBlock>,
}

impl PreviewConfigWire {
    /// The editor-mode boot params, when present and usable: a boot
    /// URL built from an empty doc id or file could never join the
    /// document.
    fn valid_editor_boot(&self) -> Option<&quarto_preview::EditorBootInfo> {
        let boot = self.editor_boot.as_ref()?;
        (!boot.index_doc_id.is_empty() && !boot.file.is_empty()).then_some(boot)
    }

    fn valid_initial_page(&self) -> Option<&str> {
        self.initial_page.as_deref().filter(|page| !page.is_empty())
    }
}

/// One raw HTTP/1.1 `GET /api/preview/config` through the tunnel; the
/// parsed body. Hand-rolled for the same reason as [`health_get_ok`].
/// Any failure — open, non-200, malformed body — is `None`, and the
/// caller falls back to the root URL with all assets tunneled.
async fn fetch_preview_config(conn: &quarto_p2p::TunnelConnection) -> Option<PreviewConfigWire> {
    let response = tunnel_get(conn, "/api/preview/config", Duration::from_secs(15)).await?;
    if !response.starts_with(b"HTTP/1.1 200") {
        return None;
    }
    let body_start = response.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    parse_preview_config(&response[body_start..])
}

/// Parse a `/api/preview/config` body. `None` for malformed JSON.
fn parse_preview_config(body: &[u8]) -> Option<PreviewConfigWire> {
    serde_json::from_slice::<PreviewConfigWire>(body).ok()
}

/// The `editorBoot` field of a `/api/preview/config` body. `None` for
/// viewer-mode and older hosts (no field), for malformed JSON, and for
/// a field whose doc id or file is empty — a boot URL built from those
/// could never join the document.
#[cfg(test)]
fn parse_editor_boot(body: &[u8]) -> Option<quarto_preview::EditorBootInfo> {
    parse_preview_config(body)?.valid_editor_boot().cloned()
}

/// Bind `host:0`, read the OS-assigned port, drop the listener.
/// Returns the port number so the caller can pre-print the URL.
pub(crate) fn probe_free_port(host: &str) -> Result<u16> {
    let listener =
        StdTcpListener::bind((host, 0)).with_context(|| format!("probing free port on {host}"))?;
    let port = listener
        .local_addr()
        .context("local_addr of probed listener")?
        .port();
    drop(listener);
    Ok(port)
}

/// Phase D.1: pre-probe an explicit `--port` so we can produce a
/// clean "port N already in use" error instead of the raw bind
/// failure from inside `quarto_hub::server::run_server_with`. The
/// returned error message names `--port 0` as the escape hatch.
pub(crate) fn validate_explicit_port(host: &str, port: u16) -> Result<()> {
    match StdTcpListener::bind((host, port)) {
        Ok(listener) => {
            drop(listener);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => Err(anyhow::anyhow!(
            "port {port} on {host} is already in use; pass --port 0 to let the OS pick a free \
             port, or omit --port for the default probe behaviour"
        )),
        Err(e) => Err(anyhow::anyhow!("could not bind to {host}:{port}: {e}")),
    }
}

/// Phase D.1: open the boot URL in the user's browser. `browser` is
/// the `--browser <name>` value: `Some` opens that specific application
/// (via `open::with`, i.e. `open -a` on macOS), `None` the system
/// default. Failure is logged + non-fatal — the URL was already
/// printed for copy-paste before this fires. Callers gate on
/// `--no-browser` before calling.
fn open_browser_or_log(url: &str, browser: Option<&str>) {
    let result = match browser {
        Some(app) => open::with(url, app),
        None => open::that(url),
    };
    if let Err(e) = result {
        if let Some(app) = browser {
            tracing::warn!(
                error = %e,
                browser = app,
                "could not open the preview in the requested browser; the URL is printed above"
            );
        } else {
            tracing::warn!(
                error = %e,
                "could not auto-open browser; the URL is printed above"
            );
        }
    }
}

/// bd-a6dvrdg1: spawn the "open the browser once the server accepts
/// connections" task both UI modes share. The server doesn't start
/// until `quarto_preview::run` below (which then blocks until
/// shutdown), so the open has to run on a spawned task that waits for
/// readiness while the main task goes on to start the server. Opening
/// eagerly — as we used to — raced the server's startup: on larger
/// projects the browser connected before `axum::serve` was live and
/// showed "Unable to connect" until a manual reload. The probe
/// (`wait_until_accepting`) closes that race by gating on the real
/// accept condition. The port is the pre-probed one; nothing is
/// listening on it until the server binds, so the probe naturally
/// retries across the gap. A >10 s startup is still considered a bug,
/// but opening anyway (rather than never) preserves the old behavior
/// as a floor, and the warning gives the slow start visibility instead
/// of leaving it silent.
pub(crate) fn spawn_browser_open_when_ready(
    host: String,
    port: u16,
    url: String,
    browser: Option<String>,
) {
    tokio::spawn(async move {
        const READY_TIMEOUT: Duration = Duration::from_secs(10);
        if wait_until_accepting(&host, port, READY_TIMEOUT).await {
            info!(host = %host, port, "preview server accepting connections; opening browser");
        } else {
            tracing::warn!(
                host = %host,
                port,
                timeout_secs = READY_TIMEOUT.as_secs(),
                "preview server has not accepted a connection within the timeout; \
                 opening the browser anyway (it may need a manual reload)"
            );
        }
        open_browser_or_log(&url, browser.as_deref());
    });
}

/// bd-a6dvrdg1: poll `host:port` with `TcpStream::connect` until the
/// preview server is accepting connections, or `total_timeout` elapses.
///
/// Returns `true` as soon as a connection succeeds, `false` if the
/// deadline passes first. A successful connect means the server's
/// listener is bound and the kernel is completing TCP handshakes — the
/// real readiness threshold. (Per the plan: `tokio`'s `TcpListener::bind`
/// also `listen`s, so the kernel backlogs connections from bind onward,
/// even before `axum::serve` runs its accept loop. So bind, not the
/// accept loop, is the point past which the browser won't be refused.)
///
/// The backoff starts tight so the common ~250ms startup opens the
/// browser with no perceptible delay, and decays to a 1s cap so a slow
/// project adds at most ~1s of post-ready latency. Callers must treat a
/// `false` return as "open anyway, but warn" — never a hard failure.
///
/// Why this is a spawned-task probe rather than a readiness signal
/// threaded out of the server: it observes the externally-observable
/// accept condition, so it stays correct regardless of how the server's
/// internal startup phases are ordered, and it keeps browser-opening (a
/// CLI concern) out of the `quarto-hub` / `quarto-preview` libraries.
async fn wait_until_accepting(host: &str, port: u16, total_timeout: Duration) -> bool {
    const INITIAL_BACKOFF: Duration = Duration::from_millis(20);
    const MAX_BACKOFF: Duration = Duration::from_secs(1);

    let deadline = tokio::time::Instant::now() + total_timeout;
    let mut backoff = INITIAL_BACKOFF;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return false;
        }
        // Bound each attempt so a stuck connect can't outlive the
        // deadline. Localhost connects resolve fast (refused or
        // connected); this cap is belt-and-suspenders.
        let attempt_timeout = remaining.min(MAX_BACKOFF);
        if let Ok(Ok(_stream)) = tokio::time::timeout(
            attempt_timeout,
            tokio::net::TcpStream::connect((host, port)),
        )
        .await
        {
            return true;
        }

        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return false;
        }
        tokio::time::sleep(backoff.min(remaining)).await;
        // Grow ×1.6 per miss, capped: 20 → 32 → 51 → 81 → … → 1000ms.
        backoff = (backoff * 8 / 5).min(MAX_BACKOFF);
    }
}

/// Resolution of `args.path` into the inputs the hub needs:
/// the project root, an optional initial page hint for the SPA, and
/// an optional single-file constraint (bd-tnm3k) used to keep
/// discovery + the watcher narrow when there's no `_quarto.yml`.
#[derive(Debug)]
pub(crate) struct ResolvedProject {
    pub root: PathBuf,
    /// Page slug appended to the boot URL as `?page=<rel>` so the
    /// SPA's `pickInitialPage` helper can seed `activeFile`.
    pub initial_page: Option<String>,
    /// When `Some(rel)`, `project_root.join(rel)` is the one file
    /// `q2 preview` was invoked on, and the hub must skip the
    /// directory walk + watch only that file (bd-tnm3k).
    pub single_file: Option<PathBuf>,
}

/// Phase D.2 (bd-kw93.13) + bd-tnm3k: resolve `args.path` to a
/// [`ResolvedProject`]. Three cases:
///
/// 1. **`canonical` is a directory.** Project mode. The directory is
///    the project root. If `index.qmd` exists at the root, prefer
///    it; otherwise leave `initial_page = None` and let the SPA fall
///    through to its own selection.
/// 2. **`canonical` is a file inside a `_quarto.yml` project.** Walk
///    up from the file's parent looking for `_quarto.yml` (or
///    `_quarto.yaml`). When
///    found, that ancestor is the project root and the file's path
///    relative to it is the initial page. This is the case that
///    `q2 preview posts/intro.qmd` is supposed to do something
///    useful with.
/// 3. **`canonical` is a file with no `_quarto.yml` ancestor.**
///    Single-file mode (bd-tnm3k): `project_root` is the file's
///    *parent directory* (the file path itself made
///    `project_root.join("")` produce an ENOTDIR path), and
///    `single_file` carries the file's basename so the hub
///    constrains discovery + the watcher to just that one file.
pub(crate) fn resolve_project_and_initial_page(canonical: &Path) -> Result<ResolvedProject> {
    let metadata = std::fs::metadata(canonical)
        .with_context(|| format!("reading metadata of {}", canonical.display()))?;

    if metadata.is_dir() {
        // Prefer `index.qmd`; fall back to `index.md` (bd-6d2wj4zp Phase 5 —
        // a render-list `.md` can be the landing page). No index file →
        // None, and the SPA falls through to its own selection.
        let initial = ["index.qmd", "index.md"]
            .into_iter()
            .find(|name| canonical.join(name).is_file())
            .map(str::to_string);
        return Ok(ResolvedProject {
            root: canonical.to_path_buf(),
            initial_page: initial,
            single_file: None,
        });
    }

    if metadata.is_file() {
        let parent = canonical
            .parent()
            .ok_or_else(|| anyhow::anyhow!("file path has no parent: {}", canonical.display()))?;
        if let Some(project_dir) = find_project_root_above(parent) {
            // `_quarto.yml` ancestor found → multi-file project mode.
            // Compute the path relative to the project root using
            // forward slashes (the SPA's index always stores paths
            // that way regardless of platform).
            let rel = canonical
                .strip_prefix(&project_dir)
                .with_context(|| {
                    format!(
                        "file {} is not under project root {}",
                        canonical.display(),
                        project_dir.display()
                    )
                })?
                .to_string_lossy()
                .replace('\\', "/");
            return Ok(ResolvedProject {
                root: project_dir,
                initial_page: Some(rel),
                single_file: None,
            });
        }
        // bd-tnm3k: no `_quarto.yml` ancestor → single-file mode.
        // The parent directory is the project root; the file's
        // basename is both the initial page hint and the single-file
        // constraint that keeps discovery + watcher narrow.
        let filename = canonical
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| anyhow::anyhow!("file path has no filename: {}", canonical.display()))?;
        return Ok(ResolvedProject {
            root: parent.to_path_buf(),
            initial_page: Some(filename.to_string()),
            single_file: Some(PathBuf::from(filename)),
        });
    }

    anyhow::bail!(
        "path {} is neither a regular file nor a directory",
        canonical.display()
    )
}

/// Walk up from `start` (a directory) looking for the nearest ancestor
/// that contains `_quarto.yml` or `_quarto.yaml`. Returns the ancestor
/// directory, or `None` if the walk reaches the filesystem root without
/// finding one.
fn find_project_root_above(start: &Path) -> Option<PathBuf> {
    // Only existence checks, but preview builds every runtime through the
    // factory (runtime_factory_lint).
    let runtime = quarto_preview::render_flags::native_runtime();
    quarto_core::project::discovery::find_project_root(start, &runtime)
        .ok()
        .flatten()
        .map(|(dir, _config)| dir)
}

/// Build the boot URL with an optional `?page=<rel>` query. The
/// relative path is percent-encoded so paths with spaces or `/`
/// survive the round-trip.
pub(crate) fn build_boot_url(host: &str, port: u16, initial_page: Option<&str>) -> String {
    let base = format!("http://{host}:{port}/");
    match initial_page {
        Some(rel) if !rel.is_empty() => {
            format!("{base}?page={}", percent_encode_path(rel))
        }
        _ => base,
    }
}

/// Minimal RFC 3986 component encoder. Leaves unreserved characters
/// (`A-Z a-z 0-9 - _ . ~`) and `/` alone (paths read more naturally
/// with literal slashes); percent-encodes everything else. Avoids
/// pulling in a full URL crate just for one helper.
fn percent_encode_path(s: &str) -> String {
    percent_encode(s, true)
}

/// Strict variant of [`percent_encode_path`] for query-param *values*:
/// also encodes `/`, matching what `URLSearchParams.toString()` emits
/// on the hub-client side (its parser is what decodes these).
fn percent_encode_component(s: &str) -> String {
    percent_encode(s, false)
}

fn percent_encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved || (keep_slash && b == b'/') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            write!(out, "%{:02X}", b).expect("writing to String never fails");
        }
    }
    out
}

/// Phase 4 (bd-jt1etjbn): build the `--ui editor` boot URL — the
/// hub-client share route against this host's own origin. See
/// [`editor_share_route`] for the route shape and param contract.
pub(crate) fn build_editor_boot_url(
    host: &str,
    port: u16,
    index_doc_id: &str,
    file: &str,
    project_name: &str,
) -> String {
    format!(
        "http://{host}:{port}{}",
        editor_share_route(index_doc_id, file, project_name)
    )
}

/// The hub-client share route both editor boot-URL builders emit (host
/// above, guest below). Single source for the route shape: the params
/// ride the *hash fragment* (the SPA router parses `location.hash`, not
/// the URL query; `hub-client/src/utils/routing.ts`), the client's
/// validation requires `server` / `file` / `name`, and `server=%2Fws`
/// is the relative sync endpoint hub-client resolves against the page
/// origin — the preview server for the host, the local tunnel proxy
/// for a `--join` guest. The doc id travels bare: the client re-adds
/// the `automerge:` prefix, and `buildShareableUrl` on the TS side
/// strips it symmetrically.
///
/// `ephemeral=true` (bd-zf4ryvuq) marks the serving hub as a throwaway
/// per-session preview server: the client captures the flag before the
/// share handler clears the URL, silently establishes a project-set
/// root against `/ws`, and skips the setup/migration gate so the user
/// lands straight in the preview. Only preview boot URLs carry it —
/// `buildShareableUrl` never emits it.
fn editor_share_route(index_doc_id: &str, file: &str, project_name: &str) -> String {
    let doc_id = index_doc_id
        .strip_prefix("automerge:")
        .unwrap_or(index_doc_id);
    format!(
        "/#/share/{}?server=%2Fws&file={}&name={}&ephemeral=true",
        percent_encode_component(doc_id),
        percent_encode_component(file),
        percent_encode_component(project_name),
    )
}

/// bd-yq3awhmw: the startup line for a `--hub-url` session. Without
/// `--allow-edit` the mirror gives the browser read-only access, so edits
/// stay in the browser; with it they go to the remote project.
fn mirror_note(upstream: &quarto_hub::upstream::UpstreamConfig, allow_edit: bool) -> String {
    let edits = if allow_edit {
        "edits are written to that project"
    } else {
        "read-only; pass --allow-edit to write edits to that project"
    };
    format!(
        "mirroring project {} from {} ({edits})",
        upstream.index_doc_id, upstream.url
    )
}

/// bd-yq3awhmw: the index document id named by `--project`: a bare id, an
/// `automerge:` URL, or a hub share URL (`…/#/share/<id>?…`, the shape
/// `editor_share_route` emits and hub-client's `buildShareableUrl` copies).
/// Returns the bare id.
pub(crate) fn parse_project_ref(project: &str) -> Result<String> {
    let project = project.trim();
    let id = match project.split_once("#/share/") {
        Some((_, rest)) => rest.split(['?', '/']).next().unwrap_or_default(),
        None => project.strip_prefix("automerge:").unwrap_or(project),
    };
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        anyhow::bail!(
            "--project expects a project index document id or a hub share URL \
             (…/#/share/<id>?…), got `{project}`"
        );
    }
    Ok(id.to_string())
}

/// bd-7htq16rx: build the `--join` guest's boot URL — the same share
/// route the host prints, but against the guest's local proxy origin.
/// The params arrive from the host's `/api/preview/config` through the
/// tunnel ([`fetch_editor_boot`]); `server=%2Fws` resolves against the
/// page origin, i.e. the proxy, so the guest's hub-client syncs with
/// the host through the tunnel.
fn build_guest_boot_url(addr: &std::net::SocketAddr, config: Option<&PreviewConfigWire>) -> String {
    if let Some(boot) = config.and_then(|config| config.valid_editor_boot()) {
        return build_guest_editor_url(addr, boot);
    }
    let query = match config.and_then(|config| config.valid_initial_page()) {
        Some(page) => format!("page={}&role=guest", percent_encode_path(page)),
        None => "role=guest".to_string(),
    };
    format!("http://{addr}/?{query}")
}

fn build_guest_editor_url(
    addr: &std::net::SocketAddr,
    boot: &quarto_preview::EditorBootInfo,
) -> String {
    format!(
        "http://{addr}{}",
        editor_share_route(&boot.index_doc_id, &boot.file, &boot.name)
    )
}

/// Choose the share route's `file` param: the CLI-resolved initial
/// page when there is one, else a root `index.qmd` when the project
/// has one (the front door of a website project), else the
/// lexicographically first `.qmd` known to the index (its files map is
/// unordered; taking the minimum keeps the boot deterministic). `None`
/// when the project has no `.qmd` at all.
pub(crate) fn pick_editor_file(
    initial_page: Option<&str>,
    index_paths: &[String],
) -> Option<String> {
    if let Some(page) = initial_page {
        return Some(page.to_string());
    }
    if index_paths.iter().any(|p| p == "index.qmd") {
        return Some("index.qmd".to_string());
    }
    index_paths
        .iter()
        .filter(|p| p.ends_with(".qmd"))
        .min()
        .cloned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_tex_previews_print_a_note_and_an_auto_install_warning() {
        use super::tex_share_notices as n;
        assert!(n(false, true, Some(true)).is_empty(), "not shared: silent");
        assert!(n(true, false, None).is_empty(), "no TeX: no note");
        let note = n(true, true, None);
        assert_eq!(note.len(), 1);
        assert!(
            note[0].starts_with("note:") && note[0].contains("compiled"),
            "{note:?}"
        );
        let both = n(true, true, Some(true));
        assert!(both[1].starts_with("warning:") && both[1].contains("latex-auto-install"));
        assert_eq!(n(true, true, Some(false)).len(), 1);
    }

    use super::*;

    #[test]
    fn host_ended_status_is_a_clean_exit() {
        let update = join_status_update(quarto_p2p::TunnelStatus::Ended);
        match update {
            JoinStatusUpdate::CleanExit(message) => {
                assert!(message.contains("host ended the shared session"));
            }
            other => panic!("expected a clean exit, got {other:?}"),
        }
    }

    /// Plan 8.1: `QUARTO_PREVIEW_TEX_TIMEOUT` is whole seconds; unset is 600 s, `0` is none.
    #[test]
    fn tex_timeout_parses_whole_seconds() {
        use std::time::Duration;
        assert_eq!(
            parse_tex_timeout(None).unwrap(),
            Some(Duration::from_secs(600))
        );
        assert_eq!(parse_tex_timeout(Some("0")).unwrap(), None);
        assert_eq!(
            parse_tex_timeout(Some("1200")).unwrap(),
            Some(Duration::from_secs(1200))
        );
    }

    #[test]
    fn a_malformed_tex_timeout_names_the_accepted_form() {
        for bad in ["abc", "-5", "10m", "", "1.5"] {
            let err = parse_tex_timeout(Some(bad)).unwrap_err().to_string();
            assert!(err.contains("QUARTO_PREVIEW_TEX_TIMEOUT"), "{bad}: {err}");
            assert!(err.contains("whole seconds"), "{bad}: {err}");
        }
    }

    /// bd-yq3awhmw: `--project` takes a bare id, an `automerge:` URL, or a
    /// hub share URL, and always yields the bare id.
    #[test]
    fn parse_project_ref_accepts_ids_and_share_urls() {
        let id = "2xKqHg7Wn3Ub8mRtYp4Lc9VdJfE1";
        assert_eq!(parse_project_ref(id).unwrap(), id);
        assert_eq!(parse_project_ref(&format!("automerge:{id}")).unwrap(), id);
        assert_eq!(
            parse_project_ref(&format!(
                "https://quarto-hub.com/#/share/{id}?server=%2Fws&file=index.qmd&name=x"
            ))
            .unwrap(),
            id
        );
        // The share route the preview itself prints round-trips.
        let route = editor_share_route(&format!("automerge:{id}"), "a.qmd", "p");
        assert_eq!(
            parse_project_ref(&format!("http://127.0.0.1:1{route}")).unwrap(),
            id
        );
    }

    #[test]
    fn parse_project_ref_rejects_garbage() {
        for bad in [
            "",
            "automerge:",
            "https://x/#/share/?server=y",
            "a b",
            "../etc",
        ] {
            assert!(
                parse_project_ref(bad).is_err(),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn record_sources_default_to_cache_q2_engine() {
        let got = resolve_record_sources(None, None, &[]).unwrap();
        assert_eq!(got, quarto_core::record::RecordSources::preview_default());
    }

    #[test]
    fn record_sources_come_from_the_metadata_flag() {
        use quarto_core::record::RecordSource as S;
        let m = serde_json::json!({"execute": {"record-sources": "positron,engine"}});
        let got = resolve_record_sources(Some(&m), None, &[]).unwrap();
        assert_eq!(got.as_slice(), [S::Positron, S::Engine]);
    }

    #[test]
    fn record_sources_missing_directory_is_a_startup_error() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let m = serde_json::json!({"execute": {"record-sources": "./nope,engine"}});
        let err = resolve_record_sources(Some(&m), Some(&root), &[]).unwrap_err();
        assert!(err.to_string().contains("does not exist"), "{err}");
    }

    #[test]
    fn record_sources_with_engine_under_off_still_resolve() {
        let m = serde_json::json!({"execute": {"record-sources": "cache,engine"}});
        let got = resolve_record_sources(Some(&m), None, &[]).unwrap();
        warn_engine_under_off(&got, EnginePolicy::Off);
        assert!(
            got.contains_engine(),
            "the list is kept as given; the guard refuses to run"
        );
    }

    #[test]
    fn validate_explicit_port_ok_for_zero() {
        // Port 0 always succeeds (OS picks). Cheap smoke that the
        // helper doesn't reject a valid request.
        validate_explicit_port("127.0.0.1", 0).expect("port 0 should always be bindable");
    }

    #[test]
    fn validate_explicit_port_errors_clearly_for_bound_port() {
        // Hold a listener on an OS-assigned port, then ask the
        // helper to validate that same port. The probe must fail
        // with the friendly message that names `--port 0`.
        let held = StdTcpListener::bind("127.0.0.1:0").expect("probe bind");
        let port = held.local_addr().expect("local_addr").port();

        let err = validate_explicit_port("127.0.0.1", port)
            .expect_err("port should be unavailable while we hold the listener");
        let msg = format!("{err}");
        assert!(
            msg.contains(&port.to_string()),
            "error should name the port; got: {msg}"
        );
        assert!(
            msg.contains("--port 0"),
            "error should suggest the --port 0 escape hatch; got: {msg}"
        );
    }

    // ──────────────────────────────────────────────────────────────
    // Phase D.2 (bd-kw93.13): resolve_project_and_initial_page +
    //                        build_boot_url + percent_encode_path
    // ──────────────────────────────────────────────────────────────

    use tempfile::TempDir;

    fn canonical_dir(t: &TempDir) -> std::path::PathBuf {
        t.path()
            .canonicalize()
            .expect("canonicalize tempdir for cross-platform stability")
    }

    fn flags_project(config: &str) -> (TempDir, std::path::PathBuf) {
        let tmp = TempDir::with_prefix("f8-flags-").unwrap();
        let root = canonical_dir(&tmp);
        std::fs::write(root.join("_quarto.yml"), config).unwrap();
        std::fs::write(root.join("index.qmd"), "# Hi\n").unwrap();
        (tmp, root)
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_flags_resolve_to_empty_render_flags() {
        let (_t, root) = flags_project("project:\n  type: book\nformat: epub\n");
        // No flag given: the gate does not run, so an epub project still
        // previews in the viewer exactly as before.
        let flags = resolve_render_flags(&None, &[], &[], Some(&root), None).unwrap();
        assert_eq!(flags, quarto_preview::RenderFlags::default());
        assert!(flags.config_block().is_none());
    }

    #[test]
    fn a_malformed_metadata_flag_fails_before_the_server_starts() {
        let err = resolve_render_flags(&None, &strings(&["no-separator"]), &[], None, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("no-separator"), "{err}");
    }

    #[test]
    fn flags_become_the_config_render_block() {
        let (_t, root) = flags_project("project:\n  type: book\nformat: html\n");
        let flags = resolve_render_flags(
            &Some("typst".to_string()),
            &strings(&["toc:true"]),
            &[],
            Some(&root),
            None,
        )
        .unwrap();
        assert_eq!(
            flags.config_block().unwrap(),
            serde_json::json!({ "to": "typst", "metadata": { "toc": true } })
        );
    }

    #[test]
    fn an_unservable_format_is_refused_by_the_gate() {
        let (_t, root) = flags_project("project:\n  type: book\nformat: html\n");
        for to in ["docx", "epub", "pptx"] {
            let err = resolve_render_flags(&Some(to.to_string()), &[], &[], Some(&root), None)
                .unwrap_err()
                .to_string();
            assert!(err.contains(to), "{to}: {err}");
        }
        // A project whose own format is unservable is refused when any flag
        // is given (here `-M`), by the resolved format.
        let (_t2, epub) = flags_project("project:\n  type: book\nformat: epub\n");
        assert!(
            resolve_render_flags(&None, &strings(&["toc:true"]), &[], Some(&epub), None).is_err()
        );
    }

    #[test]
    fn a_profile_supplied_format_is_judged_by_the_gate() {
        let (_t, root) = flags_project("project:\n  type: book\nformat: html\n");
        std::fs::write(root.join("_quarto-print.yml"), "format: docx\n").unwrap();
        assert!(resolve_render_flags(&None, &[], &strings(&["print"]), Some(&root), None).is_err());
        assert!(resolve_render_flags(&None, &[], &[], Some(&root), None).is_ok());
    }

    #[test]
    fn resolve_dir_with_index_returns_index_qmd() {
        let tmp = TempDir::with_prefix("d2-dir-with-index-").unwrap();
        std::fs::write(tmp.path().join("index.qmd"), "# index").unwrap();
        std::fs::write(tmp.path().join("about.qmd"), "# about").unwrap();
        let canonical = canonical_dir(&tmp);

        let resolved =
            resolve_project_and_initial_page(&canonical).expect("dir-with-index resolves");
        assert_eq!(resolved.root, canonical);
        assert_eq!(resolved.initial_page.as_deref(), Some("index.qmd"));
        assert!(resolved.single_file.is_none());
    }

    /// bd-6d2wj4zp Phase 5: a project whose landing page is a
    /// render-list `.md` (e.g. the Connect docs port) should boot the
    /// preview on `index.md` when there is no `index.qmd`.
    #[test]
    fn resolve_dir_with_only_index_md_returns_index_md() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("index.md"), "# index").unwrap();
        std::fs::write(tmp.path().join("about.qmd"), "# about").unwrap();
        let canonical = tmp.path().canonicalize().unwrap();
        let resolved = resolve_project_and_initial_page(&canonical).unwrap();
        assert_eq!(resolved.initial_page.as_deref(), Some("index.md"));
    }

    /// `index.qmd` wins over `index.md` when both exist — `.qmd` is
    /// the canonical source; also keeps the pre-`.md` behavior stable.
    #[test]
    fn resolve_dir_prefers_index_qmd_over_index_md() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("index.qmd"), "# q").unwrap();
        std::fs::write(tmp.path().join("index.md"), "# m").unwrap();
        let canonical = tmp.path().canonicalize().unwrap();
        let resolved = resolve_project_and_initial_page(&canonical).unwrap();
        assert_eq!(resolved.initial_page.as_deref(), Some("index.qmd"));
    }

    #[test]
    fn resolve_dir_without_index_returns_none() {
        let tmp = TempDir::with_prefix("d2-dir-no-index-").unwrap();
        std::fs::write(tmp.path().join("a.qmd"), "# a").unwrap();
        std::fs::write(tmp.path().join("b.qmd"), "# b").unwrap();
        let canonical = canonical_dir(&tmp);

        let resolved =
            resolve_project_and_initial_page(&canonical).expect("dir-without-index resolves");
        assert_eq!(resolved.root, canonical);
        assert!(
            resolved.initial_page.is_none(),
            "no index.qmd → no initial_page hint; got: {:?}",
            resolved.initial_page,
        );
        assert!(resolved.single_file.is_none());
    }

    #[test]
    fn resolve_file_in_quarto_project_walks_up_to_project_root() {
        // /tmp/proj/_quarto.yml
        // /tmp/proj/posts/intro.qmd
        // `q2 preview posts/intro.qmd` → project_root = /tmp/proj,
        // initial_page = "posts/intro.qmd".
        let tmp = TempDir::with_prefix("d2-file-in-proj-").unwrap();
        let proj = canonical_dir(&tmp);
        std::fs::write(proj.join("_quarto.yml"), "project:\n  type: website\n").unwrap();
        std::fs::create_dir_all(proj.join("posts")).unwrap();
        let file = proj.join("posts").join("intro.qmd");
        std::fs::write(&file, "# intro").unwrap();

        let resolved = resolve_project_and_initial_page(&file).expect("file-in-project resolves");
        assert_eq!(resolved.root, proj);
        assert_eq!(resolved.initial_page.as_deref(), Some("posts/intro.qmd"));
        assert!(
            resolved.single_file.is_none(),
            "multi-file _quarto.yml project must not flip single-file mode",
        );
    }

    #[test]
    fn resolve_file_in_quarto_yaml_project_walks_up_to_project_root() {
        // bd-nqj8gmrb: `_quarto.yaml` marks a project root exactly
        // like `_quarto.yml` does; without it the file fell back to
        // single-file mode.
        let tmp = TempDir::with_prefix("d2-file-in-yaml-proj-").unwrap();
        let proj = canonical_dir(&tmp);
        std::fs::write(proj.join("_quarto.yaml"), "project:\n  type: website\n").unwrap();
        std::fs::create_dir_all(proj.join("posts")).unwrap();
        let file = proj.join("posts").join("intro.qmd");
        std::fs::write(&file, "# intro").unwrap();

        let resolved = resolve_project_and_initial_page(&file).expect("file-in-project resolves");
        assert_eq!(resolved.root, proj);
        assert_eq!(resolved.initial_page.as_deref(), Some("posts/intro.qmd"));
        assert!(resolved.single_file.is_none());
    }

    #[test]
    fn resolve_file_at_project_root_returns_filename() {
        let tmp = TempDir::with_prefix("d2-file-at-root-").unwrap();
        let proj = canonical_dir(&tmp);
        std::fs::write(proj.join("_quarto.yml"), "project: {}\n").unwrap();
        let file = proj.join("index.qmd");
        std::fs::write(&file, "# index").unwrap();

        let resolved = resolve_project_and_initial_page(&file).expect("resolves");
        assert_eq!(resolved.root, proj);
        assert_eq!(
            resolved.initial_page.as_deref(),
            Some("index.qmd"),
            "file at project root should resolve to its own filename"
        );
        assert!(resolved.single_file.is_none());
    }

    /// bd-tnm3k: when there is no `_quarto.yml` ancestor, single-file
    /// mode resolves `project_root` to the file's *parent directory*
    /// (not the file path itself, which made downstream
    /// `project_root.join(rel)` produce a trailing-slash path that
    /// tripped ENOTDIR in `reconcile_files_with_index`). The
    /// single-file constraint is carried separately so the hub does
    /// not start indexing or watching sibling files in the parent dir.
    #[test]
    fn resolve_file_without_quarto_yml_resolves_parent_as_root() {
        let tmp = TempDir::with_prefix("d2-file-no-yml-").unwrap();
        let dir = canonical_dir(&tmp);
        let file = dir.join("doc.qmd");
        std::fs::write(&file, "# doc").unwrap();
        // Deliberately NO _quarto.yml.

        let resolved = resolve_project_and_initial_page(&file).expect("single-file mode resolves");
        assert_eq!(resolved.root, dir);
        assert_eq!(resolved.initial_page.as_deref(), Some("doc.qmd"));
        assert_eq!(
            resolved.single_file.as_deref(),
            Some(std::path::Path::new("doc.qmd")),
            "single-file mode must carry the relative path so the hub \
             constrains discovery and the watcher to that one file",
        );
    }

    #[test]
    fn build_boot_url_omits_query_when_no_initial_page() {
        assert_eq!(
            build_boot_url("127.0.0.1", 8080, None),
            "http://127.0.0.1:8080/"
        );
        assert_eq!(
            build_boot_url("127.0.0.1", 8080, Some("")),
            "http://127.0.0.1:8080/",
            "empty initial_page should be omitted, not produce ?page="
        );
    }

    #[test]
    fn build_boot_url_with_initial_page_encodes_query() {
        assert_eq!(
            build_boot_url("127.0.0.1", 8080, Some("posts/intro.qmd")),
            "http://127.0.0.1:8080/?page=posts/intro.qmd",
            "literal slashes survive (paths read more naturally)"
        );
        // Space and other reserved chars get encoded.
        assert_eq!(
            build_boot_url("127.0.0.1", 8080, Some("a b.qmd")),
            "http://127.0.0.1:8080/?page=a%20b.qmd"
        );
    }

    #[test]
    fn percent_encode_path_leaves_unreserved_alone() {
        assert_eq!(percent_encode_path("simple.qmd"), "simple.qmd");
        assert_eq!(
            percent_encode_path("posts/intro-1.qmd"),
            "posts/intro-1.qmd"
        );
        assert_eq!(percent_encode_path("a_b~c.d"), "a_b~c.d");
    }

    #[test]
    fn percent_encode_path_encodes_reserved() {
        // Space, query-string-flipping `?`, and high-bit bytes.
        assert_eq!(percent_encode_path(" "), "%20");
        assert_eq!(percent_encode_path("a?b"), "a%3Fb");
        assert_eq!(percent_encode_path("a&b=c"), "a%26b%3Dc");
    }

    // ──────────────────────────────────────────────────────────────
    // Phase 4 (bd-jt1etjbn): editor boot URL — the hub-client share
    // route. Params ride the *hash fragment* (the SPA router parses
    // location.hash, hub-client/src/utils/routing.ts), the doc id is
    // bare (the client re-adds the `automerge:` prefix), and `server`
    // is the relative `/ws` the client resolves against the page
    // origin — which the preview server itself serves.
    // ──────────────────────────────────────────────────────────────

    #[test]
    fn build_editor_boot_url_emits_share_route_in_hash() {
        assert_eq!(
            build_editor_boot_url(
                "127.0.0.1",
                8080,
                "4XyZabc123",
                "posts/intro.qmd",
                "My Project"
            ),
            "http://127.0.0.1:8080/#/share/4XyZabc123?server=%2Fws&file=posts%2Fintro.qmd&name=My%20Project&ephemeral=true",
        );
    }

    #[test]
    fn build_editor_boot_url_marks_hub_ephemeral() {
        // The preview hub is a throwaway per-session server; the client
        // reads `ephemeral=true` to skip project-set onboarding and go
        // straight to the preview (bd-zf4ryvuq).
        let url = build_editor_boot_url("127.0.0.1", 8080, "4XyZ", "a.qmd", "p");
        assert!(
            url.ends_with("&ephemeral=true"),
            "preview boot URLs must carry the ephemeral flag; got {url}"
        );
    }

    #[test]
    fn build_editor_boot_url_strips_automerge_prefix() {
        // `ctx.index().document_id()` is already bare, but the share
        // route must never carry the prefix even if a caller passes it
        // (mirrors routing.ts's buildShareableUrl, which strips it).
        let url = build_editor_boot_url("127.0.0.1", 8080, "automerge:4XyZ", "a.qmd", "p");
        assert!(
            url.contains("#/share/4XyZ?"),
            "the route wants the bare doc id; got {url}"
        );
        assert!(
            !url.contains("automerge"),
            "the automerge: prefix must not leak into the URL; got {url}"
        );
    }

    // ──────────────────────────────────────────────────────────────
    // bd-7htq16rx: `--join` guests of an editor-UI host boot the same
    // share route (ephemeral flag included) so hub-client skips
    // project-set onboarding and joins the document. The boot params
    // arrive from the host's `/api/preview/config` through the tunnel.
    // ──────────────────────────────────────────────────────────────

    fn guest_addr() -> std::net::SocketAddr {
        "127.0.0.1:8080".parse().unwrap()
    }

    #[test]
    fn guest_editor_url_is_share_route_with_ephemeral_flag() {
        let boot = quarto_preview::EditorBootInfo {
            index_doc_id: "4XyZabc123".to_string(),
            file: "posts/intro.qmd".to_string(),
            name: "My Project".to_string(),
        };
        assert_eq!(
            build_guest_editor_url(&guest_addr(), &boot),
            "http://127.0.0.1:8080/#/share/4XyZabc123?server=%2Fws&file=posts%2Fintro.qmd&name=My%20Project&ephemeral=true",
        );
    }

    #[test]
    fn guest_editor_url_strips_automerge_prefix() {
        let boot = quarto_preview::EditorBootInfo {
            index_doc_id: "automerge:4XyZ".to_string(),
            file: "a.qmd".to_string(),
            name: "p".to_string(),
        };
        let url = build_guest_editor_url(&guest_addr(), &boot);
        assert!(
            url.contains("#/share/4XyZ?"),
            "the route wants the bare doc id; got {url}"
        );
        assert!(
            !url.contains("automerge"),
            "the automerge: prefix must not leak into the URL; got {url}"
        );
    }

    #[test]
    fn guest_viewer_url_encodes_page_and_appends_guest_role() {
        let config = parse_preview_config(r#"{"initialPage":"posts/a b&c#d+e/π.qmd"}"#.as_bytes())
            .expect("config parses");
        assert_eq!(
            build_guest_boot_url(&guest_addr(), Some(&config)),
            "http://127.0.0.1:8080/?page=posts/a%20b%26c%23d%2Be/%CF%80.qmd&role=guest"
        );
    }

    #[test]
    fn guest_viewer_url_keeps_role_for_missing_empty_or_malformed_page() {
        for body in [
            &br#"{"allowEdit":false}"#[..],
            &br#"{"initialPage":""}"#[..],
            &br#"{"initialPage":42}"#[..],
            b"not json",
            b"",
        ] {
            let config = parse_preview_config(body);
            assert_eq!(
                build_guest_boot_url(&guest_addr(), config.as_ref()),
                "http://127.0.0.1:8080/?role=guest",
                "body: {}",
                String::from_utf8_lossy(body)
            );
        }
        assert_eq!(
            build_guest_boot_url(&guest_addr(), None),
            "http://127.0.0.1:8080/?role=guest"
        );
    }

    #[test]
    fn guest_viewer_url_preserves_ipv6_brackets() {
        let addr = "[::1]:8080".parse().expect("IPv6 socket address");
        let config =
            parse_preview_config(br#"{"initialPage":"posts/intro.qmd"}"#).expect("config parses");
        assert_eq!(
            build_guest_boot_url(&addr, Some(&config)),
            "http://[::1]:8080/?page=posts/intro.qmd&role=guest"
        );
    }

    #[test]
    fn valid_editor_boot_wins_over_initial_page() {
        let config = parse_preview_config(
            br#"{"initialPage":"viewer.qmd","editorBoot":{"indexDocId":"4XyZabc123","file":"posts/intro.qmd","name":"My Project"}}"#,
        )
        .expect("config parses");
        assert_eq!(
            build_guest_boot_url(&guest_addr(), Some(&config)),
            "http://127.0.0.1:8080/#/share/4XyZabc123?server=%2Fws&file=posts%2Fintro.qmd&name=My%20Project&ephemeral=true"
        );
    }

    #[test]
    fn parse_editor_boot_reads_config_body() {
        let body = br#"{"allowEdit":false,"editorBoot":{"indexDocId":"4XyZ","file":"index.qmd","name":"proj"}}"#;
        let boot = parse_editor_boot(body).expect("editorBoot parses");
        assert_eq!(boot.index_doc_id, "4XyZ");
        assert_eq!(boot.file, "index.qmd");
        assert_eq!(boot.name, "proj");
    }

    #[test]
    fn parse_editor_boot_absent_without_the_field() {
        // Viewer-mode (and older) hosts answer config without
        // editorBoot — the guest falls back to the root URL.
        assert_eq!(parse_editor_boot(br#"{"allowEdit":false}"#), None);
    }

    #[test]
    fn parse_editor_boot_rejects_malformed_or_empty() {
        assert_eq!(parse_editor_boot(b"not json"), None);
        assert_eq!(parse_editor_boot(b""), None);
        // A boot URL with an empty doc id or file can never join.
        assert_eq!(
            parse_editor_boot(br#"{"editorBoot":{"indexDocId":"","file":"index.qmd","name":"p"}}"#),
            None
        );
        assert_eq!(
            parse_editor_boot(br#"{"editorBoot":{"indexDocId":"4XyZ","file":"","name":"p"}}"#),
            None
        );
    }

    // ──────────────────────────────────────────────────────────────
    // bd-ee2fqm95 (live-share plan Phase 2): the `assets` manifest
    // handshake rides the same preflight config fetch as editorBoot.
    // ──────────────────────────────────────────────────────────────

    #[test]
    fn parse_preview_config_reads_assets_block() {
        let body = br#"{"allowEdit":false,"assets":{"viewer":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","editor":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}"#;
        let config = parse_preview_config(body).expect("config parses");
        let assets = config.assets.expect("assets block present");
        assert_eq!(
            assets.viewer.as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            assets.editor.as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
    }

    #[test]
    fn parse_preview_config_tolerates_missing_and_partial_assets() {
        // Older hosts (and placeholder embeds) answer without the
        // block; hosts with only a real viewer embed advertise just
        // the viewer hash. Both parse; the mode decision maps the
        // absences to Tunnel.
        let config = parse_preview_config(br#"{"allowEdit":false}"#).expect("config parses");
        assert_eq!(config.assets, None);
        let config =
            parse_preview_config(br#"{"assets":{"viewer":"aaaa"}}"#).expect("config parses");
        let assets = config.assets.expect("assets block present");
        assert_eq!(assets.viewer.as_deref(), Some("aaaa"));
        assert_eq!(assets.editor, None);
    }

    #[test]
    fn parse_preview_config_rejects_malformed() {
        assert!(parse_preview_config(b"not json").is_none());
        assert!(parse_preview_config(b"").is_none());
    }

    #[test]
    fn pick_editor_file_prefers_initial_page() {
        let files = vec!["about.qmd".to_string(), "index.qmd".to_string()];
        assert_eq!(
            pick_editor_file(Some("posts/intro.qmd"), &files).as_deref(),
            Some("posts/intro.qmd"),
            "an initial page resolved by the CLI wins over the index scan"
        );
    }

    #[test]
    fn pick_editor_file_prefers_root_index_qmd_over_sorted_first() {
        // A website project's front door wins over the deterministic
        // sorted-first fallback even when it isn't alphabetically first.
        let files = vec!["about.qmd".to_string(), "index.qmd".to_string()];
        assert_eq!(pick_editor_file(None, &files).as_deref(), Some("index.qmd"));
        // Only a *root* index.qmd gets the preference — a nested one is
        // just another page.
        let files = vec!["about.qmd".to_string(), "posts/index.qmd".to_string()];
        assert_eq!(pick_editor_file(None, &files).as_deref(), Some("about.qmd"));
    }

    #[test]
    fn pick_editor_file_falls_back_to_first_qmd_sorted() {
        // The index files map is unordered (HashMap); the fallback must
        // sort so the chosen page is deterministic across boots.
        let files = vec![
            "zeta.qmd".to_string(),
            "styles.css".to_string(),
            "about.qmd".to_string(),
        ];
        assert_eq!(pick_editor_file(None, &files).as_deref(), Some("about.qmd"));
    }

    #[test]
    fn pick_editor_file_none_without_any_qmd() {
        let files = vec!["styles.css".to_string()];
        assert_eq!(pick_editor_file(None, &files), None);
        assert_eq!(pick_editor_file(None, &[]), None);
    }

    // ──────────────────────────────────────────────────────────────
    // bd-a6dvrdg1: wait_until_accepting — gate the browser-open on the
    // preview server actually accepting connections (not on the
    // throwaway port probe, which is dropped before the server binds).
    // See claude-notes/plans/2026-06-15-q2-preview-browser-race.md.
    // ──────────────────────────────────────────────────────────────

    /// Bind on an OS-assigned port, read it, drop the listener.
    /// Returns a port that was free a moment ago (a tiny TOCTOU window,
    /// acceptable for these timing tests).
    fn reserve_free_port() -> u16 {
        let l = StdTcpListener::bind("127.0.0.1:0").expect("probe bind");
        l.local_addr().expect("local_addr").port()
        // listener drops here
    }

    #[tokio::test]
    async fn wait_until_accepting_returns_true_when_listener_present() {
        // A bound listener — even one that never calls accept() — is
        // enough: the kernel completes the TCP handshake into the
        // backlog, so connect() succeeds. This is the exact readiness
        // threshold the fix relies on (bind, not the accept loop).
        let listener = StdTcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("local_addr").port();

        let start = std::time::Instant::now();
        let ready =
            wait_until_accepting("127.0.0.1", port, std::time::Duration::from_secs(5)).await;
        let elapsed = start.elapsed();

        assert!(ready, "a bound listener should be reported as accepting");
        assert!(
            elapsed < std::time::Duration::from_secs(1),
            "should connect on the first (fast) attempt; elapsed={elapsed:?}"
        );
    }

    #[tokio::test]
    async fn wait_until_accepting_times_out_when_nothing_listening() {
        // Nothing is listening on a just-freed port → connect keeps
        // failing → we return false only after the total timeout.
        let port = reserve_free_port();

        let timeout = std::time::Duration::from_millis(150);
        let start = std::time::Instant::now();
        let ready = wait_until_accepting("127.0.0.1", port, timeout).await;
        let elapsed = start.elapsed();

        assert!(!ready, "no listener → must report not-accepting");
        assert!(
            elapsed >= timeout,
            "must wait out the full timeout before giving up; elapsed={elapsed:?}, timeout={timeout:?}"
        );
    }

    #[tokio::test]
    async fn wait_until_accepting_unblocks_when_listener_appears_late() {
        // The direct regression for the race: the server's listener
        // shows up *after* we start waiting. We must keep polling and
        // return true once it binds — not give up early, not return
        // before it appears.
        let port = reserve_free_port();

        // Bind the "server" ~150ms from now and hold it open well past
        // the expected connect so the handshake has something to land on.
        let late = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            let listener = StdTcpListener::bind(("127.0.0.1", port)).expect("late bind");
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            drop(listener);
        });

        let start = std::time::Instant::now();
        let ready =
            wait_until_accepting("127.0.0.1", port, std::time::Duration::from_secs(5)).await;
        let elapsed = start.elapsed();

        assert!(ready, "should connect once the late listener binds");
        assert!(
            elapsed >= std::time::Duration::from_millis(120),
            "should have waited for the late bind rather than returning instantly; elapsed={elapsed:?}"
        );
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "should return well before the timeout once the listener is up; elapsed={elapsed:?}"
        );
        late.abort();
    }

    // ──────────────────────────────────────────────────────────────
    // Phase 3 (bd-6y0p1bne): wait_until_healthy — join mode's
    // browser-open gate is an HTTP /health roundtrip through the
    // tunnel, not a bare TCP accept (which the proxy always grants,
    // even when the tunnel's far side is gone). Since the payload
    // plan's Phase 3 (bd-tl2j8js8) the preflight runs over raw
    // `open_stream` bi-streams before the local port exists, so these
    // tests put a hermetic tunnel pair in front of the canned server.
    // ──────────────────────────────────────────────────────────────

    /// Serve a fixed HTTP/1.1 response to every connection on a fresh
    /// loopback port; returns the bound address. Task dies with the test.
    async fn spawn_canned_http(response: &'static str) -> std::net::SocketAddr {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind canned server");
        let addr = listener.local_addr().expect("local_addr");
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf).await;
                    let _ = sock.write_all(response.as_bytes()).await;
                });
            }
        });
        addr
    }

    /// A hermetic tunnel pair in front of `target` (no n0
    /// infrastructure). The host handle is returned so the test keeps
    /// it alive.
    async fn hermetic_conn(
        target: std::net::SocketAddr,
    ) -> (quarto_p2p::TunnelConnection, quarto_p2p::TunnelHostHandle) {
        let (ticket, host) = quarto_p2p::TunnelHost::spawn(
            quarto_p2p::TunnelHostConfig {
                preset: quarto_p2p::EndpointPreset::HermeticLoopback,
                ..Default::default()
            },
            target,
        )
        .await
        .expect("spawn tunnel host");
        let conn = quarto_p2p::TunnelClient::connect(
            quarto_p2p::TunnelClientConfig {
                preset: quarto_p2p::EndpointPreset::HermeticLoopback,
                ..Default::default()
            },
            ticket,
        )
        .await
        .expect("connect");
        (conn, host)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn wait_until_healthy_true_on_200() {
        let addr = spawn_canned_http(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
        )
        .await;
        let (conn, host) = hermetic_conn(addr).await;
        assert!(
            wait_until_healthy(&conn, std::time::Duration::from_secs(5)).await,
            "a 200 /health must count as ready"
        );
        conn.shutdown().await.expect("connection shutdown");
        host.shutdown().await.expect("host shutdown");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn wait_until_healthy_false_on_non_200() {
        // A reachable server that answers 503 (e.g. the tunnel is up
        // but the host hub is not) must NOT count as ready.
        let addr = spawn_canned_http(
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (conn, host) = hermetic_conn(addr).await;
        let timeout = std::time::Duration::from_millis(300);
        let start = std::time::Instant::now();
        let ready = wait_until_healthy(&conn, timeout).await;
        assert!(!ready, "non-200 answers must not count as healthy");
        assert!(
            start.elapsed() >= timeout,
            "must keep polling until the deadline in case health recovers"
        );
        conn.shutdown().await.expect("connection shutdown");
        host.shutdown().await.expect("host shutdown");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn wait_until_healthy_false_when_nothing_listening() {
        // The tunnel host is up but its target port is closed: the
        // stream opens, then the host resets it (target unavailable).
        let port = reserve_free_port();
        let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let (conn, host) = hermetic_conn(addr).await;
        let ready = wait_until_healthy(&conn, std::time::Duration::from_millis(200)).await;
        assert!(!ready, "no listener behind the tunnel → not healthy");
        conn.shutdown().await.expect("connection shutdown");
        host.shutdown().await.expect("host shutdown");
    }
}
