/*
 * project/orchestrator.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * `ProjectType` trait + two-pass driver.
 */

//! Project orchestration.
//!
//! # Two passes
//!
//! The driver ([`ProjectPipeline`]) runs every file in a project
//! through **two passes**:
//!
//! - **Pass 1** advances each file as far as
//!   [`DocumentProfileStage`](crate::stage::DocumentProfileStage) —
//!   parse + metadata merge only. Pass 1 extracts each file's
//!   [`DocumentProfile`](crate::document_profile::DocumentProfile),
//!   collecting the full `Vec` into a
//!   [`ProjectIndex`](super::index::ProjectIndex).
//! - **Pass 2** runs the full per-file render, with the Pass-1
//!   `ProjectIndex` available on
//!   [`StageContext::project_index`](crate::stage::StageContext).
//!   Phase-1 stages do not consume it; Phase-2+ (sidebar generate,
//!   cross-doc link rewriting) will.
//!
//! Between the two passes, the project's [`ProjectType`]
//! implementation runs its `pre_render` hook. After Pass 2 it runs
//! `post_render`.
//!
//! # Pass-2 resumption (v1)
//!
//! Phase 1 v1 re-runs the head pipeline inside Pass 2. This wastes a
//! parse + metadata-merge per file versus resuming from the cloned
//! `PipelineData::AtProfile`. The re-work is accepted for v1 because
//! it keeps the CLI rewiring scoped to *orchestration* — threading a
//! pre-built `AtProfile` through `render_document_to_file` is a
//! separate refactor.  A follow-up beads issue tracks the
//! optimization.

use async_trait::async_trait;

use quarto_error_reporting::{DiagnosticKind, DiagnosticMessage, DiagnosticMessageBuilder};

use crate::Result;

use super::drafts::{DraftView, RenderAudience};
use super::index::ProjectIndex;
use super::{ProjectContext, ProjectKind};

// Phase 9 sub-phase 9.1 lifted these from `cfg(not(wasm32))` so
// `ProjectPipeline` can drive Pass-1 / Pass-2 on WASM as well as
// natively. The orchestration logic is now platform-agnostic; only
// the disk-writing renderer (`RenderToFileRenderer`) and the
// disk-writing post-render hooks (`copy_favicon`, `write_sitemap`,
// `write_robots_txt`) stay native-only.
use std::sync::Arc;

use quarto_system_runtime::SystemRuntime;

use crate::error::QuartoError;

use crate::format::Format;
#[cfg(not(target_arch = "wasm32"))] // only the gated single-file-merge dispatch uses it
use crate::format::FormatIdentifier;

use super::DocumentInfo;

use super::pass2_renderer::Pass2Renderer;

// `RenderToFileOptions` and `RenderToFileRenderer` reference
// `render_document_to_file`, which is native-only. Stay gated to
// native; WASM callers wire their own renderer through
// `ProjectPipeline::with_renderer`.
#[cfg(not(target_arch = "wasm32"))]
use crate::render_to_file::{RenderToFileOptions, RenderToFileResult};

#[cfg(not(target_arch = "wasm32"))]
use super::pass2_renderer::RenderToFileRenderer;

// WASM-visible placeholder for `RenderToFileResult` so the
// `ProjectType::post_render` trait signature
// (`outputs: &[RenderToFileResult]`) compiles on WASM. The slice is
// always empty there because the WASM Pass-2 renderer's `Output` is
// a `WasmPassTwoOutput` (sub-phase 9.2) and the orchestrator's
// `run_wasm` driver substitutes `&[]` when calling `post_render`.
#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
pub struct RenderToFileResult;

/// Process-wide accumulator of the OS thread IDs that have executed
/// at least one Pass-1 profile extraction. Backed by a `Mutex` over
/// `HashSet<ThreadId>` because the cardinality is low (one entry per
/// rayon worker thread; ~`available_parallelism()` total) and 574
/// lock acquisitions per render are invisible against tree-sitter
/// CPU cost.
///
/// Pre-parallelization (bd-m7x9s Phase 0) this is always `{current
/// thread}` ⇒ `len() == 1`. Post-Phase-2 it should grow to the size
/// of the rayon pool. Surfaced through [`pass1_threads_used()`] for
/// the `perf.pass1 threads_used=K` gauge. This is observability only —
/// realized thread count is a non-deterministic scheduler outcome, not
/// a behavioral contract, so it is intentionally not asserted in tests
/// (see bd-3klmk).
static PASS1_THREADS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashSet<std::thread::ThreadId>>,
> = std::sync::OnceLock::new();

/// Cumulative count of documents processed by Pass-1 since process
/// start. Pairs with [`pass1_wall_nanos()`] to derive average per-doc
/// cost from `QUARTO_PERF_STATS=1` output.
static PASS1_DOCS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Cumulative wall-clock time spent in [`ProjectPipeline::pass_one`]
/// since process start, in nanoseconds. Only the outer pass_one
/// timer contributes — individual `profile_with_cache` calls don't
/// stop the clock — so under rayon this is wall time, not the sum
/// of per-doc CPU.
static PASS1_WALL_NANOS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn pass1_threads_record() {
    let mu = PASS1_THREADS.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    if let Ok(mut set) = mu.lock() {
        set.insert(std::thread::current().id());
    }
}

/// Number of distinct OS threads that have executed at least one
/// Pass-1 profile extraction since the process started.
///
/// Reports `0` if no Pass-1 has run yet (the underlying set is
/// lazy-initialized on first record).
pub fn pass1_threads_used() -> usize {
    PASS1_THREADS
        .get()
        .map_or(0, |mu| mu.lock().map_or(0, |s| s.len()))
}

/// Number of documents Pass-1 has processed since process start.
pub fn pass1_docs_seen() -> usize {
    PASS1_DOCS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Cumulative wall-clock time (nanoseconds) spent in
/// [`ProjectPipeline::pass_one`] since process start.
pub fn pass1_wall_nanos() -> u64 {
    PASS1_WALL_NANOS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Print `perf.pass1 docs=N threads_used=K wall_ms=W` to stderr when
/// `QUARTO_PERF_STATS=1`. Call once at the end of a top-level command
/// (e.g. `q2 render`) — counterpart of
/// [`crate::engine::print_discovery_stats_if_enabled`].
pub fn print_pass1_stats_if_enabled() {
    if !std::env::var_os("QUARTO_PERF_STATS").is_some_and(|v| v == "1") {
        return;
    }
    let docs = pass1_docs_seen();
    let threads = pass1_threads_used();
    let wall_ms = pass1_wall_nanos() / 1_000_000;
    eprintln!("perf.pass1 docs={docs} threads_used={threads} wall_ms={wall_ms}");
}

// ── Pass-2 perf gauge (bd-3gj56) — mirrors the Pass-1 statics above ──

/// OS thread IDs that have rendered at least one Pass-2 document.
/// One entry per active rayon worker; `len()` is the realized
/// parallelism. Observability only — not a behavioral contract.
static PASS2_THREADS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashSet<std::thread::ThreadId>>,
> = std::sync::OnceLock::new();
/// Cumulative count of documents rendered by Pass-2 since process start.
static PASS2_DOCS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Cumulative wall-clock time (ns) spent in Pass-2 batch dispatch.
static PASS2_WALL_NANOS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Record the current thread as having executed Pass-2 work. Called
/// once per document (parallel: from each rayon worker; serial: from
/// the dispatch thread).
pub(crate) fn pass2_threads_record() {
    let mu = PASS2_THREADS.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    if let Ok(mut set) = mu.lock() {
        set.insert(std::thread::current().id());
    }
}

/// Add to the cumulative Pass-2 doc count and wall time. Called once
/// per `render_batch` dispatch.
pub(crate) fn pass2_record(docs: usize, wall_nanos: u64) {
    PASS2_DOCS.fetch_add(docs, std::sync::atomic::Ordering::Relaxed);
    PASS2_WALL_NANOS.fetch_add(wall_nanos, std::sync::atomic::Ordering::Relaxed);
}

/// Number of distinct OS threads that rendered Pass-2 documents.
pub fn pass2_threads_used() -> usize {
    PASS2_THREADS
        .get()
        .map_or(0, |mu| mu.lock().map_or(0, |s| s.len()))
}

/// Print `perf.pass2 docs=N threads_used=K wall_ms=W` to stderr when
/// `QUARTO_PERF_STATS=1`. Counterpart of [`print_pass1_stats_if_enabled`].
pub fn print_pass2_stats_if_enabled() {
    if !std::env::var_os("QUARTO_PERF_STATS").is_some_and(|v| v == "1") {
        return;
    }
    let docs = PASS2_DOCS.load(std::sync::atomic::Ordering::Relaxed);
    let threads = pass2_threads_used();
    let wall_ms = PASS2_WALL_NANOS.load(std::sync::atomic::Ordering::Relaxed) / 1_000_000;
    eprintln!("perf.pass2 docs={docs} threads_used={threads} wall_ms={wall_ms}");
}

// ── Pass-1 engine-resolution gauge (Plan 6 Phase 5) — mirrors the Pass-1/
// Pass-2 statics above ──────────────────────────────────────────────────

/// Cumulative count of documents whose `DocumentProfile.engine_resolution`
/// was `Some` (resolved load-free) since process start.
static PASS1_ENGINE_LIFTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Cumulative count of documents whose `DocumentProfile.engine_resolution`
/// was `None` (fell through to Pass-2's loading resolver) since process
/// start.
static PASS1_ENGINE_FELL_THROUGH: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Add to the cumulative lifted/fell-through tallies. Called once per
/// `run_inner` invocation, from the SAME tally `run_inner` computes for
/// the decision-5 warning gate (do not fold a second count elsewhere).
pub(crate) fn pass1_engine_resolution_record(lifted: usize, fell_through: usize) {
    PASS1_ENGINE_LIFTED.fetch_add(lifted, std::sync::atomic::Ordering::Relaxed);
    PASS1_ENGINE_FELL_THROUGH.fetch_add(fell_through, std::sync::atomic::Ordering::Relaxed);
}

/// Print `perf.pass1-engine-resolution lifted=N fell_through=M` to stderr
/// when `QUARTO_PERF_STATS=1`. Counterpart of
/// [`print_pass1_stats_if_enabled`] / [`print_pass2_stats_if_enabled`].
pub fn print_pass1_engine_resolution_stats_if_enabled() {
    if !std::env::var_os("QUARTO_PERF_STATS").is_some_and(|v| v == "1") {
        return;
    }
    let lifted = PASS1_ENGINE_LIFTED.load(std::sync::atomic::Ordering::Relaxed);
    let fell_through = PASS1_ENGINE_FELL_THROUGH.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("perf.pass1-engine-resolution lifted={lifted} fell_through={fell_through}");
}

/// The decision-5 emit GATE: whether the fall-through warning should fire.
///
/// `fell_through` is the tally `run_inner` computes from `pass_one`'s
/// profiles; `engines_needing_load` is the SAME-project
/// `EngineRegistry::engines_needing_load` result. The two are computed
/// independently and CAN disagree — a claims-less engine may be registered
/// (`engines_needing_load` non-empty) while every document still lifts via
/// P1-P3, e.g. an all-markdown project (`fell_through == 0`); that project
/// must stay silent (`warning_silent_when_all_lift`). The correct gate
/// keys ONLY on `fell_through`; `engines_needing_load` is accepted (and
/// unused) here purely so the two candidate gate expressions have the same
/// call-site shape and a revert to the alternative is a one-line diff, not
/// a signature change.
fn pass1_engine_resolution_should_warn(
    fell_through: usize,
    _engines_needing_load: &[(String, Option<std::path::PathBuf>)],
) -> bool {
    fell_through > 0
}

/// Build the Plan 6 decision-5 warning: at least one engine extension
/// declares no static language claims, so Pass-1 could not resolve every
/// document load-free. `engines` is `EngineRegistry::engines_needing_load`'s
/// result for the project-grain tabled-name set (`ProjectContext::
/// tabled_engines`); `fell_through`/`total` back the impact clause.
///
/// The caller decides WHETHER to emit (gate:
/// `pass1_engine_resolution_should_warn`) — this function only builds the
/// message text, so it has no opinion on emission and is unit-testable in
/// isolation.
///
/// Engine as subject (title); the impact clause names the affected
/// document count (problem); both fixes — static `claims:` in
/// `_extension.yml`, or a claim table in `_quarto.yml` — appear in the
/// hint. No per-doc language reporting: fall-through is a project-grain
/// condition, so per-doc detail would add plumbing, not signal.
fn pass1_engine_resolution_warning(
    engines: &[(String, Option<std::path::PathBuf>)],
    fell_through: usize,
    total: usize,
) -> DiagnosticMessage {
    let subject = match engines {
        [(name, _)] => format!("engine extension `{name}` declares no static language claims"),
        _ => format!(
            "{} engine extensions declare no static language claims",
            engines.len()
        ),
    };

    let mut builder = DiagnosticMessageBuilder::warning(subject)
        .with_code("Q-16-11")
        .problem(format!(
            "so engine resolution must wait for render time. Execution-language \
             indexing is unavailable for {fell_through} of {total} documents."
        ));

    for (name, path) in engines {
        let path_str = path
            .as_ref()
            .map_or_else(|| "path unknown".to_string(), |p| p.display().to_string());
        builder = builder.add_detail(format!("`{name}` ({path_str})"));
    }

    builder
        .add_hint(
            "declare the extension's claims statically in its _extension.yml — \
             e.g. `claims: [python]`, one line — or, if you cannot edit the \
             extension, supply its claim table in _quarto.yml:\n\n  engines:\n    \
             - <engine-name>:\n        claims: [<language>]\n\n  Affected documents \
             will then resolve at index time. Rendering is unaffected.",
        )
        .build()
}

/// Pass-2 output and selection information for project post-render hooks.
#[derive(Default)]
pub struct PostRenderOutputs<'a> {
    /// Files actually produced on disk (empty for the in-memory WASM renderer).
    pub paths: &'a [std::path::PathBuf],
    /// Absolute source paths selected for a partial render, including
    /// dependents pulled in by the graph. `None` means a full render.
    pub selected_sources: Option<&'a std::collections::HashSet<std::path::PathBuf>>,
}

/// Orchestration hooks implemented by each project kind.
///
/// Phase-1 ships [`DefaultProjectType`] (no-op hooks used for
/// single-file and loose-directory renders) and
/// [`WebsiteProjectType`] (identical placeholder; Phase-2+ will fill
/// in the website-specific hooks).
///
/// Trait methods are `async` because future website hooks (sitemap
/// writing, favicon copying, remote resource fetches) want async I/O.
/// The no-op default implementations mean current callers pay zero
/// cost. The `?Send` bound matches the pipeline's own stage trait so
/// an eventual `rayon + pollster-per-worker` parallelism path does
/// not require migrating the rest of the stage graph.
#[async_trait(?Send)]
pub trait ProjectType {
    /// The tag this implementation serves.
    fn kind(&self) -> ProjectKind;

    /// Name of the project's shared "lib" directory (e.g.
    /// `"site_libs"` for websites). The empty string indicates
    /// the project type has **no** shared lib directory: in that
    /// case [`ArtifactScope::Project`] artifacts resolve under
    /// the same per-page resource directory as
    /// [`ArtifactScope::Page`] artifacts (preserving pre-Phase-5
    /// single-doc behavior).
    ///
    /// Returns an owned `String` rather than `&'static str` so
    /// implementations can later read the value from
    /// [`ProjectContext::config`] when the user-config override
    /// (`project.lib-dir:`) lands without churning this trait
    /// signature.
    ///
    /// See `claude-notes/plans/2026-04-24-websites-phase-5.md`
    /// Decision 4 for the design rationale.
    ///
    /// [`ArtifactScope::Project`]: crate::artifact::ArtifactScope::Project
    /// [`ArtifactScope::Page`]: crate::artifact::ArtifactScope::Page
    fn lib_dir(&self) -> String {
        String::new()
    }

    /// Called once per project, after Pass 1 and before Pass 2.
    /// Default: no-op.
    ///
    /// The `runtime` parameter matches `post_render`/`post_resources`:
    /// implementations that read project files (e.g. book projects building
    /// their chapter list) must go through it rather than `std::fs`, so
    /// the WASM hub-client VFS works the same way.
    async fn pre_render(
        &self,
        _project: &mut ProjectContext,
        _index: &ProjectIndex,
        _runtime: &dyn quarto_system_runtime::SystemRuntime,
    ) -> Result<()> {
        Ok(())
    }

    /// Called once per project, after Pass 2. Default: no-op.
    ///
    /// **Phase 5:** receives the orchestrator's project-wide
    /// artifact accumulator (filled by per-doc Pass-2 renders
    /// merging their drained Project-scoped artifacts). Project
    /// types with a non-empty [`Self::lib_dir`] (e.g. websites)
    /// flush this through `resolver.on_disk_path_for(...)`, which
    /// routes to either `{output_dir}/{lib_dir}/...` (native) or
    /// `{vfs_root}/...` (WASM hub-client).
    ///
    /// Project types with an empty `lib_dir` (default / book /
    /// manuscript today) receive an empty accumulator — Pass-2
    /// renderers detect the empty-lib-dir case and flush
    /// Project-scoped artifacts in-place via the per-page
    /// resolver instead of routing them through this hook
    /// (see `render_to_file::render_document_to_file` on native
    /// and `pass2_renderer::RenderToHtmlRenderer` on WASM).
    ///
    /// **Phase 7:** `diagnostics` is a project-level diagnostic
    /// channel surfaced through [`ProjectRenderSummary`]. The
    /// website hook uses it for non-fatal warnings (e.g.
    /// `website.favicon` references a missing source file).
    ///
    /// `outputs` distinguishes the on-disk files produced from the
    /// sources selected before rendering, so hooks can tell an unselected
    /// page from a selected page that failed to produce its output.
    /// The resolver is the single source of truth for where Project-scope
    /// artifacts live on disk or in the VFS.
    async fn post_render(
        &self,
        project: &ProjectContext,
        index: &ProjectIndex,
        _outputs: &PostRenderOutputs<'_>,
        _project_artifacts: &crate::artifact::ArtifactStore,
        _resolver: &crate::resource_resolver::ResourceResolverContext,
        _runtime: &dyn quarto_system_runtime::SystemRuntime,
        diagnostics: &mut Vec<DiagnosticMessage>,
    ) -> Result<()> {
        // Only website projects write redirect stubs. Every other
        // project type says so rather than dropping the key in
        // silence — the silence *was* the original bug report
        // (bd-aliases-redirects-missing-sch7cd1g): a porting project
        // got no signal that its redirects had disappeared.
        super::aliases::warn_aliases_ignored(index, diagnostics);
        // Same policy for `website.llms-txt`
        // (bd-llms-txt-unimplemented-oih6z6j7): only website
        // projects emit llms.txt + markdown companions, and an
        // accepted-but-inert key deserves a signal, not silence.
        if let Some(meta) = project.config.metadata.as_ref()
            && super::website_config::website_llms_txt_enabled(meta)
        {
            diagnostics.push(
                quarto_error_reporting::DiagnosticMessageBuilder::warning(
                    "`website.llms-txt: true` has no effect in this project type",
                )
                .problem(
                    "llms.txt and per-page markdown companions are written only for \
                     `website` projects.",
                )
                .add_hint("Set `project: type: website` in `_quarto.yml`?")
                .build(),
            );
        }
        // And for `website.case-sensitive-paths` (GH #944): it only
        // changes how alias stubs are planned, which only website
        // projects do.
        if let Some(meta) = project.config.metadata.as_ref()
            && super::website_config::website_case_sensitive_paths(meta)
        {
            diagnostics.push(
                quarto_error_reporting::DiagnosticMessageBuilder::warning(
                    "`website.case-sensitive-paths: true` has no effect in this project type",
                )
                .problem(
                    "The option only governs `aliases:` redirect stubs, which are written only \
                     for `website` projects.",
                )
                .add_hint("Set `project: type: website` in `_quarto.yml`?")
                .build(),
            );
        }
        Ok(())
    }

    /// Hook that runs **after** the orchestrator's resource-copy pass
    /// (bd-o8pr) — i.e. after every other producer of output-dir
    /// files. Native-only in practice: the orchestrator calls it
    /// inside the same `#[cfg(not(wasm32))]` block as the resource
    /// copy. Default: no-op.
    ///
    /// This late position exists for writes that must consult the
    /// *complete* set of files on disk before claiming a path — the
    /// Ask this project type to hand the website search build to the
    /// caller instead of running it in `post_resources`
    /// (bd-static-first-page-rgtdljr8). The default ignores the request:
    /// a project type without a search index has nothing to defer, and
    /// one that keeps building it inline is still correct, only slower
    /// to return.
    #[cfg(not(target_arch = "wasm32"))]
    fn defer_search(&mut self, _slot: super::search::DeferredSearch) {}

    /// Ask this project type to leave the website search index alone in
    /// this render: neither planned nor built. For a render whose caller
    /// renders the whole project right afterwards
    /// ([`ProjectPipeline::with_exact_subset`]): planning reads every
    /// page's cached capture, which on a large site costs more than
    /// rendering the one page did. The default ignores the request, as
    /// for [`Self::defer_search`].
    #[cfg(not(target_arch = "wasm32"))]
    fn leave_search_out(&mut self) {}

    /// llms companion writes (bd-llms-txt-unimplemented-oih6z6j7)
    /// refuse to overwrite anything they didn't generate (Q-5-28),
    /// which is only sound once resource copies have landed.
    async fn post_resources(
        &self,
        _project: &ProjectContext,
        _index: &ProjectIndex,
        _project_artifacts: &crate::artifact::ArtifactStore,
        _runtime: &dyn quarto_system_runtime::SystemRuntime,
        _diagnostics: &mut Vec<DiagnosticMessage>,
    ) -> Result<()> {
        Ok(())
    }
}

/// No-op orchestration used for the [`ProjectKind::Default`] tag.
///
/// Every single-file and loose-directory render in Phase 1 runs
/// through this type. The orchestrator invariant from Phase 0
/// ("no `is_project?` branch") is satisfied because even a bare file
/// is just a `DefaultProjectType` project with one entry in
/// `project.files`.
pub struct DefaultProjectType;

#[async_trait(?Send)]
impl ProjectType for DefaultProjectType {
    fn kind(&self) -> ProjectKind {
        ProjectKind::Default
    }
}

/// Placeholder website implementation for Phase 1.
///
/// Phase 1 only needs the tag to dispatch correctly. Phase 2 adds
/// sidebar / navbar generate transforms, Phase 5 adds `site_libs/`,
/// Phase 7 adds the post-render hooks (sitemap, favicon).
#[derive(Default)]
pub struct WebsiteProjectType {
    /// Where to leave the search job instead of running it. See
    /// [`ProjectType::defer_search`].
    #[cfg(not(target_arch = "wasm32"))]
    deferred_search: Option<super::search::DeferredSearch>,
    /// See [`ProjectType::leave_search_out`].
    #[cfg(not(target_arch = "wasm32"))]
    search_left_out: bool,
}

#[async_trait(?Send)]
impl ProjectType for WebsiteProjectType {
    fn kind(&self) -> ProjectKind {
        ProjectKind::Website
    }

    fn lib_dir(&self) -> String {
        "site_libs".to_string()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn defer_search(&mut self, slot: super::search::DeferredSearch) {
        self.deferred_search = Some(slot);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn leave_search_out(&mut self) {
        self.search_left_out = true;
    }

    /// Run the website post-render hooks.
    ///
    /// **Cross-platform** (Phase 9 sub-phase 9.2):
    /// 1. **[`flush_project_artifacts`]** (Phase 5; resolver-driven) —
    ///    write the Project-scoped artifacts accumulated across every
    ///    Pass-2 render to whatever destination the resolver decides:
    ///    `<output_dir>/site_libs/...` natively, or
    ///    `/.quarto/project-artifacts/...` in the hub-client VFS.
    ///
    /// [`flush_project_artifacts`]: crate::artifact_flush::flush_project_artifacts
    ///
    /// **Native-only** (the rest write into the on-disk
    /// `<output_dir>` which doesn't exist in the in-browser
    /// preview):
    ///
    /// 2. **`copy_favicon`** (Phase 7) — copy `website.favicon`
    ///    from the project root to the output dir.
    /// 3. **`write_sitemap`** (Phase 7) — emit `sitemap.xml` when
    ///    `website.site-url` is set.
    /// 4. **`write_robots_txt`** (Phase 7) — emit `robots.txt`
    ///    (user-provided file wins; otherwise auto-generate when
    ///    `website.site-url` is set).
    ///
    /// The last, **`write_root_index_redirect`** (GH #1509), writes a
    /// root `index.html` redirect when the site has no root page.
    ///
    /// Each hook short-circuits cleanly when its triggering config
    /// is absent, so a website project that opts in to none of
    /// these features just runs the project-artifact flush.
    async fn post_render(
        &self,
        project: &ProjectContext,
        index: &ProjectIndex,
        outputs: &PostRenderOutputs<'_>,
        project_artifacts: &crate::artifact::ArtifactStore,
        resolver: &crate::resource_resolver::ResourceResolverContext,
        runtime: &dyn quarto_system_runtime::SystemRuntime,
        diagnostics: &mut Vec<DiagnosticMessage>,
    ) -> Result<()> {
        use super::perf_steps::time_step;
        time_step("post_render.flush_artifacts", runtime, || {
            crate::artifact_flush::flush_project_artifacts(project_artifacts, resolver, runtime)
        })?;
        // The remaining hooks write to the on-disk output dir,
        // which only exists natively. WASM hub-client renders skip
        // them — see Phase 9 plan §Decision 4.
        #[cfg(not(target_arch = "wasm32"))]
        {
            use super::website_post_render::{
                copy_favicon, copy_footer_images, copy_navbar_logo, write_alias_redirects,
                write_robots_txt, write_root_index_redirect, write_sitemap,
            };
            time_step("post_render.site_assets", runtime, || -> Result<()> {
                copy_favicon(project, runtime, diagnostics)?;
                copy_navbar_logo(project, runtime, diagnostics)?;
                copy_footer_images(project, runtime, diagnostics)
            })?;
            time_step("post_render.sitemap", runtime, || -> Result<()> {
                write_sitemap(project, index, outputs.paths, runtime)?;
                write_robots_txt(project, runtime)
            })?;
            // `aliases:` redirect stubs
            // (bd-aliases-redirects-missing-sch7cd1g). Unlike its
            // neighbours this hook can *fail* the render: an alias
            // collision is an error, not a warning, because the
            // alternative is a redirect silently pointing at the
            // wrong page. See the `Q-5-23`..`Q-5-26` docs pages.
            time_step("post_render.aliases", runtime, || {
                write_alias_redirects(project, index, runtime, diagnostics)
            })?;
            // L7 (`bd-qf7r`): replace listing description / image
            // placeholder envelopes with engine-rendered preview
            // content read from sibling outputs. Bracketed feature
            // — see `super::listing::post_render_upgrade` header
            // comment for the discipline this enforces.
            time_step("post_render.listings", runtime, || {
                super::listing::post_render_upgrade::substitute_listing_placeholders(
                    project,
                    outputs.paths,
                    &|source| {
                        outputs.selected_sources.is_some_and(|selected| {
                            index.lookup_by_source(source).is_some()
                                && !selected.contains(&project.dir.join(source))
                        })
                    },
                    runtime,
                    diagnostics,
                )
            })?;
            // L9 (`bd-o90m`): finalize staged RSS feeds. Walks
            // `project.output_dir` for `*.feed-{full|partial|metadata}-staged`
            // files emitted by `ListingFeedStageTransform`,
            // substitutes the description-element placeholder
            // envelopes against engine-rendered sibling HTML
            // (using a per-call sibling-read cache), writes the
            // final `.xml`, and removes the staged file. Runs
            // *after* L7 so any host-page HTML that L7 rewrote
            // is finalized before the L9 reader extractors read
            // sibling content.
            time_step("post_render.feeds", runtime, || {
                super::listing::feed::complete_staged_feeds(project, runtime, diagnostics)
            })?;
            // Root `index.html` redirect when no page rendered there
            // (GH #1509). Last, as in Q1's `websitePostRender`, which
            // calls `ensureIndexPage` after everything else.
            time_step("post_render.index_redirect", runtime, || {
                write_root_index_redirect(project, index, outputs.paths, runtime)
            })?;
        }
        // Suppress unused-warnings on WASM where the cfg block above
        // is empty. The signature is fixed by the trait, and these
        // arguments are real (just unused on this target).
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (project, index, outputs, diagnostics);
        }
        Ok(())
    }

    /// llms.txt + markdown companions
    /// (bd-llms-txt-unimplemented-oih6z6j7). Runs *after* the
    /// resource-copy pass, deliberately: the companion writes refuse
    /// to overwrite any output-dir file they didn't generate
    /// (Q-5-28), and that ledger check is only sound once every
    /// other producer — rendered pages, site_libs, resource copies —
    /// has landed. Reads the captures `LlmsCaptureTransform`
    /// deposited as path-less Project artifacts.
    async fn post_resources(
        &self,
        project: &ProjectContext,
        index: &ProjectIndex,
        project_artifacts: &crate::artifact::ArtifactStore,
        runtime: &dyn quarto_system_runtime::SystemRuntime,
        diagnostics: &mut Vec<DiagnosticMessage>,
    ) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use super::perf_steps::time_step;
            time_step("post_resources.llms", runtime, || {
                super::llms_post_render::write_llms_artifacts(
                    project,
                    index,
                    project_artifacts,
                    runtime,
                    diagnostics,
                )
            })?;
            // Website search (bd-eip0naf4): Pagefind bundle under
            // `<lib_dir>/quarto-search/`, its manifest, and (when
            // wanted) the Quarto 1-shaped `search.json`, from the captures
            // `SearchCaptureStage` deposited. Same late slot as llms:
            // every page has rendered and every resource has landed.
            if !self.search_left_out {
                let lib_dir = self.lib_dir();
                // Planning is the render-bound half (capture cache); the
                // job is the build and write, which a caller may have
                // asked to run itself, after this render returns.
                let job = time_step("post_resources.search_plan", runtime, || {
                    super::search::writer::plan_search_index(
                        project,
                        index,
                        project_artifacts,
                        &lib_dir,
                        runtime,
                        diagnostics,
                    )
                })?;
                match &self.deferred_search {
                    Some(slot) => slot.put(job),
                    None => {
                        if let Some(job) = job {
                            time_step("post_resources.search", runtime, || {
                                job.run(runtime, diagnostics)
                            })?;
                        }
                    }
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (project, index, project_artifacts, runtime, diagnostics);
        }
        Ok(())
    }
}

/// Factory: pick a [`ProjectType`] based on the project's tag.
///
/// Unknown / not-yet-implemented tags fall back to
/// [`DefaultProjectType`] so Phase 1 doesn't crash on `_quarto.yml`
/// files declaring `project.type: manuscript` — that kind is tracked
/// by Phase-1 dispatch but has no behavior yet.
pub fn project_type_for(project: &ProjectContext) -> Box<dyn ProjectType> {
    match project.project_kind() {
        ProjectKind::Default => Box::new(DefaultProjectType),
        ProjectKind::Website => Box::new(WebsiteProjectType::default()),
        ProjectKind::Book => Box::new(crate::project::book::BookProjectType),
        ProjectKind::Manuscript => Box::new(DefaultProjectType),
    }
}

/// Error reported for a single file whose Pass-1 profile or
/// Pass-2 render failed.
///
/// `diagnostics` and `source_context` are populated when the
/// underlying error is a structured [`crate::error::ParseError`]
/// — i.e. the parser attached source-located diagnostics to it.
/// For other error variants (`Io`, `Other`, …) `diagnostics` is
/// empty and `source_context` is `None`; the user-facing message
/// still surfaces through `error`.
///
/// The `error` string is `e.to_string()`, which for
/// `QuartoError::Parse` already includes the rendered ariadne
/// snippet — so the CLI's text path doesn't need to consult the
/// structured fields. The hub-client / WASM path uses the
/// structured fields to produce Monaco markers and the in-app
/// preview overlay (bd-mwtf, bd-rqba).
#[derive(Debug)]
pub struct FileFailure {
    pub input: std::path::PathBuf,
    pub error: String,
    pub diagnostics: Vec<DiagnosticMessage>,
    pub source_context: Option<quarto_source_map::SourceContext>,
}

/// Build a [`FileFailure`] from a [`QuartoError`], extracting
/// structured diagnostics + source context when the error is a
/// [`ParseError`](crate::error::ParseError).
pub(crate) fn file_failure_from_error(input: std::path::PathBuf, e: QuartoError) -> FileFailure {
    let (diagnostics, source_context) = match &e {
        QuartoError::Parse(pe) => (pe.diagnostics.clone(), Some(pe.source_context.clone())),
        _ => (Vec::new(), None),
    };
    FileFailure {
        error: e.to_string(),
        input,
        diagnostics,
        source_context,
    }
}

/// Non-fatal diagnostics Pass 1 produced for a file that profiled
/// successfully (`--dry-run`, bd-render-dry-run-dyiq7d08).
///
/// A full render does not collect these: Pass 2 re-runs the same head
/// stages and reports them on the page's output, so keeping them here
/// too would print every warning twice. A dry run has no Pass 2, so
/// this is the only place they surface.
#[derive(Debug)]
pub struct FileDiagnostics {
    pub input: std::path::PathBuf,
    pub diagnostics: Vec<DiagnosticMessage>,
    pub source_context: quarto_source_map::SourceContext,
}

/// One file a dry run would have rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DryRunFile {
    pub input: std::path::PathBuf,
    /// The format key the file resolves to (`html`, `revealjs`, …).
    pub format: String,
    /// `true` when the file failed Pass 1 (it is listed, but a real
    /// render would skip it).
    pub failed: bool,
    /// Engines Pass 1 resolved for the file, in order (`jupyter`,
    /// `knitr`, …); `Some(vec![])` for a document with no executable
    /// code. `None` when the file failed or Pass 1 could not decide
    /// without loading an engine. Read by
    /// `q2 publish posit-connect --mode source` for the manifest's
    /// `quarto.engines`, without executing anything.
    pub engines: Option<Vec<String>>,
    /// Which engine owns each executable language (`python` →
    /// `jupyter`, `r` → `knitr`), from the same Pass-1 resolution; empty
    /// when `engines` is `None` or the document has no code.
    pub engine_languages: Vec<(String, String)>,
}

/// What a dry run (`--dry-run`) checked, for the summary line and the
/// machine-readable report. Present on [`ProjectRenderSummary::dry_run`]
/// only when the pipeline ran in dry-run mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DryRunReport {
    /// Files Pass 1 profiled (successfully or not). Under `--fail-fast`
    /// this can be fewer than the project's files.
    pub files_checked: usize,
    /// Files Pass 1 failed on.
    pub files_failed: usize,
    /// The files a real render would render, in `project.files` order,
    /// each with its resolved format.
    pub would_render: Vec<DryRunFile>,
}

/// Result of a full project render, generic over the per-page
/// output type produced by the configured
/// [`Pass2Renderer`](super::pass2_renderer::Pass2Renderer).
///
/// The native `quarto render` path uses `O = RenderToFileResult`;
/// the WASM hub-client path (Phase 9 sub-phase 9.2) uses
/// `O = WasmPassTwoOutput`. Defaulting to `RenderToFileResult` on
/// native keeps existing call sites source-compatible.
#[derive(Debug, Default)]
pub struct ProjectRenderSummary<O = RenderToFileResult> {
    /// Successful per-file outputs (in `project.files` order).
    pub outputs: Vec<O>,
    /// Pass-1 files that could not be profiled. These are dropped
    /// from the index but do not abort the run.
    pub pass1_failures: Vec<FileFailure>,
    /// Pass-2 files that failed to render. The CLI decides whether
    /// this is a non-zero exit.
    pub pass2_failures: Vec<FileFailure>,
    /// Project-level diagnostics emitted by
    /// [`ProjectType::post_render`] (Phase 7+). These are
    /// non-fatal warnings (e.g. missing favicon source) — failures
    /// surface as a returned `Err` instead.
    pub project_diagnostics: Vec<DiagnosticMessage>,
    /// `true` when the render was cut short because `--fail-fast` was
    /// set and at least one per-document error was seen. The reported
    /// failures are then **not** exhaustive — remaining files were not
    /// checked. Always `false` without `--fail-fast`.
    pub stopped_early: bool,
    /// Pass-1 warnings on files that profiled successfully. Populated
    /// only by a dry run; see [`FileDiagnostics`].
    pub pass1_diagnostics: Vec<FileDiagnostics>,
    /// `Some` exactly when the pipeline ran in dry-run mode
    /// ([`ProjectPipeline::with_dry_run`]).
    pub dry_run: Option<DryRunReport>,
}

impl<O> ProjectRenderSummary<O> {
    /// True if any file (Pass 1 or Pass 2) failed.
    pub fn has_failures(&self) -> bool {
        !self.pass1_failures.is_empty() || !self.pass2_failures.is_empty()
    }
}

/// Total error / warning counts aggregated across an entire render
/// (bd-ooleh).
///
/// These are **diagnostic-level** counts — an estimate of how many
/// distinct problems a user must resolve to reach a clean build, not a
/// count of failed files. Only [`DiagnosticKind::Error`] and
/// [`DiagnosticKind::Warning`] are tallied; `Info` / `Note` are
/// ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiagnosticCounts {
    pub errors: usize,
    pub warnings: usize,
}

impl DiagnosticCounts {
    /// True when there is nothing to report (a clean run).
    pub fn is_empty(&self) -> bool {
        self.errors == 0 && self.warnings == 0
    }

    /// Tally a slice of diagnostics by severity, ignoring `Info` /
    /// `Note`.
    fn add_diagnostics(&mut self, diagnostics: &[DiagnosticMessage]) {
        for diagnostic in diagnostics {
            match diagnostic.kind {
                DiagnosticKind::Error => self.errors += 1,
                DiagnosticKind::Warning => self.warnings += 1,
                DiagnosticKind::Info | DiagnosticKind::Note => {}
            }
        }
    }
}

/// Expose the per-page diagnostics carried by a Pass-2 output so
/// [`ProjectRenderSummary::diagnostic_counts`] can tally warnings from
/// *successful* renders without knowing the concrete output type
/// (native [`RenderToFileResult`] vs the WASM `WasmPassTwoOutput`).
pub trait OutputDiagnostics {
    fn diagnostics(&self) -> &[DiagnosticMessage];

    /// Mutable access to the same diagnostics, so severity-promotion
    /// policies (`--strict`, bd-yjs54ptg) can rewrite `kind` in place.
    fn diagnostics_mut(&mut self) -> &mut [DiagnosticMessage];

    /// What the `diagnostics:` policy needs to scope this output's
    /// diagnostics (bd-i72u0l3v): the document that was rendered, the
    /// diagnostics as a `Vec` (suppression removes entries), and the
    /// context their locations resolve in. `None` when the output
    /// carries no diagnostics at all.
    fn diagnostic_scope(&mut self) -> Option<OutputDiagnosticScope<'_>>;
}

/// See [`OutputDiagnostics::diagnostic_scope`].
pub struct OutputDiagnosticScope<'a> {
    pub input: &'a std::path::Path,
    pub diagnostics: &'a mut Vec<DiagnosticMessage>,
    pub source_context: &'a quarto_source_map::SourceContext,
}

#[cfg(not(target_arch = "wasm32"))]
impl OutputDiagnostics for RenderToFileResult {
    fn diagnostics(&self) -> &[DiagnosticMessage] {
        &self.render_output.diagnostics
    }

    fn diagnostics_mut(&mut self) -> &mut [DiagnosticMessage] {
        &mut self.render_output.diagnostics
    }

    fn diagnostic_scope(&mut self) -> Option<OutputDiagnosticScope<'_>> {
        Some(OutputDiagnosticScope {
            input: &self.input_path,
            diagnostics: &mut self.render_output.diagnostics,
            source_context: &self.render_output.source_context,
        })
    }
}

#[cfg(target_arch = "wasm32")]
impl OutputDiagnostics for RenderToFileResult {
    fn diagnostics(&self) -> &[DiagnosticMessage] {
        // The WASM placeholder never carries diagnostics (see the
        // `cfg(target_arch = "wasm32")` definition above).
        &[]
    }

    fn diagnostics_mut(&mut self) -> &mut [DiagnosticMessage] {
        &mut []
    }

    fn diagnostic_scope(&mut self) -> Option<OutputDiagnosticScope<'_>> {
        None
    }
}

impl OutputDiagnostics for super::pass2_renderer::WasmPassTwoOutput {
    fn diagnostics(&self) -> &[DiagnosticMessage] {
        &self.diagnostics
    }

    fn diagnostics_mut(&mut self) -> &mut [DiagnosticMessage] {
        &mut self.diagnostics
    }

    fn diagnostic_scope(&mut self) -> Option<OutputDiagnosticScope<'_>> {
        Some(OutputDiagnosticScope {
            input: &self.source_path,
            diagnostics: &mut self.diagnostics,
            source_context: &self.source_context,
        })
    }
}

impl OutputDiagnostics for super::pass2_renderer::PandocRequestPassTwoOutput {
    fn diagnostics(&self) -> &[DiagnosticMessage] {
        &self.outcome.diagnostics
    }

    fn diagnostics_mut(&mut self) -> &mut [DiagnosticMessage] {
        &mut self.outcome.diagnostics
    }

    fn diagnostic_scope(&mut self) -> Option<OutputDiagnosticScope<'_>> {
        Some(OutputDiagnosticScope {
            input: &self.source_path,
            diagnostics: &mut self.outcome.diagnostics,
            source_context: &self.outcome.source_context,
        })
    }
}

impl<O: OutputDiagnostics> ProjectRenderSummary<O> {
    /// Aggregate every reported error / warning across all five
    /// diagnostic sources into a single [`DiagnosticCounts`].
    ///
    /// Counting rules (bd-ooleh):
    /// - A Pass-1 or Pass-2 [`FileFailure`] with **no** structured
    ///   diagnostics contributes **one error** — its top-level `error`
    ///   string is the single problem. (This is also why pass-1
    ///   failures read as errors rather than warnings: they almost
    ///   always land here, keeping the summary in agreement with the
    ///   non-zero exit code.)
    /// - A failure **with** structured diagnostics contributes those
    ///   diagnostics counted by [`DiagnosticKind`].
    /// - [`Self::project_diagnostics`], the dry-run
    ///   [`Self::pass1_diagnostics`] and the per-page diagnostics of
    ///   every successful render in [`Self::outputs`] are counted by
    ///   kind.
    /// - `Info` / `Note` severities are ignored.
    pub fn diagnostic_counts(&self) -> DiagnosticCounts {
        let mut counts = DiagnosticCounts::default();

        for failure in self.pass1_failures.iter().chain(&self.pass2_failures) {
            if failure.diagnostics.is_empty() {
                counts.errors += 1;
            } else {
                counts.add_diagnostics(&failure.diagnostics);
            }
        }

        counts.add_diagnostics(&self.project_diagnostics);

        for file in &self.pass1_diagnostics {
            counts.add_diagnostics(&file.diagnostics);
        }

        for output in &self.outputs {
            counts.add_diagnostics(output.diagnostics());
        }

        counts
    }

    /// Promote every `Warning` diagnostic to `Error`, across all five
    /// diagnostic sources (strict mode, bd-yjs54ptg / GH #220).
    ///
    /// This is the single seam through which every structured
    /// diagnostic flows before anything is printed or counted, so a
    /// warning emitted anywhere in the pipeline — stages, transforms,
    /// Lua filters, project post-render — participates in strict mode
    /// with no per-call-site opt-in. `Info` / `Note` are left alone.
    ///
    /// The orchestrator itself stays policy-free: this method is only
    /// invoked by consumers that opt into strictness (the `--strict`
    /// CLI flag); it does not run during the render and cannot change
    /// what gets rendered.
    pub fn promote_warnings_to_errors(&mut self) {
        fn promote(diagnostics: &mut [DiagnosticMessage]) {
            for diagnostic in diagnostics {
                if diagnostic.kind == DiagnosticKind::Warning {
                    diagnostic.kind = DiagnosticKind::Error;
                }
            }
        }

        for failure in self
            .pass1_failures
            .iter_mut()
            .chain(&mut self.pass2_failures)
        {
            promote(&mut failure.diagnostics);
        }
        promote(&mut self.project_diagnostics);
        for file in &mut self.pass1_diagnostics {
            promote(&mut file.diagnostics);
        }
        for output in &mut self.outputs {
            promote(output.diagnostics_mut());
        }
    }
}

/// Two-pass project render driver (native only for Phase 1).
///
/// Wraps a [`ProjectContext`] and a [`ProjectType`] implementation,
/// runs Pass 1 over every file in `project.files`, builds a
/// [`ProjectIndex`], invokes `pre_render`, runs Pass 2, then
/// `post_render`.
///
/// Phase-1 restriction: **sequential**. A follow-up beads issue
/// tracks `rayon + pollster-per-worker` parallelism.
///
/// WASM note: the driver exists only on native targets — hub-client
/// orchestration is Phase 9 of the epic and will wire its own
/// VFS-aware entry points (`build_project_nav`, `render_page_in_project`).
/// What subset of the project to render.
///
/// - [`RenderMode::Full`] — render every page in the project.
///   This is what `quarto render` (no path arg) does and is the
///   default.
/// - [`RenderMode::Subset`] — render only the user-named pages
///   plus any always-render pages whose reverse dependencies
///   intersect them. Used by `quarto render foo.qmd`,
///   `quarto render foo/`, and `quarto render a.qmd b.qmd c.qmd`.
/// - [`RenderMode::ActivePage`] (Phase 9) — render exactly the
///   named page. No dependency-graph augmentation: the hub-client
///   live preview only ever has one page on screen, so always-
///   render-dependent siblings are out of scope (the user can't
///   see them). This is the default mode for the WASM
///   `render_page_in_project` entry point.
///
/// All modes still do a full Pass-1 over every project page —
/// the dependency graph builder needs every profile to derive
/// sidebar / body-link / nav-dependency edges correctly, and the
/// Phase 8 profile cache makes the warm-path Pass-1 cost
/// negligible. Mode B's optimization is in Pass-2: only the
/// augmented target set runs filters, engines, and rendering.
/// Mode `ActivePage` further restricts Pass-2 to a single file.
///
/// A later optimization may reduce Mode B's Pass-1 to a partial
/// walk (target → sibling closure), but doing so safely requires
/// resolving the sidebar-`auto:` chicken-and-egg (membership
/// resolution consults the index, which doesn't yet exist for
/// non-target pages). Filed as a Phase-8 follow-up.
#[derive(Debug, Clone, Default)]
pub enum RenderMode {
    #[default]
    Full,
    Subset(std::collections::HashSet<std::path::PathBuf>),
    ActivePage(std::path::PathBuf),
}

/// A file named on the command line of a book render, with the format it
/// resolved to and whether the book lists it as a chapter.
#[cfg(not(target_arch = "wasm32"))]
struct NamedFile {
    path: std::path::PathBuf,
    canonical: std::path::PathBuf,
    key: String,
    format: Format,
    membership: crate::project::book::BookMembership,
}

/// The last step of every project render, whichever dispatch it took
/// ([`ProjectPipeline::run`] and [`ProjectPipeline::run_with_book_support`]
/// both end here, exactly once per render):
///
/// 1. prepend the Quarto-version declaration warnings (Q-5-53..56,
///    bd-gw8fmaz3) — a property of the project's `_quarto.yml`, so it is
///    reported once per render rather than once per document, and on every
///    host (CLI render, dry run, hub, `q2 preview`);
/// 2. apply the `diagnostics:` policy to **every** diagnostic of the
///    render, by scope ([`ScopedPolicies`], bd-i72u0l3v / GH #1436): a
///    warning is silenced when the project, the document being rendered,
///    or the file its location points into turns its code off. Each
///    document's pipeline already applied the document's own policy to
///    what the pipeline collected; this pass is what reaches the rest —
///    warnings appended to a page's diagnostics after its pipeline
///    returned (Q-5-6), and project-scoped ones, which have no rendering
///    document and so answer to the project config only. It walks the
///    same five sources as
///    [`ProjectRenderSummary::promote_warnings_to_errors`]. Malformed
///    policy entries are not reported here — every document's metadata
///    merge already reports them (Q-5-27).
///
/// Runs before the CLI's `--strict` promotion, so a silenced warning stays
/// silent under `--strict`.
///
/// [`ScopedPolicies`]: crate::diagnostic_policy::ScopedPolicies
fn finish_project_diagnostics<O: OutputDiagnostics>(
    project: &ProjectContext,
    runtime: &dyn SystemRuntime,
    summary: &mut ProjectRenderSummary<O>,
) {
    let marker = super::version_marker::version_marker_diagnostics(&project.config);
    summary.project_diagnostics.splice(0..0, marker);

    let mut policies = crate::diagnostic_policy::ScopedPolicies::new(project, runtime);
    for output in &mut summary.outputs {
        if let Some(scope) = output.diagnostic_scope() {
            policies.apply(
                scope.diagnostics,
                Some(scope.input),
                Some(scope.source_context),
            );
        }
    }
    for failure in summary
        .pass1_failures
        .iter_mut()
        .chain(&mut summary.pass2_failures)
    {
        policies.apply(
            &mut failure.diagnostics,
            Some(&failure.input),
            failure.source_context.as_ref(),
        );
    }
    for file in &mut summary.pass1_diagnostics {
        policies.apply(
            &mut file.diagnostics,
            Some(&file.input),
            Some(&file.source_context),
        );
    }
    policies.apply(&mut summary.project_diagnostics, None, None);
}

/// What [`ProjectPipeline::run_head`] hands on to Pass 2 and the tail.
struct RunHeadState {
    initial_diagnostics: Vec<DiagnosticMessage>,
    index: Arc<ProjectIndex>,
    pass1_failures: Vec<FileFailure>,
}

/// The head either ran to `pre_render` or stopped the render early.
enum RunHead<O> {
    Stopped(ProjectRenderSummary<O>),
    Continue(RunHeadState),
}

/// What the whole-book pandoc request needs beyond the pipeline's own state.
pub(crate) struct BookRequestParams<'a> {
    pub prepare_options: crate::pandoc_request::PrepareOptions,
    pub captures_by_path: &'a std::collections::BTreeMap<String, Vec<u8>>,
    pub hooks: Option<&'a dyn crate::project::book::BookRenderHooks>,
}

/// Two-pass project render driver.
///
/// Generic over [`Pass2Renderer`] so the same orchestration logic
/// drives both native renders (writing HTML to disk via
/// [`RenderToFileRenderer`]) and the WASM hub-client live preview
/// (returning HTML in-memory via `RenderToHtmlRenderer`,
/// sub-phase 9.2). Pass-1 caching, the dependency-graph
/// `RenderMode::Subset` augmentation, and `pre_render`/`post_render`
/// dispatch are platform-agnostic — only the per-doc Pass-2 step
/// varies between back-ends.
pub struct ProjectPipeline<'a, R: Pass2Renderer> {
    project: &'a mut ProjectContext,
    project_type: Box<dyn ProjectType>,
    format: Format,
    format_str: String,
    /// The project's own format (FR11, F5a-D2), when it differs from the
    /// dispatch format in `format`: Pass 1, its cache key and the book-wide
    /// index always use it, because a book-wide index is a property of the
    /// book, not of the chapter being rendered. `None` means `format`.
    project_format: Option<Format>,
    runtime: Arc<dyn SystemRuntime>,
    /// Render mode. Default `Full`; CLI subset args (Mode B) set
    /// this via [`with_mode`](Self::with_mode) before `run()`.
    mode: RenderMode,
    /// Project-wide artifact accumulator (Phase 5).
    ///
    /// Project-scoped artifacts produced by per-doc Pass-2
    /// renders are drained from the per-doc `StageContext` and
    /// merged into this store by the orchestrator. After Pass 2
    /// completes, [`ProjectType::post_render`] flushes the
    /// accumulated artifacts to disk.
    ///
    /// The orchestrator is the **only** owner that mutates this
    /// store; per-doc workers never touch it. This is what makes
    /// the design ready for future rayon-per-worker parallelism
    /// without redesign — see
    /// `claude-notes/plans/2026-04-24-websites-phase-5.md`
    /// Decision 2.
    project_artifacts: crate::artifact::ArtifactStore,
    /// Per-page Pass-2 dispatch (Phase 9 sub-phase 9.0).
    ///
    /// Native callers wire [`RenderToFileRenderer`] via
    /// [`Self::new`]; the WASM hub-client (Phase 9 sub-phase 9.2)
    /// supplies its own implementation via
    /// [`Self::with_renderer`].
    renderer: R,
    /// Stop the render as soon as the first per-document error is
    /// seen (Pass-1 or Pass-2). Default `false` (best-effort:
    /// render everything, report all failures at the end).
    fail_fast: bool,
    /// Explicit Pass-2 worker-count override (`with_jobs`). `None`
    /// ⇒ use the `QUARTO_JOBS`/auto default via [`worker_count`].
    jobs: Option<usize>,
    /// Who this render is for (`project::drafts`). Default `Reading`;
    /// authoring views (hub-client, `q2 preview --static`) set
    /// `Authoring` via [`with_audience`](Self::with_audience), which
    /// makes every draft `visible`.
    audience: RenderAudience,
    /// Stop after Pass 1 and `pre_render`, report every diagnostic, and
    /// write nothing (`q2 render --dry-run`). See [`Self::with_dry_run`].
    dry_run: bool,
    /// Render exactly the pages [`RenderMode::Subset`] names, without
    /// their always-render dependents. See [`Self::with_exact_subset`].
    exact_subset: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl<'a> ProjectPipeline<'a, RenderToFileRenderer<'a>> {
    /// Build a pipeline that writes per-page output to disk via
    /// [`crate::render_to_file::render_document_to_file`].
    ///
    /// This is the constructor every native call site (`quarto
    /// render`, every integration test) uses. For non-disk
    /// renderers (e.g. the Phase-9 WASM in-memory renderer) call
    /// [`Self::with_renderer`] instead.
    pub fn new(
        project: &'a mut ProjectContext,
        project_type: Box<dyn ProjectType>,
        format: Format,
        format_str: impl Into<String>,
        options: &'a RenderToFileOptions,
        runtime: Arc<dyn SystemRuntime>,
    ) -> Self {
        Self::with_renderer(
            project,
            project_type,
            format,
            format_str,
            runtime,
            RenderToFileRenderer::new(options),
        )
        .with_audience(options.audience)
    }

    /// Set the CLI `--to` override (bd-l6itt34u minimal slice). When `Some`,
    /// it is merged as a top-priority `format: !prefer <to>` layer in every
    /// document's format resolution (an explicit `--to` wins for all docs).
    /// When `None`, each document's own front-matter `format:` — or a
    /// project-level `format:` — is honored, so a `format: revealjs` deck in
    /// an otherwise-HTML `type: default` project renders as a real deck.
    /// Defined on the concrete `RenderToFileRenderer` pipeline because only
    /// the disk renderer resolves per-document format; the WASM/preview
    /// renderers are unaffected.
    pub fn with_format_override(mut self, to: Option<String>) -> Self {
        self.renderer.format_override = to;
        self
    }

    /// Run the project render with book-aware orchestration.
    ///
    /// The native CLI entry points call this instead of [`Self::run`].
    /// For non-book projects it is exactly `run()`: the same
    /// [`run_inner`](Self::run_inner) body and the same unconditional
    /// `shutdown_all()` teardown (TS-engine Node subprocess reaping)
    /// afterward. For books it adds the format-support gate (Q-5-33,
    /// Q1's `projectFormatsOnly` + `isSupportedFormat`) before
    /// rendering; P2/P4/P5's book orchestration (single-file merge,
    /// multi-file HTML pass 3) slots into the same branch later.
    pub async fn run_with_book_support(
        &mut self,
    ) -> Result<ProjectRenderSummary<RenderToFileResult>> {
        // The requested scope comes from the target and the `book-scope`
        // layers (FR3, FR5); nothing else carries it.
        let request = crate::format_resolution::resolve_render_scope(
            self.project,
            &self.mode,
            self.runtime.as_ref(),
        );
        // `book-scope: chapter` with a whole book to render and no file named
        // (FR6): there is no chapter to choose.
        if let Some(error) = request.error() {
            return Err(QuartoError::Parse(crate::error::ParseError::new(
                vec![error.clone()],
                quarto_source_map::SourceContext::new(),
            )));
        }
        // What the user asked for (`--to`), before the book decision below
        // installs the project's format as the override.
        let requested_format = self.renderer.format_override.clone();
        let mut scope_diagnostics = self.decide_member_format(&request);
        // Whether the scope notices were already decided (by
        // `resolve_book_scope`, or by the several-files branch below).
        let mut notices_emitted = false;
        let is_book = self.project_type.kind() == ProjectKind::Book;

        // A Book project's named files, requested as chapters (F5a-D3b,
        // D3c): each file is resolved in its own format; named pages that are
        // not chapters join the render list as extras; several files either
        // collapse into the whole-book render (every chapter named, all in the
        // project's non-consolidating format) or each render on their own.
        let mut separate: Option<Vec<NamedFile>> = None;
        if is_book && request.value == crate::BookScope::Chapter {
            let named: Vec<std::path::PathBuf> = match &self.mode {
                RenderMode::Subset(set) => {
                    let mut files: Vec<_> = set.iter().cloned().collect();
                    files.sort();
                    files
                }
                RenderMode::ActivePage(page) => vec![page.clone()],
                RenderMode::Full => Vec::new(),
            };
            if !named.is_empty() {
                let entries = self.resolve_named_files(&request, &named)?;
                for entry in entries.iter().filter(|e| !e.membership.active_is_chapter) {
                    if let Ok(rel) = entry.path.strip_prefix(&self.project.dir)
                        && !self.project.extra_render_files.iter().any(|f| f == rel)
                    {
                        self.project.extra_render_files.push(rel.to_path_buf());
                    }
                }
                if named.len() > 1 {
                    notices_emitted = true;
                    scope_diagnostics.extend(self.named_files_notices(&request, &entries));
                    if self.named_files_collapse(&request, &entries, requested_format.as_deref())? {
                        self.mode = RenderMode::Full;
                        let project_format = crate::format_resolution::resolve_project_format(
                            self.project,
                            &request,
                            requested_format.as_deref(),
                            self.runtime.as_ref(),
                        );
                        self.renderer.format_override =
                            Some(project_format.key_or(&self.format_str).to_string());
                    } else {
                        separate = Some(entries);
                    }
                }
            }
        }
        let result = if self.dry_run {
            // The one whole-render check the dispatch below makes before
            // any Pass 1: a book's own format must have book support.
            match self.unsupported_book_format(&request, requested_format.as_deref()) {
                Some(error) if separate.is_none() && is_book => Err(error),
                _ => self.run_dry().await,
            }
        } else if let Some(entries) = separate {
            self.run_book_named_separately(entries).await
        } else if is_book {
            // Books render only to formats with book support. Unknown
            // (extension) format identifiers fall through — they may
            // be html-based; gating known identifiers is the general
            // rule the pptx diagnostic is one instance of. The gate
            // judges the whole-book format, so it applies only when the
            // requested scope is the book (a chapter may render to any
            // format: FR11).
            // Scope is explicit (P3-D1): the whole book, or the page named on
            // the command line as a standalone document. Only formats that
            // consolidate a book into one file (typst, epub, docx) have a
            // whole-book output; `None` behaves as `Book` there. An html
            // Subset render (`q2 render ch1.qmd`) stays on the ordinary
            // per-document path (pinned by book_project_type::
            // single_chapter_subset_render_keeps_one_file_render_set).
            let full_render = matches!(self.mode, RenderMode::Full);
            if let Some(error) = self.unsupported_book_format(&request, requested_format.as_deref())
            {
                Err(error)
            } else if crate::project::book::format_consolidates_book(&self.format) {
                self.run_book_scoped(&request, &mut notices_emitted).await
            } else if full_render && self.format.identifier == FormatIdentifier::Html {
                // book-projects P5: multi-file pass 3 (pause at Navigation
                // / aggregate the crossref registry / resume from
                // Finalization) — replaces P4's fall-through to
                // `run_inner()`.
                self.run_book_multi_file_html().await
            } else {
                self.run_inner().await
            }
        } else {
            self.run_inner().await
        };
        let mut result = result;
        // The scope notices for a dispatch that did not go through
        // `resolve_book_scope` (a format with no whole-book output, html
        // included): `scope_notices` is the one place that builds them.
        if !notices_emitted
            && !crate::project::book::format_consolidates_book(&self.format)
            && let Ok(summary) = &mut result
        {
            let notices = self.tail_scope_notices(&request);
            summary.project_diagnostics.extend(notices);
        }
        if let Ok(summary) = &mut result {
            summary.project_diagnostics.extend(scope_diagnostics);
            finish_project_diagnostics(self.project, self.runtime.as_ref(), summary);
        }
        if let Err(e) = self.project.registry.shutdown_all() {
            tracing::warn!("engine registry shutdown_all failed at end of project render: {e}");
        }
        result
    }

    /// The `Q-5-33` error when the requested scope is the whole book and the
    /// book's own format has no book support, else `None`. Only meaningful
    /// for a Book project. Unknown (extension) format identifiers pass —
    /// they may be html-based.
    fn unsupported_book_format(
        &self,
        request: &crate::format_resolution::ScopeRequest,
        requested_format: Option<&str>,
    ) -> Option<QuartoError> {
        let unsupported = request.value == crate::BookScope::Book
            && FormatIdentifier::try_from(self.format_str.as_str())
                .is_ok_and(|id| !crate::project::book::is_supported_format(&id));
        if !unsupported {
            return None;
        }
        let from_request = crate::format_resolution::resolve_project_format(
            self.project,
            request,
            requested_format,
            self.runtime.as_ref(),
        )
        .requested;
        Some(self.unsupported_book_format_error(from_request))
    }

    /// `Q-5-33`: the book's own format has no book support. Names where the
    /// format came from.
    fn unsupported_book_format_error(&self, from_request: bool) -> QuartoError {
        let format = &self.format_str;
        let (problem, hint): (String, &str) = if from_request {
            (
                format!(
                    "The requested `{format}` format has no book support. Book projects \
                     render only to `html`, `typst`, `epub`, `docx`, `latex`, and `pdf`."
                ),
                "Render to a supported format (`q2 render --to html`), or name a chapter \
                 to render it on its own.",
            )
        } else {
            (
                format!(
                    "This book project's `format:` is `{format}`, which has no book \
                     support. Book projects render only to `html`, `typst`, `epub`, `docx`, `latex`, and `pdf`."
                ),
                "Change the project's `format:` key, render to a supported format \
                 (`q2 render --to html`), or name a chapter to render it on its own.",
            )
        };
        crate::project::book::render_item::book_diagnostic(
            "Q-5-33",
            format!("Book projects cannot render to `{format}`"),
            problem,
            hint,
        )
    }

    /// Resolve each named file's own format and book membership (F5a-D3b).
    fn resolve_named_files(
        &self,
        request: &crate::format_resolution::ScopeRequest,
        named: &[std::path::PathBuf],
    ) -> Result<Vec<NamedFile>> {
        let requested = self.requested_format_for_documents();
        let mut entries = Vec::with_capacity(named.len());
        for path in named {
            let canonical = self
                .runtime
                .canonicalize(path)
                .unwrap_or_else(|_| path.clone());
            let membership = crate::project::book::book_membership(
                self.project,
                &canonical,
                self.runtime.as_ref(),
            )?;
            let resolution = crate::format_resolution::resolve_document_format(
                self.project,
                path,
                None,
                request,
                requested.as_deref(),
                self.runtime.as_ref(),
            );
            let format = Format::resolve(&resolution.key, &crate::early::EarlySettings::default())
                .map_err(|e| QuartoError::other(format!("format `{}`: {e}", resolution.key)))?;
            entries.push(NamedFile {
                path: path.clone(),
                canonical,
                key: resolution.key,
                format,
                membership,
            });
        }
        Ok(entries)
    }

    /// The `--to` the user gave (the renderer's override before the book
    /// decision rewrote it), for the per-document resolver.
    fn requested_format_for_documents(&self) -> Option<String> {
        self.renderer.format_override.clone()
    }

    /// `scope_notices` for each named file, once each, for the dispatches the
    /// several-files branch handles itself.
    fn named_files_notices(
        &self,
        request: &crate::format_resolution::ScopeRequest,
        entries: &[NamedFile],
    ) -> Vec<DiagnosticMessage> {
        entries
            .iter()
            .flat_map(|e| {
                crate::project::book::scope_notices(
                    request,
                    Some(&e.membership),
                    &e.format,
                    Some(&e.canonical),
                    &self.project.dir,
                )
            })
            .collect()
    }

    /// Whether naming these files is the whole-book render (F5a-D3b step 2):
    /// every chapter named, every named file in the project's format, and that
    /// format html (the one book format with a whole-book pass that does not
    /// consolidate). Anything else renders each file on its own.
    fn named_files_collapse(
        &self,
        request: &crate::format_resolution::ScopeRequest,
        entries: &[NamedFile],
        requested_format: Option<&str>,
    ) -> Result<bool> {
        let project_format = crate::format_resolution::resolve_project_format(
            self.project,
            request,
            requested_format,
            self.runtime.as_ref(),
        );
        if project_format.key != "html" {
            return Ok(false);
        }
        if entries.iter().any(|e| e.key != project_format.key) {
            return Ok(false);
        }
        let paths: Vec<std::path::PathBuf> = entries.iter().map(|e| e.canonical.clone()).collect();
        crate::project::book::names_every_chapter(self.project, &paths, self.runtime.as_ref())
    }

    /// Several named files, each rendered on its own (F5a-D3b, D3d): the head
    /// (Pass 1, `pre_render`) and the tail (resources, manifest,
    /// `post_resources`) run once; Pass 2 runs once per partition, the files
    /// whose format consolidates a book (each alone, in its own format) and
    /// then all the others together, each in its own format.
    async fn run_book_named_separately(
        &mut self,
        entries: Vec<NamedFile>,
    ) -> Result<ProjectRenderSummary<RenderToFileResult>> {
        let head = match self.run_head().await? {
            RunHead::Stopped(summary) => return Ok(summary),
            RunHead::Continue(head) => head,
        };
        let skip: std::collections::HashSet<std::path::PathBuf> = head
            .pass1_failures
            .iter()
            .map(|f| f.input.clone())
            .collect();
        let (consolidating, rest): (Vec<&NamedFile>, Vec<&NamedFile>) = entries
            .iter()
            .partition(|e| crate::project::book::format_consolidates_book(&e.format));

        let saved_format = self.format.clone();
        let saved_format_str = self.format_str.clone();
        let saved_override = self.renderer.format_override.clone();
        let saved_metadata = self.project.config.metadata.clone();
        let mut outputs: Vec<RenderToFileResult> = Vec::new();
        let mut failures: Vec<FileFailure> = Vec::new();

        let mut selected_sources: std::collections::HashSet<_> = consolidating
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        for entry in &consolidating {
            if self.fail_fast && !failures.is_empty() {
                break;
            }
            // The page skips the book merge: typst gets the book's title
            // for this page only.
            if entry.format.identifier == FormatIdentifier::Typst {
                crate::project::book::chapter::seed_book_title_metadata(self.project);
            }
            self.format = entry.format.clone();
            self.format_str = entry.format.identifier.to_string();
            self.renderer.format_override = Some(entry.format.target_format.clone());
            let set = std::collections::HashSet::from([entry.path.clone()]);
            let (o, f) = self.pass_two(head.index.clone(), &skip, Some(&set)).await;
            outputs.extend(o);
            failures.extend(f);
            self.project.config.metadata = saved_metadata.clone();
        }
        self.format = saved_format;
        self.format_str = saved_format_str;
        self.renderer.format_override = saved_override;

        if !rest.is_empty() && !(self.fail_fast && !failures.is_empty()) {
            let set: std::collections::HashSet<std::path::PathBuf> =
                rest.iter().map(|e| e.path.clone()).collect();
            let saved_mode = std::mem::replace(&mut self.mode, RenderMode::Subset(set));
            let augmented = self.compute_augmented_render_set(&head.index);
            self.mode = saved_mode;
            let (o, f) = self
                .pass_two(head.index.clone(), &skip, augmented.as_ref())
                .await;
            selected_sources.extend(augmented.into_iter().flatten());
            outputs.extend(o);
            failures.extend(f);
        }

        // `ProjectRenderSummary` lists outputs in `project.files` order; Pass 2
        // keeps that order only within one partition.
        let position = |p: &std::path::Path| {
            self.project
                .files
                .iter()
                .position(|d| d.input == p)
                .unwrap_or(usize::MAX)
        };
        outputs.sort_by_key(|o| position(&o.input_path));
        let run_post_render = rest.iter().any(|e| e.format.identifier.is_html_based());
        self.run_tail(
            head,
            outputs,
            failures,
            run_post_render,
            Some(&selected_sources),
        )
        .await
    }

    /// Decide once, for the whole render, the format every member of a book
    /// renders in (epic FR4, F3a-D2), and return the scope request's notices.
    ///
    /// The requested scope comes from the render's target and the
    /// `book-scope` layers ([`crate::format_resolution::resolve_render_scope`]).
    /// For a **Book** project whose requested scope is `Book`, only the
    /// project's formats select, so the project format (the project's keys
    /// plus a `--to` or runtime scalar `format`) is installed as the
    /// renderer's `format_override`: every per-document render, Pass 3
    /// included, then uses it, even when a chapter's front matter says
    /// otherwise. For any other project, and for a chapter render, nothing is
    /// forced: each document resolves its own format, so a website's
    /// `format: revealjs` page stays a deck and a named chapter renders in
    /// its own format. `render_document_to_file` never learns the target.
    ///
    /// The FR6 error (`book-scope: chapter` with nothing to render) is not
    /// raised here; the CLI's interim check owns it until the dispatch moves
    /// onto the request (F3b), so only the non-error notices are returned.
    fn decide_member_format(
        &mut self,
        request: &crate::format_resolution::ScopeRequest,
    ) -> Vec<DiagnosticMessage> {
        if self.project_type.kind() == ProjectKind::Book && request.value == crate::BookScope::Book
        {
            let project_format = crate::format_resolution::resolve_project_format(
                self.project,
                request,
                self.renderer.format_override.as_deref(),
                self.runtime.as_ref(),
            );
            let key = project_format.key_or(&self.format_str).to_string();
            self.renderer.format_override = Some(key);
        }
        request
            .diagnostics
            .iter()
            .filter(|d| d.kind != quarto_error_reporting::DiagnosticKind::Error)
            .cloned()
            .collect()
    }

    /// [`crate::project::book::scope_notices`] for each file this render
    /// names (one notice at most per file), or once with no file for a
    /// whole-project render. Empty for a project that is not a book.
    fn tail_scope_notices(
        &self,
        request: &crate::format_resolution::ScopeRequest,
    ) -> Vec<DiagnosticMessage> {
        if self.project_type.kind() != ProjectKind::Book {
            return Vec::new();
        }
        let named: Vec<Option<std::path::PathBuf>> = match &self.mode {
            RenderMode::Full => vec![None],
            RenderMode::ActivePage(page) => vec![Some(page.clone())],
            RenderMode::Subset(set) => {
                let mut files: Vec<std::path::PathBuf> = set.iter().cloned().collect();
                files.sort();
                files.into_iter().map(Some).collect()
            }
        };
        let mut notices = Vec::new();
        for file in named {
            // A whole-project render has no file: membership only has to
            // exist, and no file is tested against it.
            let probe = file.clone().unwrap_or_else(|| self.project.dir.clone());
            let Ok(membership) =
                crate::project::book::book_membership(self.project, &probe, self.runtime.as_ref())
            else {
                // The pipeline reports a broken chapter list itself.
                continue;
            };
            notices.extend(crate::project::book::scope_notices(
                request,
                Some(&membership),
                &self.format,
                file.as_deref(),
                &self.project.dir,
            ));
        }
        notices
    }

    /// A book rendered to a format that consolidates it (typst, epub, docx):
    /// resolve the explicit scope against the one page named, if any, then
    /// either merge the whole book or render that page alone through
    /// [`crate::project::book::render_chapter_alone`]'s mechanism. A render
    /// naming no page, or several, covers the whole book.
    async fn run_book_scoped(
        &mut self,
        request: &crate::format_resolution::ScopeRequest,
        notices_emitted: &mut bool,
    ) -> Result<ProjectRenderSummary<RenderToFileResult>> {
        let active = match &self.mode {
            RenderMode::Subset(set) if set.len() == 1 => set.iter().next().cloned(),
            RenderMode::ActivePage(page) => Some(page.clone()),
            _ => None,
        };
        let Some(active) = active else {
            return self.run_book_single_file_merge().await;
        };
        let active = self
            .runtime
            .canonicalize(&active)
            .unwrap_or_else(|_| active.clone());
        let resolution = crate::project::book::resolve_book_scope(
            self.project,
            &active,
            request,
            &self.format,
            self.runtime.as_ref(),
        )?;
        *notices_emitted = true;
        if resolution.scope == crate::project::book::ResolvedBookScope::Book {
            return self.run_book_single_file_merge().await;
        }
        let mut summary = crate::project::book::chapter::render_chapter_alone_summary(
            self.project,
            &active,
            &self.format,
            self.pass1_format(),
            self.renderer.options,
            self.runtime.clone(),
        )
        .await?;
        summary
            .project_diagnostics
            .splice(0..0, resolution.diagnostics);
        Ok(summary)
    }

    /// The preview server's whole-book download (epic E3, P10-D4): Pass 1,
    /// `pre_render` and the single-file merge, as
    /// [`Self::run_book_single_file_merge`] runs them, but with no tail. The
    /// caller hands in a `ProjectContext` whose `output_dir` is the request
    /// directory (so the resolver, the resource flush and the output all land
    /// there) and gets the one output file back. No resource copy, no render
    /// manifest, no `post_resources`: the user's `_book/`,
    /// `render-manifest.json` and `llms-manifest.json` are never touched.
    /// (`.quarto/` is not untouched: Pass 1 writes `cache/profiles/*` and the
    /// crossref filter writes `crossref-index.json`.) Pre- and post-render
    /// scripts are CLI-only and do not run. `pass1_failures` are ignored, as
    /// native does without `--fail-fast`.
    pub(crate) async fn run_book_download(
        &mut self,
        extras: crate::project::book::single_file_render::BookFileExtras<'_>,
    ) -> Result<crate::project::book::single_file_render::BookFileOutcome> {
        let (profiles, _pass1_failures) = self.pass_one().await;
        let index = Arc::new(self.build_index(profiles));
        self.project_type
            .pre_render(self.project, &index, self.runtime.as_ref())
            .await
            .map_err(|e| match e {
                QuartoError::Parse(_) => e,
                other => QuartoError::other(format!("pre_render failed: {other}")),
            })?;
        let book_items = self.project.book_render_items.clone().unwrap_or_default();
        crate::project::book::single_file_render::render_book_single_file_with(
            self.project,
            &book_items,
            &self.format,
            self.runtime.clone(),
            None,
            self.renderer.options,
            extras,
        )
        .await
    }

    /// book-projects P2: the single-file-merge dispatch
    /// (`run_with_book_support`'s Typst/EPUB/docx branch).
    ///
    /// Pass 1 and `pre_render()` still run exactly as [`Self::run_inner`]
    /// runs them (plan Decision 2, corrected after reading `run_inner`
    /// directly: `pre_render` is where `project.book_render_items` and the
    /// book-wide format defaults get computed, and skipping it would leave
    /// every chapter's metadata merge unprepared) — only the per-document
    /// Pass-2 dispatch is replaced, by
    /// [`crate::project::book::single_file_render::render_book_single_file`]'s
    /// per-chapter partial-render + merge loop, which produces exactly one
    /// output instead of one per chapter.
    ///
    /// The resource-copy + manifest + `post_resources` tail mirrors
    /// `run_inner`'s own (format-independent) block so a book's
    /// `resources:` declarations and `.quarto/render-manifest.json` still
    /// land correctly; `post_render` is correctly *not* called here —
    /// `run_inner` itself gates it on `is_html_based()`, `false` for
    /// Typst/Epub.
    async fn run_book_single_file_merge(
        &mut self,
    ) -> Result<ProjectRenderSummary<RenderToFileResult>> {
        let (profiles, pass1_failures) = self.pass_one().await;
        if self.fail_fast && !pass1_failures.is_empty() {
            return Ok(ProjectRenderSummary {
                outputs: Vec::new(),
                pass1_failures,
                pass2_failures: Vec::new(),
                project_diagnostics: Vec::new(),
                stopped_early: true,
                pass1_diagnostics: Vec::new(),
                dry_run: None,
            });
        }
        let index = Arc::new(self.build_index(profiles));
        self.project_type
            .pre_render(self.project, &index, self.runtime.as_ref())
            .await
            .map_err(|e| QuartoError::other(format!("pre_render failed: {e}")))?;

        let book_items = self.project.book_render_items.clone().unwrap_or_default();
        self.project.copy_ledger = Some(Arc::default());
        let render_result = crate::project::book::single_file_render::render_book_single_file(
            self.project,
            &book_items,
            &self.format,
            self.runtime.clone(),
            Some(&mut self.project_artifacts),
            self.renderer.options,
        )
        .await;
        self.project.copy_ledger = None;

        let (outputs, pass2_failures) = match render_result {
            Ok(r) => (vec![r], Vec::new()),
            Err(e) => (
                Vec::new(),
                vec![file_failure_from_error(self.project.dir.clone(), e)],
            ),
        };

        let output_paths: Vec<std::path::PathBuf> =
            outputs.iter().map(|r| r.output_path.clone()).collect();
        let mut project_diagnostics: Vec<DiagnosticMessage> = Vec::new();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut resource_diagnostics = Vec::new();
            let mut resolved = crate::project_resources::collect_static_resources_with_diagnostics(
                self.project,
                &index,
                self.runtime.as_ref(),
                &mut resource_diagnostics,
            )
            .map_err(QuartoError::Parse)?;
            project_diagnostics.extend(resource_diagnostics);
            for output in &outputs {
                if !output.resource_report.is_empty() {
                    let resolved_report = crate::project_resources::resolve_reported_resources(
                        &self.project.dir,
                        &output.resource_report,
                        self.runtime.as_ref(),
                    )
                    .map_err(|e| QuartoError::other(e.to_string()))?;
                    resolved.extend(resolved_report);
                }
            }
            crate::project_resources::copy_resources_to_output_dir(
                &resolved,
                &self.project.output_dir,
                self.runtime.as_ref(),
            )?;

            let rendered_files: Vec<String> = output_paths
                .iter()
                .map(|p| {
                    p.strip_prefix(&self.project.output_dir)
                        .unwrap_or(p)
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect();
            let manifest = crate::project_resources::RenderManifest::new(
                &self.project.dir,
                rendered_files,
                &resolved,
            );
            crate::project_resources::write_render_manifest(
                &self.project.dir,
                &manifest,
                self.runtime.as_ref(),
            )?;

            self.project_type
                .post_resources(
                    self.project,
                    &index,
                    &self.project_artifacts,
                    self.runtime.as_ref(),
                    &mut project_diagnostics,
                )
                .await
                .map_err(|e| match e {
                    QuartoError::Parse(_) => e,
                    other => QuartoError::other(format!("post_resources failed: {other}")),
                })?;
        }

        project_diagnostics.extend(self.drain_registry_diagnostics());

        Ok(ProjectRenderSummary {
            outputs,
            pass1_failures,
            pass2_failures,
            project_diagnostics,
            stopped_early: false,
            pass1_diagnostics: Vec::new(),
            dry_run: None,
        })
    }

    /// book-projects P5: the multi-file-HTML dispatch
    /// (`run_with_book_support`'s Html branch, replacing P4's
    /// fall-through to [`Self::run_inner`]).
    ///
    /// Pass 1 and `pre_render()` run exactly as `run_inner` runs them;
    /// only the per-document Pass-2 dispatch is replaced, by
    /// [`crate::project::book::multi_file_html::render_book_multi_file_html`]'s
    /// pause / aggregate / resume loop. Unlike the P2 merge, this branch
    /// DOES call `post_render` (gated on `is_html_based()`, always true
    /// here — sitemap, robots.txt, alias redirects, feeds: the book type
    /// delegates to the website implementation) and runs the same
    /// format-independent resource / manifest / `post_resources` tail.
    async fn run_book_multi_file_html(
        &mut self,
    ) -> Result<ProjectRenderSummary<RenderToFileResult>> {
        let (profiles, pass1_failures) = self.pass_one().await;
        if self.fail_fast && !pass1_failures.is_empty() {
            let mut project_diagnostics = Vec::new();
            project_diagnostics.extend(self.drain_registry_diagnostics());
            return Ok(ProjectRenderSummary {
                outputs: Vec::new(),
                pass1_failures,
                pass2_failures: Vec::new(),
                project_diagnostics,
                stopped_early: true,
                pass1_diagnostics: Vec::new(),
                dry_run: None,
            });
        }
        let index = Arc::new(self.build_index(profiles));
        self.project_type
            .pre_render(self.project, &index, self.runtime.as_ref())
            .await
            .map_err(|e| QuartoError::other(format!("pre_render failed: {e}")))?;

        let book_items = self.project.book_render_items.clone().unwrap_or_default();
        let format_override = self.renderer.format_override();
        let options = self.renderer.options;
        self.project.copy_ledger = Some(Arc::default());
        let render_result = crate::project::book::multi_file_html::render_book_multi_file_html(
            self.project,
            &book_items,
            &self.format_str,
            index.clone(),
            self.runtime.clone(),
            Some(&mut self.project_artifacts),
            options,
            format_override,
            self.fail_fast,
        )
        .await;
        self.project.copy_ledger = None;

        let (outputs, pass2_failures, mut project_diagnostics) = match render_result {
            Ok((outputs, failures, aggregate_diagnostics)) => {
                (outputs, failures, aggregate_diagnostics)
            }
            Err(e) => (
                Vec::new(),
                vec![file_failure_from_error(self.project.dir.clone(), e)],
                Vec::new(),
            ),
        };

        let output_paths: Vec<std::path::PathBuf> =
            outputs.iter().map(|r| r.output_path.clone()).collect();
        let lib_dir = self.project_type.lib_dir();
        let resolver = self.renderer.build_project_resolver(self.project, &lib_dir);

        // The `post_render` hook sequence assumes HTML outputs exist;
        // every book-HTML output does (see `run_inner`'s gate — mirrored
        // here so book pages get sitemap/robots/redirects/feeds).
        if self.format.identifier.is_html_based() {
            self.project_type
                .post_render(
                    self.project,
                    &index,
                    &PostRenderOutputs {
                        paths: &output_paths,
                        selected_sources: None,
                    },
                    &self.project_artifacts,
                    &resolver,
                    self.runtime.as_ref(),
                    &mut project_diagnostics,
                )
                .await
                .map_err(|e| match e {
                    QuartoError::Parse(_) => e,
                    other => QuartoError::other(format!("post_render failed: {other}")),
                })?;
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut resource_diagnostics = Vec::new();
            let mut resolved = crate::project_resources::collect_static_resources_with_diagnostics(
                self.project,
                &index,
                self.runtime.as_ref(),
                &mut resource_diagnostics,
            )
            .map_err(QuartoError::Parse)?;
            project_diagnostics.extend(resource_diagnostics);
            for output in &outputs {
                if !output.resource_report.is_empty() {
                    let resolved_report = crate::project_resources::resolve_reported_resources(
                        &self.project.dir,
                        &output.resource_report,
                        self.runtime.as_ref(),
                    )
                    .map_err(|e| QuartoError::other(e.to_string()))?;
                    resolved.extend(resolved_report);
                }
            }
            crate::project_resources::copy_resources_to_output_dir(
                &resolved,
                &self.project.output_dir,
                self.runtime.as_ref(),
            )?;

            let rendered_files: Vec<String> = output_paths
                .iter()
                .map(|p| {
                    p.strip_prefix(&self.project.output_dir)
                        .unwrap_or(p)
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect();
            let manifest = crate::project_resources::RenderManifest::new(
                &self.project.dir,
                rendered_files,
                &resolved,
            );
            crate::project_resources::write_render_manifest(
                &self.project.dir,
                &manifest,
                self.runtime.as_ref(),
            )?;

            self.project_type
                .post_resources(
                    self.project,
                    &index,
                    &self.project_artifacts,
                    self.runtime.as_ref(),
                    &mut project_diagnostics,
                )
                .await
                .map_err(|e| match e {
                    QuartoError::Parse(_) => e,
                    other => QuartoError::other(format!("post_resources failed: {other}")),
                })?;
        }

        project_diagnostics.extend(self.drain_registry_diagnostics());

        let stopped_early = self.fail_fast && !pass2_failures.is_empty();
        Ok(ProjectRenderSummary {
            outputs,
            pass1_failures,
            pass2_failures,
            project_diagnostics,
            stopped_early,
            pass1_diagnostics: Vec::new(),
            dry_run: None,
        })
    }
}

impl<'a, R: Pass2Renderer> ProjectPipeline<'a, R> {
    /// Build a pipeline with an explicit Pass-2 renderer.
    ///
    /// Used by Phase 9 to wire the WASM in-memory renderer; native
    /// callers use [`Self::new`] which constructs a
    /// [`RenderToFileRenderer`] for them.
    pub fn with_renderer(
        project: &'a mut ProjectContext,
        project_type: Box<dyn ProjectType>,
        format: Format,
        format_str: impl Into<String>,
        runtime: Arc<dyn SystemRuntime>,
        renderer: R,
    ) -> Self {
        Self {
            project,
            project_type,
            format,
            format_str: format_str.into(),
            project_format: None,
            runtime,
            mode: RenderMode::Full,
            project_artifacts: crate::artifact::ArtifactStore::new(),
            renderer,
            fail_fast: false,
            dry_run: false,
            jobs: None,
            audience: RenderAudience::default(),
            exact_subset: false,
        }
    }

    /// Name the project's own format when it differs from the dispatch format
    /// passed to the constructor (a chapter rendered in its own format): Pass 1
    /// and its cache key use it (FR11).
    pub fn with_project_format(mut self, project_format: Format) -> Self {
        self.project_format = Some(project_format);
        self
    }

    /// The format Pass 1 runs under: the project's.
    fn pass1_format(&self) -> &Format {
        self.project_format.as_ref().unwrap_or(&self.format)
    }

    /// Set the render mode. Default is [`RenderMode::Full`]; CLI
    /// subset args set this to [`RenderMode::Subset`] before
    /// calling [`run`](Self::run).
    pub fn with_mode(mut self, mode: RenderMode) -> Self {
        self.mode = mode;
        self
    }

    /// Stop the render as soon as the first per-document error is seen
    /// (Pass-1 or Pass-2), instead of best-effort rendering everything.
    pub fn with_fail_fast(mut self, fail_fast: bool) -> Self {
        self.fail_fast = fail_fast;
        self
    }

    /// Dry run (`q2 render --dry-run`, bd-render-dry-run-dyiq7d08): run
    /// the render only through Pass 1 and the project type's
    /// `pre_render` hook, then return a summary carrying every diagnostic
    /// found so far and a [`DryRunReport`].
    ///
    /// Nothing executes and nothing is written: no engine runs (Pass 1
    /// only *converts* non-`.qmd` sources), no Pass 2, no resource copy or
    /// manifest, and the Pass-1 profile cache is neither read nor saved —
    /// every file is parsed live, so its warnings are reported even when
    /// a cached profile exists. Problems only Pass 2 finds (engine,
    /// filter, template and cross-reference errors) are not reported.
    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Pin the Pass-2 worker count, overriding the `QUARTO_JOBS`/auto
    /// default. `1` forces serial. Primarily for tests that need
    /// deterministic parallelism without mutating process-global env
    /// (which is `unsafe` in edition 2024 and racy across tests).
    pub fn with_jobs(mut self, jobs: usize) -> Self {
        self.jobs = Some(jobs);
        self
    }

    /// Leave the website search build to the caller: the render returns
    /// once pages are servable, and `slot` holds the job that builds and
    /// writes the index (`None` in it when there is nothing to build).
    /// See [`ProjectType::defer_search`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_deferred_search(mut self, slot: super::search::DeferredSearch) -> Self {
        self.project_type.defer_search(slot);
        self
    }

    /// Under [`RenderMode::Subset`], render exactly the named pages and
    /// leave their always-render dependents (a listing that includes the
    /// page, say) as they are on disk.
    ///
    /// That leaves the output directory inconsistent, so it is only for
    /// a caller that renders the whole project right afterwards: the
    /// static preview's first render, which exists to put one page in
    /// front of the reader (bd-static-first-page-rgtdljr8).
    ///
    /// The same caller gets the search index from that second render:
    /// this one neither plans nor builds it
    /// ([`ProjectType::leave_search_out`]).
    pub fn with_exact_subset(mut self) -> Self {
        self.exact_subset = true;
        #[cfg(not(target_arch = "wasm32"))]
        self.project_type.leave_search_out();
        self
    }

    /// Set who this render is for. See [`RenderAudience`].
    pub fn with_audience(mut self, audience: RenderAudience) -> Self {
        self.audience = audience;
        self
    }

    /// Build the Pass-2 [`ProjectIndex`] with this render's draft view.
    fn build_index(&self, profiles: Vec<crate::document_profile::DocumentProfile>) -> ProjectIndex {
        ProjectIndex::new(profiles).with_draft_view(DraftView::new(
            self.audience,
            self.project.project_kind() == ProjectKind::Website,
        ))
    }

    /// Read-only view of the project-wide artifact accumulator
    /// (Phase 5). Useful for tests and for `post_render`
    /// implementations that take `&self` on the trait.
    pub fn project_artifacts(&self) -> &crate::artifact::ArtifactStore {
        &self.project_artifacts
    }

    /// Run Pass 1 → `pre_render` → Pass 2 → `post_render`.
    ///
    /// Cross-platform since Phase 9 sub-phase 9.2: every step
    /// dispatches through the [`Pass2Renderer`] (for per-doc
    /// rendering, output-path extraction, and project-resolver
    /// construction) and the [`ProjectType`] trait (for the
    /// pre/post hooks). Native and WASM share the same body — only
    /// the renderer and project-type implementations differ.
    pub async fn run(&mut self) -> Result<ProjectRenderSummary<R::Output>> {
        // Wrap the render body so the orchestrator-driven engine shutdown fires
        // on *every* exit path — success, the fail-fast early return, or a
        // `?`-propagated hook/resource error — before `ProjectContext` (and its
        // `registry`) drops. This is the caller Plan 1a-host deferred to: q2 uses
        // explicit `registry.shutdown_all()` (not Drop) to reap TS-engine Node
        // subprocesses at end-of-render. Best-effort: log at WARN and continue;
        // the host's own Drop is the backstop if this errs.
        let mut result = if self.dry_run {
            self.run_dry().await
        } else {
            self.run_inner().await
        };
        if let Ok(summary) = &mut result {
            finish_project_diagnostics(self.project, self.runtime.as_ref(), summary);
        }
        if let Err(e) = self.project.registry.shutdown_all() {
            tracing::warn!("engine registry shutdown_all failed at end of project render: {e}");
        }
        result
    }

    /// Take everything the engine registry has accumulated this render and
    /// hand it to the project-grain diagnostic sink (bd-exhbc6h8).
    ///
    /// **Called at END of render, never at registry-build time.** The vec is
    /// written from two eras: `build_engine_registry` pushes `Q-16-10` while
    /// constructing the registry, but `TsEngine` pushes into the *same*
    /// `Arc<Mutex<…>>` during Pass 1 and Pass 2 — `Q-16-12` load failures and
    /// the intermediate-files warning. Draining early would silently lose the
    /// second group, which is most of the point.
    ///
    /// `drain(..)` rather than `clone()`: the registry can outlive one render
    /// (`q2 preview` reuses a `ProjectContext`), and a re-render must not
    /// reprint diagnostics already reported.
    fn drain_registry_diagnostics(&self) -> Vec<DiagnosticMessage> {
        self.project
            .registry
            .diagnostics
            .lock()
            .unwrap()
            .drain(..)
            .collect()
    }

    /// [`Self::run`] without the engine shutdown, for a caller that shuts the
    /// registry down once itself (the orchestrator's chapter-alone render).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) async fn run_without_shutdown(&mut self) -> Result<ProjectRenderSummary<R::Output>> {
        self.run_inner().await
    }

    async fn run_inner(&mut self) -> Result<ProjectRenderSummary<R::Output>> {
        let head = match self.run_head().await? {
            RunHead::Stopped(summary) => return Ok(summary),
            RunHead::Continue(head) => head,
        };
        // Phase 8.2: in Mode B, build the dependency graph from
        // the freshly-loaded profiles, augment the user-named
        // targets with always-render dependents, and tell pass_two
        // to render only that set. Mode A renders every page; the
        // augmented set is `None`.
        let augmented_render_set = self.compute_augmented_render_set(&head.index);

        // Skip Pass-2 on files that failed Pass 1 — Pass 2 does
        // strictly more work, so it can only produce duplicate errors.
        let skip: std::collections::HashSet<std::path::PathBuf> = head
            .pass1_failures
            .iter()
            .map(|f| f.input.clone())
            .collect();
        let (outputs, pass2_failures) = self
            .pass_two(head.index.clone(), &skip, augmented_render_set.as_ref())
            .await;
        let run_post_render = self.format.identifier.is_html_based();
        self.run_tail(
            head,
            outputs,
            pass2_failures,
            run_post_render,
            augmented_render_set.as_ref(),
        )
        .await
    }

    /// The project-level diagnostics a render reports once, before Pass 1:
    /// an empty render set, unmatched `project.render` patterns, nested
    /// projects and missing project `css:` files. Shared by
    /// [`Self::run_head`] and the dry run.
    fn initial_diagnostics(&self) -> Vec<DiagnosticMessage> {
        let mut initial_diagnostics = self.empty_render_set_diagnostic();
        // `project.render` patterns that contributed nothing
        // (bd-mt7a6uc4 D7). Computed here rather than inside
        // discovery so `ProjectContext::discover` keeps its
        // signature; the check is pure and reads the post-exclusion
        // file list, so it reports what actually happened.
        initial_diagnostics.extend(crate::project::discovery::render_pattern_diagnostics(
            &self.project.dir,
            &self.project.config.render_patterns,
            &self.project.files,
        ));
        // Nested projects the render list skipped or reached into
        // (bd-nested-projects-xyb28wnl). Discovery stored the report
        // on the config; reporting it here keeps it once per render.
        initial_diagnostics.extend(crate::project::discovery::nested_project_diagnostics(
            &self.project.dir,
            &self.project.config.nested_projects,
        ));
        // Project-config `css:` entries naming missing files warn once
        // per render here — not once per page in the merge, which is
        // where document-layer `css:` mistakes are diagnosed instead
        // (bd-format-css-not-copied-crn3bjdz). Native only: in the WASM
        // preview/hub the runtime probes the VFS, which is not
        // authoritative for non-qmd project files (a stylesheet that
        // exists on disk may simply not be synced), so the same check
        // there produced false Q-5-29 warnings in the preview overlay.
        #[cfg(not(target_arch = "wasm32"))]
        initial_diagnostics.extend(
            crate::project::format_paths::missing_project_css_diagnostics(
                self.project,
                self.format.identifier.as_str(),
                &self.format.target_format,
                self.runtime.as_ref(),
            ),
        );

        initial_diagnostics
    }

    /// Tally lifted vs. fell-through engine resolution over the profiles
    /// Pass 1 just returned, and build the decision-5 warning when it is
    /// due. Shared by [`Self::run_head`] and the dry run.
    fn engine_resolution_diagnostic(
        &self,
        profiles: &[crate::document_profile::DocumentProfile],
    ) -> Option<DiagnosticMessage> {
        // Plan 6 Phase 5: tally lifted vs. fell-through ONCE here, from the
        // profiles pass_one just returned — regardless of cache hit/miss (a
        // cached profile carries `engine_resolution` too). The SAME tally
        // feeds both the QUARTO_PERF_STATS counter and the decision-5
        // warning below; do not fold a second count elsewhere.
        let fell_through = profiles
            .iter()
            .filter(|p| p.engine_resolution.is_none())
            .count();
        let lifted = profiles.len() - fell_through;
        pass1_engine_resolution_record(lifted, fell_through);

        // Decision 5: emit the human-facing warning per
        // `pass1_engine_resolution_should_warn`'s gate. Behaviorally WASM
        // never fires it — its registry has no TS engines, so
        // `fell_through` is always 0.
        //
        // bd-exhbc6h8: this goes into the project-grain diagnostic vec
        // rather than a bare `eprintln!`. The print is equivalent (the
        // `project_diagnostics` loop in `commands/render.rs` is outside the
        // `quiet` gate, as this was), but routing it here is what makes it
        // *counted* by `diagnostic_counts` and *promotable* by `--strict`
        // (bd-yjs54ptg / GH #220) — which a raw stderr write can never be.
        // It prints at end of render now instead of between the passes.
        let engines_needing_load = self
            .project
            .registry
            .engines_needing_load(&self.project.tabled_engines);
        if pass1_engine_resolution_should_warn(fell_through, &engines_needing_load) {
            return Some(pass1_engine_resolution_warning(
                &engines_needing_load,
                fell_through,
                profiles.len(),
            ));
        }
        None
    }

    /// The dry run ([`Self::with_dry_run`]): the head of a render —
    /// initial diagnostics, a live Pass 1 that keeps every file's
    /// diagnostics, the engine warning and `pre_render` — then a summary
    /// with a [`DryRunReport`] instead of Pass 2.
    ///
    /// Unlike [`Self::run_head`], a `pre_render` failure (a book's broken
    /// chapter list: Q-5-34/35/36) does not abort: it is reported as a
    /// project diagnostic next to the per-file results, so one run shows
    /// every problem it found.
    async fn run_dry(&mut self) -> Result<ProjectRenderSummary<R::Output>> {
        let mut project_diagnostics = self.initial_diagnostics();

        let pass1 = self
            .pass_one_with(Pass1Options {
                fail_fast: self.fail_fast,
                dry_run: true,
            })
            .await;
        project_diagnostics.extend(self.engine_resolution_diagnostic(&pass1.profiles));
        let files_checked = pass1.profiles.len() + pass1.failures.len();
        let index = Arc::new(self.build_index(pass1.profiles));
        let stopped_early = self.fail_fast && !pass1.failures.is_empty();

        if !stopped_early
            && let Err(e) = self
                .project_type
                .pre_render(self.project, &index, self.runtime.as_ref())
                .await
        {
            match e {
                QuartoError::Parse(pe) => project_diagnostics.extend(pe.diagnostics),
                other => project_diagnostics.push(
                    DiagnosticMessageBuilder::error("Project pre-render failed")
                        .problem(format!("pre_render failed: {other}"))
                        .build(),
                ),
            }
        }

        let would_render = if stopped_early {
            Vec::new()
        } else {
            self.dry_run_would_render(&index, &pass1.failures)
        };
        project_diagnostics.extend(self.drain_registry_diagnostics());

        Ok(ProjectRenderSummary {
            outputs: Vec::new(),
            pass2_failures: Vec::new(),
            project_diagnostics,
            stopped_early,
            pass1_diagnostics: pass1.diagnostics,
            dry_run: Some(DryRunReport {
                files_checked,
                files_failed: pass1.failures.len(),
                would_render,
            }),
            pass1_failures: pass1.failures,
        })
    }

    /// The files a real render would render after this Pass 1 and
    /// `pre_render` (which may restrict `project.files`, as a book does),
    /// each with the format it resolves to. Files that failed Pass 1 are
    /// listed with `failed: true`.
    fn dry_run_would_render(
        &self,
        index: &Arc<ProjectIndex>,
        failures: &[FileFailure],
    ) -> Vec<DryRunFile> {
        let render_set = self.compute_augmented_render_set(index);
        let failed: std::collections::HashSet<&std::path::Path> =
            failures.iter().map(|f| f.input.as_path()).collect();
        let request = crate::format_resolution::resolve_render_scope(
            self.project,
            &self.mode,
            self.runtime.as_ref(),
        );
        let format_override = self.renderer.format_override();
        self.project
            .files
            .iter()
            .filter(|d| render_set.as_ref().is_none_or(|set| set.contains(&d.input)))
            .map(|d| {
                let resolution = crate::format_resolution::resolve_document_format(
                    self.project,
                    &d.input,
                    None,
                    &request,
                    format_override,
                    self.runtime.as_ref(),
                );
                // The index is keyed by project-relative source path.
                let rel = d.input.strip_prefix(&self.project.dir).unwrap_or(&d.input);
                let engine_resolution = index
                    .lookup_by_source(rel)
                    .and_then(|p| p.engine_resolution.as_ref());
                let engines = engine_resolution.map(|r| r.sequence.clone());
                let engine_languages = engine_resolution
                    .map(|r| r.ownership.clone())
                    .unwrap_or_default();
                DryRunFile {
                    input: d.input.clone(),
                    format: resolution.key_or(&self.format_str).to_string(),
                    failed: failed.contains(d.input.as_path()),
                    engines,
                    engine_languages,
                }
            })
            .collect()
    }

    /// The part of a project render that happens once, before any Pass 2:
    /// the initial diagnostics, Pass 1, the engine warning, the fail-fast
    /// barrier, `pre_render` and the book's chapter seeds.
    async fn run_head(&mut self) -> Result<RunHead<R::Output>> {
        let mut initial_diagnostics = self.initial_diagnostics();

        let (profiles, pass1_failures) = self.pass_one().await;
        initial_diagnostics.extend(self.engine_resolution_diagnostic(&profiles));

        let index = Arc::new(self.build_index(profiles));

        // Fail-fast barrier: if Pass-1 surfaced any error, stop before
        // running the `pre_render` hook, Pass-2, `post_render`, resource
        // copy, and the manifest write. We report the failures we have
        // and flag the summary as truncated.
        if self.fail_fast && !pass1_failures.is_empty() {
            // Drain here too: this early return builds its own summary, so
            // without it a `--fail-fast` run would swallow every engine
            // diagnostic the render had already produced (bd-exhbc6h8).
            let mut project_diagnostics = initial_diagnostics;
            project_diagnostics.extend(self.drain_registry_diagnostics());
            return Ok(RunHead::Stopped(ProjectRenderSummary {
                outputs: Vec::new(),
                pass1_failures,
                pass2_failures: Vec::new(),
                project_diagnostics,
                stopped_early: true,
                pass1_diagnostics: Vec::new(),
                dry_run: None,
            }));
        }

        // Map hook errors through so the caller sees exactly which
        // hook failed. The plan specifies hook failures abort the
        // project render entirely (unlike per-file failures).
        let step = super::perf_steps::StepClock::start("pre_render", self.runtime.as_ref());
        self.project_type
            .pre_render(self.project, &index, self.runtime.as_ref())
            .await
            .map_err(|e| QuartoError::other(format!("pre_render failed: {e}")))?;
        step.stop(self.runtime.as_ref());

        // Book multi-file HTML (P4): pre_render populated the book
        // render list; derive the per-chapter seed map from it and hand
        // it to the Pass-2 renderer (a no-op for renderers without book
        // state). Only book HTML reaches `run_inner` — Typst/EPUB divert
        // to the single-file merge — and `book_render_items` stays
        // `None` for every non-book project, so both gates collapse to
        // this one `if let`.
        if let Some(items) = &self.project.book_render_items {
            let seeds =
                crate::project::book::render_item::chapter_seed_map(&self.project.dir, items);
            self.renderer.install_book_chapter_seeds(seeds);
        }

        Ok(RunHead::Continue(RunHeadState {
            initial_diagnostics,
            index,
            pass1_failures,
        }))
    }

    /// The part that happens once, after every Pass 2: `post_render` (when
    /// `run_post_render`), the resource copy, the render manifest,
    /// `post_resources`, the registry drain and the summary.
    async fn run_tail(
        &mut self,
        head: RunHeadState,
        outputs: Vec<R::Output>,
        pass2_failures: Vec<FileFailure>,
        run_post_render: bool,
        selected_sources: Option<&std::collections::HashSet<std::path::PathBuf>>,
    ) -> Result<ProjectRenderSummary<R::Output>> {
        let RunHeadState {
            initial_diagnostics,
            index,
            pass1_failures,
        } = head;

        // Phase 9 sub-phase 9.2: extract on-disk paths from the
        // per-doc outputs (`None` for in-memory WASM renders) and
        // build a project-level resolver for the `post_render`
        // hook to consume.
        let output_paths: Vec<std::path::PathBuf> = outputs
            .iter()
            .filter_map(|o| R::output_path(o).map(|p| p.to_path_buf()))
            .collect();
        let lib_dir = self.project_type.lib_dir();
        let resolver = self.renderer.build_project_resolver(self.project, &lib_dir);

        let mut project_diagnostics: Vec<DiagnosticMessage> = initial_diagnostics;
        // P7-foundation Task 2 (design doc §13, bd-bgeet2mw): the
        // project-mode containment gate. `post_render`'s hook sequence
        // (sitemap, robots.txt, alias redirects, ...) assumes HTML
        // outputs exist; a Pandoc-target render (docx, pptx, ...) has
        // none, so running it unconditionally would either write bogus
        // artifacts pointing at files that were never produced, or
        // hard-fail in `write_alias_redirects` on an HTML-specific
        // diagnostic. Matches Q1's own `websiteProjectType.postRender`,
        // which filters `outputFiles` to HTML-only before running this
        // logic.
        if run_post_render {
            self.project_type
                .post_render(
                    self.project,
                    &index,
                    &PostRenderOutputs {
                        paths: &output_paths,
                        selected_sources,
                    },
                    &self.project_artifacts,
                    &resolver,
                    self.runtime.as_ref(),
                    &mut project_diagnostics,
                )
                .await
                // A hook that already produced structured diagnostics
                // passes through intact. Wrapping it in `other` would
                // flatten Ariadne spans into a string the caller can no
                // longer inspect, re-render, or serialize — the CLI would
                // print pre-rendered ANSI inside a generic message, and
                // `--to json` would lose the diagnostics entirely.
                // Opaque errors still get the context prefix.
                .map_err(|e| match e {
                    QuartoError::Parse(_) => e,
                    other => QuartoError::other(format!("post_render failed: {other}")),
                })?;
        }

        // bd-o8pr Phases 1 + 2: copy resources to the output dir.
        // - Phase 1 (static channel): project- and document-level
        //   YAML `resources:` declarations frozen on `ProjectConfig`
        //   and `DocumentProfile`.
        // - Phase 2 (engine channel): per-doc `DocumentResourceReport`
        //   populated by `EngineExecutionStage` from
        //   `ExecuteResult.supporting_files`. Drained here from each
        //   per-doc output via `R::extract_resource_report`.
        // Runs after every project type's post_render so the project
        // type doesn't need to implement this itself. Native only —
        // the WASM hub-client preview doesn't write to a real output
        // dir.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let step = super::perf_steps::StepClock::start("resources.copy", self.runtime.as_ref());
            let mut resource_diagnostics = Vec::new();
            let mut resolved = crate::project_resources::collect_static_resources_with_diagnostics(
                self.project,
                &index,
                self.runtime.as_ref(),
                &mut resource_diagnostics,
            )
            .map_err(QuartoError::Parse)?;
            project_diagnostics.extend(resource_diagnostics);
            for output in &outputs {
                if let Some(report) = R::extract_resource_report(output) {
                    if report.is_empty() {
                        continue;
                    }
                    let resolved_report = crate::project_resources::resolve_reported_resources(
                        &self.project.dir,
                        report,
                        self.runtime.as_ref(),
                    )
                    .map_err(|e| QuartoError::other(e.to_string()))?;
                    resolved.extend(resolved_report);
                }
            }
            crate::project_resources::copy_resources_to_output_dir(
                &resolved,
                &self.project.output_dir,
                self.runtime.as_ref(),
            )?;
            step.stop(self.runtime.as_ref());

            // bd-o8pr Phase 4: emit `.quarto/render-manifest.json`
            // describing the rendered files + every published
            // resource (with `origin` for diagnostics). Becomes the
            // canonical input to `quarto publish`; the existing
            // dir-walk path remains as a fallback when no manifest
            // is present.
            let step = super::perf_steps::StepClock::start("manifest", self.runtime.as_ref());
            let rendered_files: Vec<String> = output_paths
                .iter()
                .map(|p| {
                    p.strip_prefix(&self.project.output_dir)
                        .unwrap_or(p)
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect();
            let manifest = crate::project_resources::RenderManifest::new(
                &self.project.dir,
                rendered_files,
                &resolved,
            );
            crate::project_resources::write_render_manifest(
                &self.project.dir,
                &manifest,
                self.runtime.as_ref(),
            )?;
            step.stop(self.runtime.as_ref());

            // Post-resources hook: writes that must see the complete
            // output dir (rendered pages + artifacts + resource
            // copies) before claiming paths — see
            // `ProjectType::post_resources`. Same error-passthrough
            // rationale as `post_render` above.
            self.project_type
                .post_resources(
                    self.project,
                    &index,
                    &self.project_artifacts,
                    self.runtime.as_ref(),
                    &mut project_diagnostics,
                )
                .await
                .map_err(|e| match e {
                    QuartoError::Parse(_) => e,
                    other => QuartoError::other(format!("post_resources failed: {other}")),
                })?;
        }

        // The end-of-render drain (bd-exhbc6h8). Last diagnostic-producing
        // point before the summary is sealed, so it catches both registry-build
        // pushes (Q-16-10) and everything the engines pushed while executing
        // (Q-16-12, intermediate-files).
        project_diagnostics.extend(self.drain_registry_diagnostics());

        let stopped_early = self.fail_fast && !pass2_failures.is_empty();
        Ok(ProjectRenderSummary {
            outputs,
            pass1_failures,
            pass2_failures,
            project_diagnostics,
            stopped_early,
            pass1_diagnostics: Vec::new(),
            dry_run: None,
        })
    }

    /// Detect "the project will render zero files" before Pass-1
    /// starts and emit a project-level diagnostic. Returns an empty
    /// vec when the situation does not apply.
    ///
    /// Fires under [`RenderMode::Full`] (CLI no-arg case) and
    /// [`RenderMode::ActivePage`] (hub-client live preview) when
    /// `project.files` is empty. The CLI dispatcher already
    /// guarantees `RenderMode::Subset` carries at least one explicit
    /// target, so we don't fire there.
    ///
    /// Without this check, the orchestrator returns a successful
    /// summary with empty `outputs` / `pass1_failures` /
    /// `pass2_failures`, and the CLI silently exits 0 — the
    /// confusing behavior reported in bd-h736.
    fn empty_render_set_diagnostic(&self) -> Vec<DiagnosticMessage> {
        if !self.project.files.is_empty() {
            return Vec::new();
        }
        if matches!(self.mode, RenderMode::Subset(_)) {
            return Vec::new();
        }
        let project_dir = self.project.dir.display().to_string();
        let mut diag = DiagnosticMessage::error("Project has no renderable files");
        diag.code = Some("Q-PROJECT-EMPTY".to_string());
        diag.problem = Some(quarto_error_reporting::MessageContent::from(format!(
            "Project at `{project_dir}` resolved to an empty render set.",
        )));
        let has_render_patterns = !self.project.config.render_patterns.is_empty();
        let hint = if has_render_patterns {
            "Check `project.render` in `_quarto.yml` — its globs matched no renderable files."
        } else {
            "Add a `.qmd` file to the project, or remove `_quarto.yml` to render a single \
             standalone document."
        };
        diag.hints
            .push(quarto_error_reporting::MessageContent::from(hint));
        // `.md` files are render-list opt-in (bd-6d2wj4zp). When the
        // project has renderable `.md` files that no pattern matched,
        // the empty set is likely that policy at work — say so, or
        // the default reads as Quarto silently ignoring the files.
        // Mirror the extension set `ProjectContext::discover` walked with, so
        // this explanatory re-walk sees the same renderable universe. Without
        // it a project whose only inputs are engine-claimed (e.g. `.echo`)
        // would re-walk with the fixed set and mis-describe the empty set.
        let renderable_extensions = crate::project::discovery::RenderableExtensions::new(
            self.project
                .extensions
                .iter()
                .flat_map(|e| &e.contributes.engines)
                .flat_map(crate::extension::types::claimed_file_extensions)
                .chain(
                    crate::engine::builtin_file_claims()
                        .into_iter()
                        .map(|c| c.extension),
                ),
        );
        let discovery_cfg = crate::project::discovery::DiscoveryConfig {
            project_dir: &self.project.dir,
            output_dir: &self.project.output_dir,
            render_patterns: &self.project.config.render_patterns,
            renderable_extensions: &renderable_extensions,
        };
        if let Ok(md) =
            crate::project::discovery::unmatched_md_files(&discovery_cfg, self.runtime.as_ref())
            && !md.is_empty()
        {
            let n = md.len();
            let plural = if n == 1 { "" } else { "s" };
            diag.hints
                .push(quarto_error_reporting::MessageContent::from(format!(
                    "The project contains {n} `.md` file{plural}; `.md` files render \
                     only when matched by a `project.render` pattern such as \
                     `\"**/*.md\"`."
                )));
        }
        vec![diag]
    }

    /// Advance every file to the profile checkpoint, collecting
    /// profiles and any per-file failures.
    ///
    /// Phase 8 sub-phase 8.2: each file's profile lookup goes
    /// through the [`profile_cache`](crate::project::profile_cache)
    /// before the head pipeline runs. On hit, the cached profile is
    /// returned directly. On miss, the head pipeline runs and the
    /// resulting profile is saved.
    /// Test-only accessor that drives [`Self::pass_one`] and returns
    /// its raw output (profiles + per-file failures). Exists so
    /// integration tests in `crates/quarto-core/tests/` can assert
    /// invariants on Pass-1's collected ordering — checks that the
    /// public `run()` summary alone cannot make (Pass-2 re-iterates
    /// `project.files` so `summary.outputs` ordering is a Pass-2
    /// invariant, not a Pass-1 one).
    ///
    /// The name is deliberately unwieldy. Do not call this outside
    /// of tests.
    #[doc(hidden)]
    pub async fn __pass_one_for_test_only(
        &self,
    ) -> (
        Vec<crate::document_profile::DocumentProfile>,
        Vec<FileFailure>,
    ) {
        self.pass_one().await
    }

    /// The browser's whole-book pandoc request: Pass 1 and the book's
    /// `pre_render` run as [`Self::run_book_single_file_merge`] runs them
    /// (the book's render list and format defaults are computed there), then
    /// the shared single-file-merge core renders every chapter one after
    /// another and ends in a `PandocRequest` instead of a pandoc process.
    /// `pass1_failures` are ignored, as native does without `--fail-fast`.
    /// No engine-registry shutdown or diagnostics drain: the browser has no
    /// engines.
    pub(crate) async fn run_book_request(
        &mut self,
        params: BookRequestParams<'_>,
    ) -> crate::pandoc_request::render::PandocRequestOutcome {
        use crate::pandoc_request::render::PandocRequestOutcome;
        let (profiles, _pass1_failures) = self.pass_one().await;
        let index = Arc::new(self.build_index(profiles));
        if let Err(e) = self
            .project_type
            .pre_render(self.project, &index, self.runtime.as_ref())
            .await
        {
            return match e {
                QuartoError::Parse(parse_error) => PandocRequestOutcome {
                    request: None,
                    diagnostics: parse_error.diagnostics.clone(),
                    source_context: parse_error.source_context.clone(),
                    error: Some(QuartoError::Parse(parse_error).to_string()),
                    unexecuted_cells: 0,
                    book: None,
                },
                other => PandocRequestOutcome::failed_with(format!("pre_render failed: {other}")),
            };
        }
        let book_items = self.project.book_render_items.clone().unwrap_or_default();
        crate::project::book::request::render_book_request(
            self.project,
            &book_items,
            &self.format,
            self.runtime.clone(),
            params,
        )
        .await
    }

    async fn pass_one(
        &self,
    ) -> (
        Vec<crate::document_profile::DocumentProfile>,
        Vec<FileFailure>,
    ) {
        let outcome = self
            .pass_one_with(Pass1Options {
                fail_fast: self.fail_fast,
                dry_run: false,
            })
            .await;
        (outcome.profiles, outcome.failures)
    }

    async fn pass_one_with(&self, opts: Pass1Options) -> Pass1Outcome {
        // bd-3y7ul: route the monotonic clock through SystemRuntime so the
        // WASM build doesn't hit `std::time::Instant::now()` (which panics
        // with "time not implemented on this platform" on
        // wasm32-unknown-unknown). Native uses `Instant`; WASM uses
        // `performance.now()`.
        let start_nanos = self.runtime.monotonic_now_nanos();
        let step = super::perf_steps::StepClock::start("pass1", self.runtime.as_ref());
        // bd-3y7ul: WASM can't use `pollster::block_on` (no condvar), so it
        // routes through `pass_one_dispatch_async` and `.await`s each
        // per-doc future. Native keeps the sync `pass_one_dispatch` for
        // rayon compatibility.
        #[cfg(not(target_arch = "wasm32"))]
        let outcome = pass_one_dispatch(&self.runtime, self.project, self.pass1_format(), opts);
        #[cfg(target_arch = "wasm32")]
        let outcome =
            pass_one_dispatch_async(&self.runtime, self.project, self.pass1_format(), opts).await;
        // bd-m7x9s Phase 0: feed the `perf.pass1` gauge with cumulative
        // doc count and wall time. `pass1_profile_with_cache`
        // increments the thread-set; here we add the per-`pass_one`
        // doc count and elapsed wall time. Outer-timer placement is
        // intentional — under rayon the dispatch's wall time is what
        // we want, not the sum of per-doc CPU.
        PASS1_DOCS.fetch_add(
            outcome.profiles.len() + outcome.failures.len(),
            std::sync::atomic::Ordering::Relaxed,
        );
        PASS1_WALL_NANOS.fetch_add(
            self.runtime
                .monotonic_now_nanos()
                .saturating_sub(start_nanos),
            std::sync::atomic::Ordering::Relaxed,
        );
        step.stop(self.runtime.as_ref());
        outcome
    }

    /// Helper: project-relative source path for cache-key
    /// construction. Mirrors `DocumentProfileStage`'s computation
    /// (canonicalize when possible, fall back to file name).
    ///
    /// Thin `&self` wrapper around the free
    /// [`pass1_project_relative_source_path`] helper — kept because
    /// `compute_augmented_render_set` (Pass-2 setup) uses it from an
    /// `&self` context that already has the project context handy.
    fn project_relative_source_path(&self, input: &std::path::Path) -> String {
        pass1_project_relative_source_path(&self.project.dir, input)
    }

    /// Compute the absolute-path render set for Pass-2 dispatch.
    ///
    /// - [`RenderMode::Full`] → returns `None`, meaning "render
    ///   every page" (the existing default).
    /// - [`RenderMode::Subset(targets)`] → builds the dependency
    ///   graph, augments the user-named targets with always-render
    ///   pages whose reverse-closure intersects them, and returns
    ///   the result as absolute paths matching `DocumentInfo.input`
    ///   on each project file.
    /// - [`RenderMode::ActivePage(path)`] (Phase 9) → returns the
    ///   single named page, no graph augmentation. Hub-client live
    ///   preview only renders the page on screen; always-render
    ///   siblings aren't user-visible.
    ///
    /// `targets` are absolute paths (CLI args have been canonicalized
    /// by the caller). They're translated to project-relative paths
    /// for the graph query (which keys on
    /// [`DocumentProfile::source_path`]) and back to absolute paths
    /// for `pass_two` filtering.
    fn compute_augmented_render_set(
        &self,
        index: &Arc<ProjectIndex>,
    ) -> Option<std::collections::HashSet<std::path::PathBuf>> {
        // Phase 9: ActivePage skips graph augmentation entirely —
        // the hub-client preview renders exactly one page.
        if let RenderMode::ActivePage(target) = &self.mode {
            let mut set = std::collections::HashSet::new();
            set.insert(target.clone());
            return Some(set);
        }

        let RenderMode::Subset(target_abs_paths) = &self.mode else {
            return None;
        };

        // Translate absolute target paths to project-relative
        // forward-slash form (matches DocumentProfile.source_path).
        let mut target_relatives: Vec<std::path::PathBuf> = Vec::new();
        for abs in target_abs_paths {
            let rel = if let Ok(r) = abs.strip_prefix(&self.project.dir) {
                r.to_path_buf()
            } else if let Some(name) = abs.file_name() {
                std::path::PathBuf::from(name)
            } else {
                abs.clone()
            };
            target_relatives.push(rel);
        }

        // Build the dependency graph and augment.
        let merged_meta = self.project.config.metadata.clone().unwrap_or_default();
        let mut graph_diags: Vec<DiagnosticMessage> = Vec::new();
        let graph = crate::project::dependency_graph::ProjectDependencyGraph::build(
            index,
            &merged_meta,
            &mut graph_diags,
        );
        let augmented_relatives = if self.exact_subset {
            target_relatives.iter().cloned().collect()
        } else {
            graph.augment_targets_with_always_render(target_relatives.iter().map(|p| p.as_path()))
        };

        // Translate back to the absolute paths Pass-2 filters on.
        // Look each augmented project-relative path up in
        // `self.project.files` (which carries absolute paths via
        // `DocumentInfo.input`).
        let mut out: std::collections::HashSet<std::path::PathBuf> =
            std::collections::HashSet::new();
        for doc_info in &self.project.files {
            let rel = self.project_relative_source_path(&doc_info.input);
            if augmented_relatives.contains(&std::path::PathBuf::from(&rel)) {
                out.insert(doc_info.input.clone());
            }
        }
        Some(out)
    }

    /// Re-render every file under the built `ProjectIndex`,
    /// skipping files that failed Pass 1.
    ///
    /// `render_set` filters which files Pass-2 dispatches:
    /// - `None` (Mode A) → every file.
    /// - `Some(set)` (Mode B) → only files whose absolute input
    ///   path appears in the set.
    ///
    /// **Phase 5:** each per-doc render drains its
    /// Project-scoped artifacts into the orchestrator's
    /// `project_artifacts` accumulator. The merge is sequential
    /// (no shared mutable state during render) so the function
    /// composes with future rayon-per-worker parallelism — see
    /// `claude-notes/plans/2026-04-24-websites-phase-5.md`
    /// Decision 2.
    async fn pass_two(
        &mut self,
        index: Arc<ProjectIndex>,
        skip: &std::collections::HashSet<std::path::PathBuf>,
        render_set: Option<&std::collections::HashSet<std::path::PathBuf>>,
    ) -> (Vec<R::Output>, Vec<FileFailure>) {
        // Snapshot the file list to avoid borrowing `self.project`
        // while we also mutate `self.project_artifacts`.
        let files: Vec<crate::project::DocumentInfo> = self.project.files.clone();
        // Apply `skip` (Pass-1 failures) and Mode-B `render_set`
        // filtering up front, so the renderer batch only sees the
        // documents we actually mean to render.
        let docs: Vec<&crate::project::DocumentInfo> = files
            .iter()
            .filter(|d| !skip.contains(&d.input))
            .filter(|d| render_set.is_none_or(|set| set.contains(&d.input)))
            .collect();

        // Worker count: an explicit `with_jobs` override wins; else the
        // shared `QUARTO_JOBS`/auto default (capped at 16), same as Pass 1.
        let workers = self.jobs.unwrap_or_else(worker_count);

        // Phase 9 sub-phase 9.0: dispatch through `Pass2Renderer`.
        // The native `RenderToFileRenderer` fans `render_batch` out
        // across rayon workers (bd-3gj56); the WASM hub-client and the
        // default trait impl run it serially. Either way, outputs come
        // back in `docs` (= `project.files`) order.
        //
        // The pages share one copy ledger, so a file they all use is
        // copied once. It must not reach the next render.
        self.project.copy_ledger = Some(Arc::default());
        let step = super::perf_steps::StepClock::start("pass2", self.runtime.as_ref());
        let results = self
            .renderer
            .render_batch(
                &docs,
                &self.format,
                &self.format_str,
                self.project,
                index,
                self.runtime.clone(),
                &mut self.project_artifacts,
                workers,
                self.fail_fast,
            )
            .await;
        step.stop(self.runtime.as_ref());
        self.project.copy_ledger = None;
        results
    }
}

// === Pass-1 free functions (bd-m7x9s Phase 1) =============================
//
// These are extracted from `ProjectPipeline` so the Phase-2 rayon
// fan-out can dispatch them across worker threads without sharing
// `&self`. Each call captures only `Send + Sync` data:
//
// - `Arc<dyn SystemRuntime>` — the trait is `Send + Sync` on native
//   (see `crates/quarto-system-runtime/src/traits.rs:243`).
// - `&ProjectContext` — pure data, no `Rc`/`RefCell`.
// - `&Format` — pure data, no interior mutability.
// - `&DocumentInfo` — pure data.
//
// The bodies are byte-for-byte the previous `&self` method bodies
// with `self.runtime`/`self.project`/`self.format` substituted for
// the explicit parameters; behavior is unchanged in Phase 1.

/// How Pass 1 runs: the fail-fast barrier, and whether this is a dry
/// run (live parse, no profile cache, diagnostics kept).
#[derive(Debug, Clone, Copy, Default)]
struct Pass1Options {
    fail_fast: bool,
    dry_run: bool,
}

/// One file's Pass-1 result: its profile, plus (dry run only) the
/// non-fatal diagnostics the head stages produced for it.
struct Pass1Doc {
    profile: crate::document_profile::DocumentProfile,
    diagnostics: Option<FileDiagnostics>,
}

/// Everything Pass 1 produced, in `project.files` order.
#[derive(Default)]
struct Pass1Outcome {
    profiles: Vec<crate::document_profile::DocumentProfile>,
    /// Dry run only; always empty for a full render.
    diagnostics: Vec<FileDiagnostics>,
    failures: Vec<FileFailure>,
}

impl Pass1Outcome {
    fn push(&mut self, doc: Pass1Doc) {
        self.profiles.push(doc.profile);
        self.diagnostics.extend(doc.diagnostics);
    }
}

/// Resolve the worker-count knob shared by Pass-1
/// ([`pass_one_dispatch_parallel`]) and Pass-2
/// ([`RenderToFileRenderer::render_batch`]).
///
/// - `QUARTO_JOBS=<n>` if set and parses as a positive integer.
/// - Otherwise `std::thread::available_parallelism()`, capped at 16
///   to avoid pathological over-subscription on large servers.
/// - Falls back to 4 if `available_parallelism()` returns `Err`.
///
/// Returns `1` to mean "force sequential" — callers short-circuit
/// the rayon dispatch when `worker_count() == 1` or
/// `files.len() <= 1`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn worker_count() -> usize {
    if let Some(raw) = std::env::var_os("QUARTO_JOBS")
        && let Some(s) = raw.to_str()
        && let Ok(n) = s.parse::<usize>()
        && n >= 1
    {
        return n;
    }
    std::thread::available_parallelism().map_or(4, |n| n.get().min(16))
}

/// WASM has no OS threads; Pass-2 always runs serially there (the
/// default [`Pass2Renderer::render_batch`] ignores this value anyway).
#[cfg(target_arch = "wasm32")]
pub(crate) fn worker_count() -> usize {
    1
}

/// Pass-1 fan-out: on native targets, dispatch each document through
/// the rayon work-stealing pool; on WASM, run sequentially.
///
/// The native parallel path uses `IndexedParallelIterator::collect()`
/// to preserve input order — see the `pass_one_preserves_input_order`
/// regression test. Each rayon worker runs `pollster::block_on` over
/// the (still `?Send`) Pass-1 future; this is safe because the
/// Pass-1 stage graph has no tokio runtime requirements (see the
/// Phase-0 pollster-compat audit in
/// `claude-notes/plans/2026-05-22-parallelize-pass-one.md`).
#[cfg(not(target_arch = "wasm32"))]
fn pass_one_dispatch(
    runtime: &Arc<dyn SystemRuntime>,
    project: &ProjectContext,
    format: &Format,
    opts: Pass1Options,
) -> Pass1Outcome {
    let workers = worker_count();
    if workers == 1 || project.files.len() <= 1 {
        return pass_one_dispatch_sequential(runtime, project, format, opts);
    }
    pass_one_dispatch_parallel(runtime, project, format, workers, opts)
}

/// Sequential fan-out — the pre-Phase-2 behavior. Used:
/// - on WASM (no OS threads, rayon doesn't compile);
/// - when `QUARTO_JOBS=1` is set;
/// - when the project has 0 or 1 files (parallelism has no payoff).
#[cfg(not(target_arch = "wasm32"))]
fn pass_one_dispatch_sequential(
    runtime: &Arc<dyn SystemRuntime>,
    project: &ProjectContext,
    format: &Format,
    opts: Pass1Options,
) -> Pass1Outcome {
    let mut outcome = Pass1Outcome::default();
    for doc_info in &project.files {
        match pollster::block_on(pass1_profile_with_cache(
            runtime,
            project,
            format,
            doc_info,
            opts.dry_run,
        )) {
            Ok(doc) => outcome.push(doc),
            Err(e) => {
                outcome
                    .failures
                    .push(file_failure_from_error(doc_info.input.clone(), e));
                // Fail-fast: stop at the first error in document order.
                // This path is deterministic (single-threaded).
                if opts.fail_fast {
                    break;
                }
            }
        }
    }
    outcome
}

/// WASM dispatch — async sequential fan-out, driven by `.await`.
///
/// `pollster::block_on` (used on native) calls `Condvar::wait()`
/// internally, which panics with "condvar wait not supported" on
/// `wasm32-unknown-unknown` (no OS threads). WASM is already
/// single-threaded, so we just await each per-doc future directly —
/// the caller (`ProjectPipeline::pass_one`) is already an `async fn`
/// driven by the host's `wasm_bindgen_futures` executor.
#[cfg(target_arch = "wasm32")]
async fn pass_one_dispatch_async(
    runtime: &Arc<dyn SystemRuntime>,
    project: &ProjectContext,
    format: &Format,
    opts: Pass1Options,
) -> Pass1Outcome {
    let mut outcome = Pass1Outcome::default();
    for doc_info in &project.files {
        match pass1_profile_with_cache(runtime, project, format, doc_info, opts.dry_run).await {
            Ok(doc) => outcome.push(doc),
            Err(e) => {
                outcome
                    .failures
                    .push(file_failure_from_error(doc_info.input.clone(), e));
                if opts.fail_fast {
                    break;
                }
            }
        }
    }
    outcome
}

/// Native parallel fan-out via rayon.
///
/// Each per-doc closure captures `Send + Sync` data only
/// (`&Arc<dyn SystemRuntime>` clones the inner `Arc`,
/// `&ProjectContext` / `&Format` are immutable borrows of `Send +
/// Sync` data). Inside the closure we run `pollster::block_on` to
/// drive the `?Send` Pass-1 future on the rayon worker thread —
/// the future never crosses thread boundaries.
///
/// `std::panic::catch_unwind` per worker converts any panic to a
/// `FileFailure`, matching the per-file isolation we already have
/// for `Result::Err`. Without it a single misbehaving stage would
/// abort the entire render.
///
/// `IndexedParallelIterator::collect_into_vec` preserves input
/// order; downstream consumers (dependency graph builder,
/// diagnostic emission) see the same profile sequence pre and post
/// Phase 2.
#[cfg(not(target_arch = "wasm32"))]
fn pass_one_dispatch_parallel(
    runtime: &Arc<dyn SystemRuntime>,
    project: &ProjectContext,
    format: &Format,
    workers: usize,
    opts: Pass1Options,
) -> Pass1Outcome {
    use rayon::iter::{IndexedParallelIterator, IntoParallelRefIterator, ParallelIterator};

    enum DocOutcome {
        Profile(Pass1Doc),
        Failure(FileFailure),
        /// Fail-fast short-circuit: another worker already errored, so
        /// this document was never parsed. Folded away (no profile, no
        /// failure) when reducing outcomes.
        Skipped,
    }

    // Build a local rayon pool sized to `workers` so `QUARTO_JOBS`
    // actually constrains parallelism. Using the global pool with
    // `par_iter()` always spawns `available_parallelism()` workers
    // regardless of how the work is partitioned — fine for the
    // default case, but the env-var override would silently no-op.
    // Pool construction is a few-ms thread spawn; amortized over the
    // hundreds of docs Pass-1 typically processes, the cost is
    // invisible (and tests covering the small-N case run via the
    // sequential short-circuit, see `pass_one_dispatch`).
    let pool = match rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .thread_name(|i| format!("quarto-pass1-{i}"))
        .build()
    {
        Ok(p) => p,
        // Pool construction failed (extremely rare — typically an
        // OOM or thread-limit signal from the OS). Degrade to the
        // sequential path rather than aborting the render.
        Err(_) => return pass_one_dispatch_sequential(runtime, project, format, opts),
    };

    // Fail-fast abort flag. A plain local `AtomicBool` is `Sync`, so
    // `&aborted` can be captured by reference in the rayon closure
    // without an `Arc`. rayon does not cancel running tasks, so a few
    // in-flight workers may still error after this is set — accepted
    // per the fail-fast contract.
    let aborted = std::sync::atomic::AtomicBool::new(false);

    let mut outcomes: Vec<DocOutcome> = Vec::with_capacity(project.files.len());
    pool.install(|| {
        // `collect_into_vec` is the order-preserving sink for
        // `IndexedParallelIterator`. Calling it explicitly (rather
        // than `.collect::<Vec<_>>()`) documents the dependency on
        // indexed ordering and keeps the `IndexedParallelIterator`
        // import load-bearing — see the
        // `pass_one_preserves_input_order` regression test.
        project
            .files
            .par_iter()
            .map(|doc_info| {
                // Fail-fast: if another worker has already errored,
                // skip parsing this document entirely.
                if opts.fail_fast && aborted.load(std::sync::atomic::Ordering::Relaxed) {
                    return DocOutcome::Skipped;
                }
                let input = doc_info.input.clone();
                // catch_unwind so a panic in
                // `pass1_profile_with_cache` (e.g. tree-sitter
                // assertion on a malformed input) maps to a
                // per-file failure rather than aborting the whole
                // render. The closure only borrows `Send` data so
                // it satisfies `UnwindSafe`'s practical
                // requirements; `AssertUnwindSafe` papers over the
                // strict checker.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    pollster::block_on(pass1_profile_with_cache(
                        runtime,
                        project,
                        format,
                        doc_info,
                        opts.dry_run,
                    ))
                }));
                match result {
                    Ok(Ok(profile)) => DocOutcome::Profile(profile),
                    Ok(Err(e)) => {
                        if opts.fail_fast {
                            aborted.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        DocOutcome::Failure(file_failure_from_error(input, e))
                    }
                    Err(panic_payload) => {
                        if opts.fail_fast {
                            aborted.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        let msg = panic_message(&panic_payload);
                        DocOutcome::Failure(file_failure_from_error(
                            input,
                            QuartoError::other(format!(
                                "internal error during Pass-1 (panic): {msg}",
                            )),
                        ))
                    }
                }
            })
            .collect_into_vec(&mut outcomes);
    });

    let mut result = Pass1Outcome::default();
    for outcome in outcomes {
        match outcome {
            DocOutcome::Profile(doc) => result.push(doc),
            DocOutcome::Failure(f) => result.failures.push(f),
            // Fail-fast skip: contributed neither a profile nor a
            // failure. Dropped here.
            DocOutcome::Skipped => {}
        }
    }
    result
}

/// Extract a printable message from a `catch_unwind` payload —
/// `Box<dyn Any + Send + 'static>` — by trying the two canonical
/// concrete types panics carry (`&'static str` and `String`).
#[cfg(not(target_arch = "wasm32"))]
fn panic_message(payload: &Box<dyn std::any::Any + Send + 'static>) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        return (*s).to_string();
    }
    if let Some(s) = payload.downcast_ref::<String>() {
        return s.clone();
    }
    "<non-string panic payload>".to_string()
}

/// Compute the project-relative source path used as input to
/// [`cache_key::pass1_key`]. Mirrors `DocumentProfileStage`'s
/// computation: prefer canonical relative-to-project, fall back to
/// the file name, fall back to the raw input.
fn pass1_project_relative_source_path(
    project_dir: &std::path::Path,
    input: &std::path::Path,
) -> String {
    if let Ok(rel) = input.strip_prefix(project_dir) {
        rel.to_string_lossy().into_owned()
    } else if let Some(name) = input.file_name() {
        name.to_string_lossy().into_owned()
    } else {
        input.to_string_lossy().into_owned()
    }
}

/// Walk the layered `_metadata.yml` chain for a document (from the
/// project root down to the document's directory) and return each
/// file's raw bytes. Skips files that can't be read; the cache key
/// for that doc will reflect only the available subset, which is
/// also what the head pipeline sees. Returns an empty vec for
/// single-file pseudo-projects.
fn pass1_layered_metadata_raw_bytes(
    runtime: &dyn SystemRuntime,
    project: &ProjectContext,
    document_path: &std::path::Path,
) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    if project.is_single_file {
        return Vec::new();
    }
    let document_path = runtime
        .canonicalize(document_path)
        .unwrap_or_else(|_| document_path.to_path_buf());
    let document_dir = match document_path.parent() {
        Some(p) => p,
        None => return Vec::new(),
    };
    let project_dir = &project.dir;
    let relative_path = match document_dir.strip_prefix(project_dir) {
        Ok(rel) => rel,
        Err(_) => return Vec::new(),
    };

    let mut out = Vec::new();
    let mut current = project_dir.clone();
    for component in relative_path.components() {
        current = current.join(component);
        for candidate in ["_metadata.yml", "_metadata.yaml"] {
            let path = current.join(candidate);
            if let Ok(bytes) = runtime.file_read(&path) {
                out.push((path.clone(), bytes));
                break; // prefer .yml; if both exist this picks .yml
            }
        }
    }
    out
}

/// Read the project's `_quarto.yml` (or `_quarto.yaml`) raw bytes
/// for cache-key hashing. Returns an empty vec when the project
/// has no config file (single-file pseudo-project) or it can't be
/// read.
fn pass1_read_quarto_yml_bytes(runtime: &dyn SystemRuntime, project: &ProjectContext) -> Vec<u8> {
    if project.is_single_file {
        return Vec::new();
    }
    for candidate in ["_quarto.yml", "_quarto.yaml"] {
        let path = project.dir.join(candidate);
        if let Ok(bytes) = runtime.file_read(&path) {
            return bytes;
        }
    }
    Vec::new()
}

/// Engine-extension `_extension.yml` bytes for the Pass-1 cache-key domain
/// (Plan 6 decision 9). Gathers `(engine name, _extension.yml path)` pairs
/// from [`crate::engine::EngineRegistry::engine_extension_provenance`]
/// (already sorted by name, project-wide — not per-doc) and re-reads each
/// file's raw bytes at key-build time, the same per-file read idiom
/// [`pass1_read_quarto_yml_bytes`] and [`pass1_layered_metadata_raw_bytes`]
/// use: small files, per-doc reads are the established cost model, no bytes
/// retained at registration. An unreadable file hashes as empty bytes
/// (over-invalidates, never a stale hit).
fn pass1_engine_extension_contributions(
    runtime: &dyn SystemRuntime,
    project: &ProjectContext,
) -> Vec<(String, Vec<u8>)> {
    project
        .registry
        .engine_extension_provenance()
        .into_iter()
        .map(|(name, path)| {
            let bytes = runtime.file_read(&path).unwrap_or_default();
            (name, bytes)
        })
        .collect()
}

/// Try the on-disk profile cache for `doc_info`, falling back to a
/// live head-pipeline run on miss. See `profile_cache::load` for the
/// include-verification semantics.
///
/// Pass-1 entry point — every call records the current OS thread in
/// the `PASS1_THREADS` set via [`pass1_threads_record`] so the
/// `perf.pass1 threads_used=K` gauge stays accurate when this
/// function is dispatched across rayon workers.
async fn pass1_profile_with_cache(
    runtime: &Arc<dyn SystemRuntime>,
    project: &ProjectContext,
    format: &Format,
    doc_info: &DocumentInfo,
    dry_run: bool,
) -> Result<Pass1Doc> {
    pass1_threads_record();

    // Read source bytes — used for both the cache key
    // computation and the live pipeline below.
    let source_bytes = runtime.file_read(&doc_info.input).map_err(|e| {
        QuartoError::other(format!(
            "Failed to read {} during pass 1: {}",
            doc_info.input.display(),
            e
        ))
    })?;

    // Dry run (bd-render-dry-run-dyiq7d08): always parse live and never
    // touch the profile cache. A cached profile carries no diagnostics, so
    // a cache hit would hide the file's warnings; and a dry run writes
    // nothing, so the cache is not saved either.
    if dry_run {
        let crate::pass1::Pass1Document {
            profile,
            diagnostics,
            source_context,
            ..
        } = crate::pass1::profile_document(
            runtime.clone(),
            project,
            format,
            doc_info,
            &source_bytes,
        )
        .await?;
        let diagnostics = (!diagnostics.is_empty()).then(|| FileDiagnostics {
            input: doc_info.input.clone(),
            diagnostics,
            source_context,
        });
        return Ok(Pass1Doc {
            profile,
            diagnostics,
        });
    }

    // Compute the project-relative source path the same way
    // DocumentProfileStage does (canonicalize when possible, else
    // fall back to file_name).
    let source_path = pass1_project_relative_source_path(&project.dir, &doc_info.input);
    let format_id = format.target_format.clone();

    // The modification date `ListingItemInfoStage` records as
    // `listing_item.date_modified` — computed by the same function, so
    // a touched file misses the cache instead of serving a stale date.
    let source_modified_date =
        crate::stage::stages::listing_item_info::mtime_iso(runtime.as_ref(), &doc_info.input);

    // Layered _metadata.yml raw bytes for the cache-key domain.
    // We re-read the raw bytes (not the parsed ConfigValue) because
    // byte-for-byte changes invalidate the key — a comment-only
    // edit to _metadata.yml correctly invalidates the cache.
    let metadata_files =
        pass1_layered_metadata_raw_bytes(runtime.as_ref(), project, &doc_info.input);

    // _quarto.yml raw bytes (project root). Empty when the project
    // has no config file (single-file render).
    let quarto_yml_bytes = pass1_read_quarto_yml_bytes(runtime.as_ref(), project);

    // Engine-extension `_extension.yml` bytes (Plan 6 decision 9) — the
    // stamped `engine_resolution` is a function of the registry (which
    // engine extensions exist and what claims they declare), so it must be
    // in the key domain. Proper *format*-extension hashing remains the
    // pre-existing follow-up: see
    // `claude-notes/plans/2026-04-27-websites-phase-8.md` §"Sub-phase 8.4"
    // for the user-facing `--clean` escape hatch and §Decision 2 footnote
    // for the rationale.
    let extension_contributions = pass1_engine_extension_contributions(runtime.as_ref(), project);

    // Project-profile inputs (bd-fu16z22k): active names plus raw
    // bytes of every merged overlay / `_quarto.yml.local`, so a
    // profile switch or overlay edit invalidates cached pass-1
    // DocumentProfiles. Paths are hashed project-relative for
    // machine-independence, same policy as `metadata_files`.
    let active_profile_names: Vec<String> = project
        .config
        .active_config_profiles
        .iter()
        .map(|p| p.name.clone())
        .collect();
    let profile_config_files: Vec<(std::path::PathBuf, Vec<u8>)> = project
        .config
        .profile_config_paths
        .iter()
        .map(|path| {
            let rel = path
                .strip_prefix(&project.dir)
                .map_or_else(|_| path.clone(), std::path::Path::to_path_buf);
            let bytes = runtime.file_read(path).unwrap_or_default();
            (rel, bytes)
        })
        .collect();

    let runtime_metadata =
        crate::project::cache_key::canonical_runtime_metadata(runtime.runtime_metadata().as_ref());
    let key_inputs = crate::project::cache_key::Pass1KeyInputs {
        format_id: &format_id,
        source_path: &source_path,
        source_bytes: &source_bytes,
        source_modified_date: source_modified_date.as_deref(),
        metadata_files: &metadata_files,
        quarto_yml_bytes: &quarto_yml_bytes,
        extension_contributions: &extension_contributions,
        active_config_profiles: &active_profile_names,
        profile_config_files: &profile_config_files,
        runtime_metadata: &runtime_metadata,
    };
    let key_bytes = crate::project::cache_key::pass1_key(&key_inputs);
    let key_hex = crate::project::cache_key::hex_encode(&key_bytes);

    // Cache lookup. The include resolver reads each include's
    // current bytes and computes their SHA-256 to compare against
    // the cached profile's recorded content_hashes. A miss here
    // (load returns Ok(None)) just means we do a live extraction
    // and overwrite.
    let resolver_runtime = runtime.clone();
    let include_resolver = move |path: &std::path::Path| {
        let bytes = resolver_runtime.file_read(path)?;
        Ok(crate::document_profile::IncludeEntry::hash_bytes(&bytes))
    };

    // A cache miss / verification failure / runtime error (Ok(None) | Err(_))
    // degrades to a live extraction. We don't surface the error because the
    // orchestrator never wants a cache hiccup to abort an otherwise-fine render.
    if let Ok(Some(profile)) =
        crate::project::profile_cache::load(runtime.as_ref(), &key_hex, include_resolver).await
    {
        return Ok(Pass1Doc {
            profile,
            diagnostics: None,
        });
    }

    // The non-fatal diagnostics are dropped: Pass 2 reruns these stages and
    // reports them (a dry run, above, keeps them).
    let profile =
        crate::pass1::profile_document(runtime.clone(), project, format, doc_info, &source_bytes)
            .await?
            .profile;

    // Best-effort save. A save failure is also non-fatal — the
    // profile is already computed and downstream code can use it for
    // this run; the next run will just retry the cache write.
    let _ = crate::project::profile_cache::save(runtime.as_ref(), &key_hex, &profile).await;

    Ok(Pass1Doc {
        profile,
        diagnostics: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_system_runtime::NativeRuntime;
    use std::path::{Path, PathBuf};

    // ── Plan 6 Phase 5: pass1_engine_extension_contributions ──────────────

    /// Build a non-spawned `TsEngine` with the given `_extension.yml` path
    /// set. `TsEngineHost::new` does not spawn a subprocess, so this is
    /// safe outside a `node`-gated test.
    fn make_ts_engine_with_extension_yml(
        name: &str,
        extension_yml_path: PathBuf,
    ) -> crate::engine::TsEngine {
        use crate::engine::TsEngine;
        use crate::engine::ts_process::TsEngineHost;
        use crate::engine::ts_protocol::HostGlobalConfig;
        use crate::extension::types::ExtensionId;
        use std::sync::Mutex;

        let global = HostGlobalConfig {
            resource_dir: "/res".to_string(),
            runtime_dir: "/rt".to_string(),
            data_dir: "/data".to_string(),
            pandoc_path: None,
            is_interactive_session: false,
            running_in_ci: false,
            quarto_version: "0.1.0".to_string(),
        };
        let host = Arc::new(TsEngineHost::new(global));
        let engine = TsEngine::new(
            name,
            true,
            PathBuf::from("/ext/dist/engine.js"),
            host,
            None,
            None,
            None,
            ExtensionId::new(name),
            Arc::new(Mutex::new(std::collections::HashMap::new())),
            Arc::new(Mutex::new(Vec::new())),
        );
        engine.set_extension_yml_path(extension_yml_path);
        engine
    }

    #[test]
    fn pass1_engine_extension_contributions_empty_for_builtins_only() {
        let runtime = NativeRuntime::new();
        let project = ProjectContext::default(); // registry = built-ins only
        assert!(
            pass1_engine_extension_contributions(&runtime, &project).is_empty(),
            "a registry with no External engines contributes nothing to the cache key"
        );
    }

    #[test]
    fn pass1_engine_extension_contributions_reads_real_bytes() {
        let tmp = tempfile::TempDir::new().unwrap();
        let yml_path = tmp.path().join("_extension.yml");
        std::fs::write(&yml_path, b"title: T\nauthor: A\n").unwrap();

        let mut registry = crate::engine::EngineRegistry::empty();
        registry.register(Arc::new(make_ts_engine_with_extension_yml(
            "legacy-python",
            yml_path.clone(),
        )));

        let project = ProjectContext {
            registry: Arc::new(registry),
            ..Default::default()
        };
        let runtime = NativeRuntime::new();

        let contributions = pass1_engine_extension_contributions(&runtime, &project);
        assert_eq!(
            contributions,
            vec![(
                "legacy-python".to_string(),
                b"title: T\nauthor: A\n".to_vec()
            )]
        );
    }

    #[test]
    fn pass1_engine_extension_contributions_unreadable_file_hashes_empty() {
        // The file doesn't exist — must degrade to empty bytes (over-
        // invalidation), not error or panic.
        let mut registry = crate::engine::EngineRegistry::empty();
        registry.register(Arc::new(make_ts_engine_with_extension_yml(
            "legacy-python",
            PathBuf::from("/does/not/exist/_extension.yml"),
        )));
        let project = ProjectContext {
            registry: Arc::new(registry),
            ..Default::default()
        };
        let runtime = NativeRuntime::new();

        let contributions = pass1_engine_extension_contributions(&runtime, &project);
        assert_eq!(
            contributions,
            vec![("legacy-python".to_string(), Vec::<u8>::new())]
        );
    }

    /// Binding test for the ACTUAL wiring at `pass1_profile_with_cache`'s
    /// `pass1_engine_extension_contributions(...)` call site — not a
    /// hand-built `Pass1KeyInputs` (the `cache_key.rs` relational tests do
    /// that, and never touch this call site) and not a direct call to the
    /// gather fn (the `pass1_engine_extension_contributions_*` tests above
    /// do that, and never touch this call site either). Drives the real
    /// on-disk cache backend (`NativeRuntime::with_cache_dir`, the exact
    /// wiring `commands/render.rs` uses) through the real private
    /// `pass1_profile_with_cache`, twice, editing the registered engine's
    /// `_extension.yml` bytes on disk in between — the exact author
    /// workflow the decision-5 warning recommends.
    ///
    /// Revert binding: comment out (or stub to `Vec::new()`) the
    /// `pass1_engine_extension_contributions` call at this function's
    /// `extension_contributions` binding — the second run then hashes to
    /// the SAME key as the first (nothing else in the key domain changed),
    /// producing a cache HIT instead of a fresh entry, so only one cache
    /// file exists after both runs and the `== 2` assertion below goes RED.
    /// Verified live: see `.superpowers/sdd/plan6-task-5-report.md` "Fix 1".
    #[tokio::test]
    async fn engine_extension_yml_edit_produces_a_new_pass1_cache_entry_at_the_real_seam() {
        let tmp = tempfile::TempDir::new().unwrap();
        install_legacy_python_fixture(tmp.path());
        write_project_file(
            &tmp.path().join("_quarto.yml"),
            "project:\n  type: default\n",
        );
        write_project_file(&tmp.path().join("a.qmd"), "---\ntitle: A\n---\n\nProse.\n");

        // Mirrors commands/render.rs's production wiring exactly:
        // NativeRuntime::with_cache_dir(project.join(".quarto/cache")).
        let cache_dir = tmp.path().join(".quarto/cache");
        let runtime: Arc<dyn SystemRuntime> =
            Arc::new(NativeRuntime::with_cache_dir(cache_dir.clone()));

        let project =
            ProjectContext::discover(tmp.path(), runtime.as_ref()).expect("discover project");
        assert!(
            project.registry.has_engine("legacy-python"),
            "fixture engine must be registered"
        );

        let format = Format::html();
        let doc_info = project
            .files
            .iter()
            .find(|f| f.input.ends_with("a.qmd"))
            .cloned()
            .expect("a.qmd must be discovered as a project file");

        // Run 1: whatever key the CURRENT _extension.yml bytes produce.
        pass1_profile_with_cache(&runtime, &project, &format, &doc_info, false)
            .await
            .expect("pass1 run 1");

        let profiles_dir = cache_dir.join("profiles");
        let keys_after_first: std::collections::HashSet<String> = std::fs::read_dir(&profiles_dir)
            .expect("profiles cache dir must exist after the first pass1 run")
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect();
        assert_eq!(
            keys_after_first.len(),
            1,
            "exactly one cache entry after the first pass1 run; got {:?}",
            keys_after_first
        );

        // Edit the SAME file the registry's TsEngine.extension_yml_path
        // already points at — a comment-only byte edit is enough (decision
        // 9: raw bytes, comment-only edits over-invalidate on purpose).
        let extension_yml = tmp.path().join("_extensions/legacy-python/_extension.yml");
        let mut edited = std::fs::read(&extension_yml).unwrap();
        edited.extend_from_slice(b"\n# edited for the cache-key binding test\n");
        std::fs::write(&extension_yml, &edited).unwrap();

        // Run 2: same project (same registry, same doc) — only the
        // extension's on-disk bytes changed.
        pass1_profile_with_cache(&runtime, &project, &format, &doc_info, false)
            .await
            .expect("pass1 run 2");

        let keys_after_second: std::collections::HashSet<String> = std::fs::read_dir(&profiles_dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect();
        assert_eq!(
            keys_after_second.len(),
            2,
            "editing the registered engine's _extension.yml must produce a \
             NEW pass1 cache entry (decision 9) via the REAL \
             pass1_profile_with_cache seam — got the same cache-entry set \
             as before the edit: {:?}",
            keys_after_second
        );
        assert!(
            keys_after_first.is_subset(&keys_after_second),
            "the first run's cache entry must still be present — this test \
             proves invalidation (a new key), not eviction of the old one"
        );
    }

    // ── Plan 6 Phase 5: pass1_engine_resolution_warning (decision 5) ──────

    /// Single claims-less engine: title names it, problem carries the
    /// impact clause, detail names its path, hint carries both fixes.
    /// Revert binding: dropping the impact clause or the path from the
    /// message must fail this test.
    #[test]
    fn warning_single_engine_names_engine_path_and_impact() {
        let engines = vec![(
            "legacy-python".to_string(),
            Some(PathBuf::from(
                "_extensions/acme/legacy-python/_extension.yml",
            )),
        )];
        let w = pass1_engine_resolution_warning(&engines, 3, 12);

        assert!(
            w.title.contains("legacy-python"),
            "title must name the engine: {}",
            w.title
        );
        let problem = w.problem.as_ref().expect("problem must be set");
        let problem_text = format!("{problem:?}");
        assert!(
            problem_text.contains('3') && problem_text.contains("12"),
            "problem must carry the impact clause (fell_through of total); got: {problem_text}"
        );
        let text = w.to_text(None);
        assert!(
            text.contains("_extensions/acme/legacy-python/_extension.yml"),
            "message must name the engine's _extension.yml path; got:\n{text}"
        );
        assert!(
            text.contains("_extension.yml") && text.contains("_quarto.yml"),
            "hint must mention both fixes (extension claims: and _quarto.yml \
             engines: table); got:\n{text}"
        );
    }

    /// Multiple claims-less engines → one warning listing each engine and
    /// its path.
    #[test]
    fn warning_multiple_engines_lists_each_with_path() {
        let engines = vec![
            (
                "legacy-python".to_string(),
                Some(PathBuf::from(
                    "_extensions/acme/legacy-python/_extension.yml",
                )),
            ),
            (
                "legacy-r".to_string(),
                Some(PathBuf::from("_extensions/acme/legacy-r/_extension.yml")),
            ),
        ];
        let w = pass1_engine_resolution_warning(&engines, 5, 12);
        let text = w.to_text(None);
        assert!(
            text.contains("legacy-python") && text.contains("legacy-r"),
            "message must name every claims-less engine; got:\n{text}"
        );
        assert!(
            text.contains("_extensions/acme/legacy-python/_extension.yml")
                && text.contains("_extensions/acme/legacy-r/_extension.yml"),
            "message must name every engine's _extension.yml path; got:\n{text}"
        );
        assert_eq!(
            w.title, "2 engine extensions declare no static language claims",
            "multi-engine title is plural and counts, not a single engine name"
        );
    }

    /// `warning_silent_when_all_lift` (missing-test-pass guard for the
    /// EMIT GATE, exercised end-to-end at the `run_inner` level in
    /// `pass1_engine_resolution.rs`): this unit-level companion pins the
    /// builder's own behavior — it always builds a message from whatever
    /// `engines` list it's given; deciding whether to call it at all
    /// (`fell_through > 0`) is the caller's job. See the integration test
    /// for the full gate binding.
    #[test]
    fn warning_builder_is_pure_emission_decision_lives_in_caller() {
        // An empty engines list still builds (just an empty detail list) —
        // proves the builder itself has no gate opinion; `run_inner` is
        // solely responsible for the `fell_through > 0` gate.
        let w = pass1_engine_resolution_warning(&[], 0, 5);
        assert_eq!(
            w.title,
            "0 engine extensions declare no static language claims"
        );
    }

    /// Pure-predicate pin for `pass1_engine_resolution_should_warn`: the
    /// gate keys ONLY on `fell_through`, never on whether
    /// `engines_needing_load` happens to be non-empty. Revert binding:
    /// change the function body to `!engines_needing_load.is_empty()` →
    /// the `fell_through == 0` / non-empty-engines case flips to `true` →
    /// RED.
    #[test]
    fn should_warn_keys_on_fell_through_not_engines_needing_load() {
        let engines_non_empty = vec![("legacy-python".to_string(), None)];
        assert!(
            !pass1_engine_resolution_should_warn(0, &engines_non_empty),
            "zero fell-through must stay silent even with engines registered"
        );
        assert!(
            pass1_engine_resolution_should_warn(1, &engines_non_empty),
            "any fell-through must open the gate"
        );
        assert!(
            !pass1_engine_resolution_should_warn(0, &[]),
            "zero fell-through, no engines: silent (unsurprising baseline)"
        );
    }

    // ── Plan 6 Phase 5: warning GATE binding, exercised via real pass_one() ──
    //
    // These call the private `ProjectPipeline::pass_one` directly (reachable
    // here because `mod tests` is a child of this module) against the
    // committed `legacy-python` claims-less fixture
    // (`tests/fixtures/extensions/legacy-python`), so the gate is tested
    // against REAL `ProjectContext::discover`-built registry/tabled_engines
    // state, not a hand-rolled stand-in. Pass-2 is never invoked — only
    // `pass_one()` runs — so the fixture's stub `.js` (which throws if
    // loaded) is never at risk.

    fn copy_dir_recursive(src: &Path, dst: &Path) {
        std::fs::create_dir_all(dst).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let from = entry.path();
            let to = dst.join(entry.file_name());
            if from.is_dir() {
                copy_dir_recursive(&from, &to);
            } else {
                std::fs::copy(&from, &to).unwrap();
            }
        }
    }

    fn install_legacy_python_fixture(project_dir: &Path) {
        let src =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/extensions/legacy-python");
        copy_dir_recursive(&src, &project_dir.join("_extensions/legacy-python"));
    }

    fn write_project_file(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, contents).unwrap();
    }

    /// Missing-test-pass (Plan 6 Phase 5): a project with the claims-less
    /// `legacy-python` extension REGISTERED, but every document lifting via
    /// P1-P3 (all markdown-only, no computational cells anywhere) — the
    /// real `fell_through` tally must be `0`, even though
    /// `engines_needing_load` is non-empty (the engine is registered and
    /// untabled). This is the one scenario distinguishing the actual gate
    /// (`fell_through > 0`) from the alternative
    /// `!engines_needing_load(&tabled).is_empty()`.
    ///
    /// Revert binding: swap `run_inner`'s gate to
    /// `!engines_needing_load(&tabled).is_empty()` — that alternative would
    /// read this scenario's `engines_needing_load()` (asserted non-empty
    /// below) and fire, while the correct gate — pinned by the
    /// `fell_through == 0` assertion — stays silent.
    #[tokio::test]
    async fn warning_silent_when_all_lift() {
        let tmp = tempfile::TempDir::new().unwrap();
        install_legacy_python_fixture(tmp.path());
        write_project_file(
            &tmp.path().join("_quarto.yml"),
            "project:\n  type: default\n",
        );
        write_project_file(
            &tmp.path().join("a.qmd"),
            "---\ntitle: A\n---\n\nProse only, no cells.\n",
        );
        write_project_file(
            &tmp.path().join("b.qmd"),
            "---\ntitle: B\n---\n\nMore prose, still no cells.\n",
        );

        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        let mut project =
            ProjectContext::discover(tmp.path(), runtime.as_ref()).expect("discover project");
        assert!(
            project.registry.has_engine("legacy-python"),
            "fixture engine must be registered"
        );

        let options = RenderToFileOptions::default();
        let project_type: Box<dyn ProjectType> = Box::new(DefaultProjectType);
        let pipeline = ProjectPipeline::new(
            &mut project,
            project_type,
            Format::html(),
            "html",
            &options,
            runtime.clone(),
        );

        let (profiles, failures) = pipeline.pass_one().await;
        assert!(
            failures.is_empty(),
            "no pass-1 failures expected: {:?}",
            failures
        );
        let fell_through = profiles
            .iter()
            .filter(|p| p.engine_resolution.is_none())
            .count();
        assert_eq!(
            fell_through, 0,
            "every markdown-only doc must lift via P2 — the real gate stays closed"
        );

        // The discriminating property: engines_needing_load is NON-empty
        // (the engine is registered, untabled) even though nothing fell
        // through. A buggy gate keyed on this alone would fire here.
        let needing = project
            .registry
            .engines_needing_load(&project.tabled_engines);
        assert!(
            !needing.is_empty(),
            "legacy-python must be reported as needing load (registered, \
             untabled) — this is what makes the scenario discriminating"
        );

        // The actual gate function, fed these REAL inputs, must say no.
        // Revert binding: change `pass1_engine_resolution_should_warn`'s
        // body to `!engines_needing_load.is_empty()` → this assertion
        // flips to `true` → RED.
        assert!(
            !pass1_engine_resolution_should_warn(fell_through, &needing),
            "the gate must stay closed when every doc lifted, even though \
             engines_needing_load is non-empty"
        );
    }

    /// Companion "gate fires" case: a computational cell with no claim
    /// table anywhere falls through, and `engines_needing_load` also
    /// reports the engine — both candidate gate expressions agree here,
    /// unlike `warning_silent_when_all_lift`.
    #[tokio::test]
    async fn warning_gate_condition_true_when_a_doc_falls_through() {
        let tmp = tempfile::TempDir::new().unwrap();
        install_legacy_python_fixture(tmp.path());
        write_project_file(
            &tmp.path().join("_quarto.yml"),
            "project:\n  type: default\n",
        );
        write_project_file(
            &tmp.path().join("c.qmd"),
            "---\ntitle: C\n---\n\n```{python}\nprint('hi')\n```\n",
        );

        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        let mut project =
            ProjectContext::discover(tmp.path(), runtime.as_ref()).expect("discover project");

        let options = RenderToFileOptions::default();
        let project_type: Box<dyn ProjectType> = Box::new(DefaultProjectType);
        let pipeline = ProjectPipeline::new(
            &mut project,
            project_type,
            Format::html(),
            "html",
            &options,
            runtime.clone(),
        );

        let (profiles, _failures) = pipeline.pass_one().await;
        let fell_through = profiles
            .iter()
            .filter(|p| p.engine_resolution.is_none())
            .count();
        assert_eq!(
            fell_through, 1,
            "the untabled computational-cell doc must fall through"
        );
        let needing = project
            .registry
            .engines_needing_load(&project.tabled_engines);
        assert!(
            !needing.is_empty(),
            "legacy-python must be reported as needing load here too"
        );
        assert!(
            pass1_engine_resolution_should_warn(fell_through, &needing),
            "the gate must open when at least one doc fell through"
        );
    }

    #[test]
    fn default_project_type_reports_kind() {
        let t = DefaultProjectType;
        assert_eq!(t.kind(), ProjectKind::Default);
    }

    #[test]
    fn website_project_type_reports_kind() {
        let t = WebsiteProjectType::default();
        assert_eq!(t.kind(), ProjectKind::Website);
    }

    #[tokio::test]
    async fn default_project_type_hooks_are_no_ops() {
        // Build a minimal `ProjectContext` so the trait methods type-check.
        let runtime = NativeRuntime::new();
        let mut project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: Vec::new(),
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let t = DefaultProjectType;
        let index = ProjectIndex::default();
        let project_artifacts = crate::artifact::ArtifactStore::new();
        let resolver = crate::resource_resolver::ResourceResolverContext::project_root(
            PathBuf::from("/p"),
            "",
        );

        assert!(t.pre_render(&mut project, &index, &runtime).await.is_ok());
        let mut diags: Vec<DiagnosticMessage> = Vec::new();
        assert!(
            t.post_render(
                &project,
                &index,
                &PostRenderOutputs::default(),
                &project_artifacts,
                &resolver,
                &runtime,
                &mut diags,
            )
            .await
            .is_ok()
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn project_kind_string_roundtrip_still_holds() {
        // Rename-regression guard: `ProjectKind::try_from` must still
        // accept all canonical strings and round-trip through
        // `as_str`.
        for expected in [
            ProjectKind::Default,
            ProjectKind::Website,
            ProjectKind::Book,
            ProjectKind::Manuscript,
        ] {
            let s = expected.as_str();
            let back = ProjectKind::try_from(s).unwrap();
            assert_eq!(back, expected);
        }
    }

    // === Phase 5 Decision 4: ProjectType::lib_dir ===

    /// Plan test 15: WebsiteProjectType reports `"site_libs"`.
    #[test]
    fn website_project_type_lib_dir_is_site_libs() {
        let t = WebsiteProjectType::default();
        assert_eq!(t.lib_dir(), "site_libs");
    }

    /// Plan test 16: DefaultProjectType reports the empty
    /// string — its [`ArtifactScope::Project`] artifacts fall
    /// back to the per-page resource directory.
    #[test]
    fn default_project_type_lib_dir_is_empty() {
        let t = DefaultProjectType;
        assert_eq!(t.lib_dir(), "");
    }

    // === bd-ooleh: error/warning summary counts ===

    use quarto_error_reporting::DiagnosticKind;

    /// Minimal Pass-2 output stub so the counter tests don't have to
    /// build a full `RenderToFileResult`. Carries only the per-page
    /// diagnostics the counter reads through `OutputDiagnostics`.
    #[derive(Debug, Default)]
    struct StubOutput {
        diagnostics: Vec<DiagnosticMessage>,
    }

    impl OutputDiagnostics for StubOutput {
        fn diagnostics(&self) -> &[DiagnosticMessage] {
            &self.diagnostics
        }

        fn diagnostics_mut(&mut self) -> &mut [DiagnosticMessage] {
            &mut self.diagnostics
        }

        fn diagnostic_scope(&mut self) -> Option<OutputDiagnosticScope<'_>> {
            None
        }
    }

    fn failure(diagnostics: Vec<DiagnosticMessage>) -> FileFailure {
        FileFailure {
            input: PathBuf::from("doc.qmd"),
            error: "boom".to_string(),
            diagnostics,
            source_context: None,
        }
    }

    fn output_with(diagnostics: Vec<DiagnosticMessage>) -> StubOutput {
        StubOutput { diagnostics }
    }

    #[test]
    fn diagnostic_counts_empty_summary_is_zero() {
        let summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary::default();
        let counts = summary.diagnostic_counts();
        assert_eq!(counts, DiagnosticCounts::default());
        assert_eq!(counts.errors, 0);
        assert_eq!(counts.warnings, 0);
        assert!(counts.is_empty());
    }

    #[test]
    fn diagnostic_counts_legacy_pass2_failure_is_one_error() {
        // A render failure with no structured diagnostics counts as a
        // single error (its top-level `error` string is the one
        // problem).
        let summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            pass2_failures: vec![failure(Vec::new())],
            ..Default::default()
        };
        let counts = summary.diagnostic_counts();
        assert_eq!(counts.errors, 1);
        assert_eq!(counts.warnings, 0);
        assert!(!counts.is_empty());
    }

    #[test]
    fn diagnostic_counts_pass2_failure_counts_structured_diagnostics_by_kind() {
        let summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            pass2_failures: vec![failure(vec![
                DiagnosticMessage::error("e1"),
                DiagnosticMessage::error("e2"),
                DiagnosticMessage::warning("w1"),
            ])],
            ..Default::default()
        };
        let counts = summary.diagnostic_counts();
        assert_eq!(counts.errors, 2);
        assert_eq!(counts.warnings, 1);
    }

    #[test]
    fn diagnostic_counts_pass1_failure_without_diagnostics_is_one_error() {
        // D1 = option (a): a pass-1 failure with no structured
        // diagnostics reads as an error so the summary agrees with the
        // non-zero exit code (not the legacy `warning:` display prefix).
        let summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            pass1_failures: vec![failure(Vec::new())],
            ..Default::default()
        };
        let counts = summary.diagnostic_counts();
        assert_eq!(counts.errors, 1);
        assert_eq!(counts.warnings, 0);
    }

    #[test]
    fn diagnostic_counts_project_diagnostics_ignore_info_and_note() {
        let summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            project_diagnostics: vec![
                DiagnosticMessage::error("e"),
                DiagnosticMessage::warning("w"),
                DiagnosticMessage::info("i"),
                DiagnosticMessage::new(DiagnosticKind::Note, "n"),
            ],
            ..Default::default()
        };
        let counts = summary.diagnostic_counts();
        assert_eq!(counts.errors, 1);
        assert_eq!(counts.warnings, 1);
    }

    #[test]
    fn diagnostic_counts_successful_render_warnings_are_counted() {
        let summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            outputs: vec![
                output_with(vec![DiagnosticMessage::warning("w1")]),
                output_with(vec![
                    DiagnosticMessage::warning("w2"),
                    DiagnosticMessage::error("e1"),
                ]),
            ],
            ..Default::default()
        };
        let counts = summary.diagnostic_counts();
        assert_eq!(counts.errors, 1);
        assert_eq!(counts.warnings, 2);
    }

    #[test]
    fn diagnostic_counts_aggregates_all_four_sources() {
        let summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            // 1 error (legacy, no diagnostics)
            pass1_failures: vec![failure(Vec::new())],
            // 1 error + 1 warning (structured)
            pass2_failures: vec![failure(vec![
                DiagnosticMessage::error("e"),
                DiagnosticMessage::warning("w"),
            ])],
            // 1 error + 1 warning (+ ignored info)
            project_diagnostics: vec![
                DiagnosticMessage::error("pe"),
                DiagnosticMessage::warning("pw"),
                DiagnosticMessage::info("pi"),
            ],
            // 1 warning from a successful render
            outputs: vec![output_with(vec![DiagnosticMessage::warning("ow")])],
            stopped_early: false,
            pass1_diagnostics: Vec::new(),
            dry_run: None,
        };
        let counts = summary.diagnostic_counts();
        assert_eq!(counts.errors, 3);
        assert_eq!(counts.warnings, 3);
        assert!(!counts.is_empty());
    }

    // === bd-yjs54ptg (GH #220): strict-mode warning promotion ===

    #[test]
    fn promote_warnings_covers_all_four_sources() {
        let mut summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            pass1_failures: vec![failure(vec![DiagnosticMessage::warning("p1w")])],
            pass2_failures: vec![failure(vec![
                DiagnosticMessage::error("p2e"),
                DiagnosticMessage::warning("p2w"),
            ])],
            project_diagnostics: vec![DiagnosticMessage::warning("pw")],
            outputs: vec![output_with(vec![DiagnosticMessage::warning("ow")])],
            stopped_early: false,
            pass1_diagnostics: Vec::new(),
            dry_run: None,
        };
        summary.promote_warnings_to_errors();

        let counts = summary.diagnostic_counts();
        assert_eq!(counts.warnings, 0, "no warnings may survive promotion");
        assert_eq!(counts.errors, 5, "every former warning counts as an error");

        // Kind is rewritten on the diagnostics themselves (printing
        // reads `kind` directly, not the counts).
        assert!(
            summary
                .pass1_failures
                .iter()
                .chain(&summary.pass2_failures)
                .flat_map(|f| &f.diagnostics)
                .chain(&summary.project_diagnostics)
                .chain(summary.outputs.iter().flat_map(|o| o.diagnostics()))
                .all(|d| d.kind == DiagnosticKind::Error)
        );
    }

    fn file_diagnostics(diagnostics: Vec<DiagnosticMessage>) -> FileDiagnostics {
        FileDiagnostics {
            input: PathBuf::from("doc.qmd"),
            diagnostics,
            source_context: quarto_source_map::SourceContext::new(),
        }
    }

    /// Dry-run Pass-1 warnings (bd-render-dry-run-dyiq7d08) are a fifth
    /// diagnostic source: counted by kind, Info / Note ignored.
    #[test]
    fn diagnostic_counts_include_dry_run_pass1_diagnostics() {
        let summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            pass1_diagnostics: vec![
                file_diagnostics(vec![
                    DiagnosticMessage::warning("w1"),
                    DiagnosticMessage::info("i"),
                ]),
                file_diagnostics(vec![
                    DiagnosticMessage::warning("w2"),
                    DiagnosticMessage::error("e"),
                ]),
            ],
            ..Default::default()
        };
        assert_eq!(
            summary.diagnostic_counts(),
            DiagnosticCounts {
                errors: 1,
                warnings: 2
            }
        );
    }

    /// `--strict` reaches the dry-run Pass-1 warnings through the same
    /// single promotion seam as every other source.
    #[test]
    fn promote_warnings_covers_dry_run_pass1_diagnostics() {
        let mut summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            pass1_diagnostics: vec![file_diagnostics(vec![
                DiagnosticMessage::warning("w"),
                DiagnosticMessage::info("i"),
            ])],
            ..Default::default()
        };
        summary.promote_warnings_to_errors();
        let kinds: Vec<DiagnosticKind> = summary.pass1_diagnostics[0]
            .diagnostics
            .iter()
            .map(|d| d.kind)
            .collect();
        assert_eq!(kinds, vec![DiagnosticKind::Error, DiagnosticKind::Info]);
        assert_eq!(
            summary.diagnostic_counts(),
            DiagnosticCounts {
                errors: 1,
                warnings: 0
            }
        );
    }

    #[test]
    fn promote_warnings_leaves_info_and_note_alone() {
        let mut summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary {
            outputs: vec![output_with(vec![
                DiagnosticMessage::info("i"),
                DiagnosticMessage::new(DiagnosticKind::Note, "n"),
                DiagnosticMessage::warning("w"),
            ])],
            ..Default::default()
        };
        summary.promote_warnings_to_errors();

        let kinds: Vec<DiagnosticKind> = summary.outputs[0]
            .diagnostics()
            .iter()
            .map(|d| d.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                DiagnosticKind::Info,
                DiagnosticKind::Note,
                DiagnosticKind::Error
            ]
        );
    }

    #[test]
    fn promote_warnings_on_clean_summary_is_a_no_op() {
        let mut summary: ProjectRenderSummary<StubOutput> = ProjectRenderSummary::default();
        summary.promote_warnings_to_errors();
        assert!(summary.diagnostic_counts().is_empty());
    }

    #[test]
    fn factory_dispatches_by_kind() {
        let make = |kind: ProjectKind| ProjectContext {
            dir: PathBuf::from("/p"),
            config: crate::project::ProjectConfig {
                project_kind: kind,
                ..Default::default()
            },
            is_single_file: false,
            files: Vec::new(),
            output_dir: PathBuf::from("/p"),

            ..Default::default()
        };
        assert_eq!(
            project_type_for(&make(ProjectKind::Default)).kind(),
            ProjectKind::Default
        );
        assert_eq!(
            project_type_for(&make(ProjectKind::Website)).kind(),
            ProjectKind::Website
        );
        // Book has a real ProjectType; Manuscript still falls back to
        // Default for Phase 1.
        assert_eq!(
            project_type_for(&make(ProjectKind::Book)).kind(),
            ProjectKind::Book
        );
        assert_eq!(
            project_type_for(&make(ProjectKind::Manuscript)).kind(),
            ProjectKind::Default
        );
    }
}
