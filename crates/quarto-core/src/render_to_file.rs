/*
 * render_to_file.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * High-level render orchestration that writes output to files.
 */

//! High-level render-to-file orchestration.
//!
//! This module provides the complete render pipeline that:
//! 1. Reads input document
//! 2. Creates output directory and resources (CSS, etc.)
//! 3. Runs the render pipeline
//! 4. Writes output files
//!
//! This is the function that both the CLI and test infrastructure use,
//! ensuring consistent behavior across all render paths.
//!
//! # Simple Usage
//!
//! For simple cases (single file, auto-discover project):
//!
//! ```ignore
//! use quarto_core::render_to_file::{render_to_file, RenderToFileOptions};
//! use quarto_system_runtime::NativeRuntime;
//! use std::sync::Arc;
//!
//! let runtime = Arc::new(NativeRuntime::new());
//! let options = RenderToFileOptions::default();
//!
//! let result = render_to_file(
//!     Path::new("document.qmd"),
//!     "html",
//!     &options,
//!     runtime,
//! )?;
//! ```
//!
//! # Advanced Usage (CLI)
//!
//! For multi-file projects where you want to discover once and render many:
//!
//! ```ignore
//! use quarto_core::render_to_file::{render_document_to_file, RenderToFileOptions};
//! use quarto_core::project::ProjectContext;
//!
//! // Discover project once
//! let project = ProjectContext::discover(&input_path, &runtime)?;
//!
//! // Render each document
//! for doc in &project.files {
//!     let result = render_document_to_file(
//!         &doc.input,
//!         "html",
//!         &options,
//!         Some(&project),
//!         runtime.clone(),
//!     )?;
//! }
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::debug;

use quarto_system_runtime::SystemRuntime;

use crate::Result;
use crate::artifact::{ArtifactScope, ArtifactStore};
use crate::artifact_flush::{enqueue_artifacts, route_drained_project_artifacts};
use crate::error::QuartoError;
use crate::format::{Format, FormatIdentifier};
use crate::output_sink::{OutputSink, OutputSinkError};
use crate::pipeline::{
    HtmlRenderConfig, RenderOutput, render_qmd_to_html, render_qmd_to_pandoc_with_captures,
};
use crate::project::index::ProjectIndex;
use crate::project::orchestrator::project_type_for;
use crate::project::{DocumentInfo, ProjectContext};
use crate::render::{BinaryDependencies, RenderContext};
use crate::resource_resolver::ResourceResolverContext;
use crate::resources;

/// Which artifact a caller asks a compile-capable format to produce
/// (epic E8; generalized from the typst-only option by TeX epic plan 1.7).
/// Today typst is the only format that consumes it. Unset (`None` on
/// [`RenderToFileOptions::requested_artifact`]) keeps `q2 render` semantics:
/// `output-ext` decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestedArtifact {
    /// Compile to a PDF whatever `output-ext` says (the browser's
    /// `typst-pdf` never refuses).
    Pdf,
    /// Write the typst source and skip the compile: `output-ext`, or
    /// `typ` when unset or `pdf`. A literal `output-ext: typst` is kept.
    Source,
}

/// Options for rendering a document to a file.
#[derive(Debug, Clone, Default)]
pub struct RenderToFileOptions {
    /// Explicit output path. If None, derived from input path.
    pub output_path: Option<PathBuf>,
    /// Directory *this page* is written to. If None, the project's output
    /// directory mirroring the input's subdirectory (see
    /// `apply_project_output_dir_to_options`), or beside the input.
    ///
    /// This is a per-page directory, never a site root: it is not
    /// consulted for support files, logos, listings or project resources,
    /// which all resolve against `ProjectContext::output_dir`. To move a
    /// whole render (`q2 render --output-dir`), discover the project with
    /// `ProjectContext::discover_with_output_dir` instead (GH #1438).
    pub output_dir: Option<PathBuf>,
    /// Suppress informational messages (logging).
    pub quiet: bool,
    /// Replay engine captures loaded from a trace file (bd-45yw,
    /// extended to a sequence by bd-5yff4).
    ///
    /// When non-empty, the render substitutes a
    /// [`crate::engine::ReplayEngine`] for each recorded engine
    /// (one capture per engine, in execution order) in the
    /// pipeline's registry. Activated out-of-band by the
    /// orchestrator/CLI (`--replay <trace>` / `QUARTO_REPLAY=...`);
    /// the document under investigation does not need to know.
    pub replay_captures: Vec<quarto_trace::EngineCapture>,

    /// Direct override for the engine registry the pipeline uses
    /// (bd-45yw, primarily for tests).
    ///
    /// When `Some`, takes precedence over `replay_captures`: the
    /// caller hands the pipeline an arbitrary registry. Tests use
    /// this seam to register probe engines that capture the QMD
    /// `EngineExecutionStage` hands to `execute()` (so a replay
    /// trace can be fabricated against the real pipeline rather
    /// than a synthetic context). Production callers should prefer
    /// `replay_captures`.
    pub engine_registry_override: Option<std::sync::Arc<crate::engine::EngineRegistry>>,
    /// Which documents may execute code (bd-sl79jjiq). Default `All`;
    /// `q2 preview --static` narrows it to the pages being viewed.
    pub execution_policy: crate::engine::ExecutionPolicy,
    /// Who the render is for (bd-2hy80x1j). Default `Reading` (`q2
    /// render`, publish); authoring views — `q2 preview --static` and
    /// the preview server's native routes — set `Authoring`, which shows
    /// every draft as `visible` (see `project::drafts`). Applied by
    /// `ProjectPipeline::new`.
    pub audience: crate::project::drafts::RenderAudience,

    /// Resolved attribution mode (CLI override merged with YAML).
    /// `Some(AttributionMode::Git)` installs a [`GitBlameProvider`]
    /// on the outer `RenderContext`; `Some(AttributionMode::Off)` or
    /// `None` leaves the provider slot empty so the unflagged code
    /// path is taken.
    ///
    /// [`GitBlameProvider`]: crate::attribution::GitBlameProvider
    pub attribution: Option<crate::attribution::AttributionMode>,

    /// Client-built attribution transport JSON (hub-client's
    /// `attributionJsonFor`: Automerge history and hub identities), as the
    /// preview routes receive it. Installs a [`PreBuiltAttributionProvider`]
    /// and takes precedence over `attribution`. A `String` rather than the
    /// provider so the options stay `Debug`. `None` (the default) changes
    /// nothing.
    ///
    /// [`PreBuiltAttributionProvider`]: crate::attribution::PreBuiltAttributionProvider
    pub attribution_json: Option<String>,

    /// This document's book chapter seed (book-projects P4): the
    /// chapter number / appendix flag the crossref index transform
    /// seeds its section counter from and the crossref render transform
    /// composes chapter-local display numbers with. `None` (the
    /// default) for every non-book render — the context gets no seed
    /// and behaves exactly as before. Set per-chapter by the book
    /// orchestration via the renderer's `chapter_seeds` map.
    pub chapter_seed: Option<crate::render::ChapterSeed>,

    /// Render these bytes as the document's source instead of reading
    /// `input_path` (pandoc-wasm H4b: the preview server renders the
    /// editor's current text, which can be ahead of the disk copy). The
    /// path still anchors project discovery and relative resources, and
    /// nothing is written back. `None` (the default) reads the file.
    pub source_override: Option<Vec<u8>>,

    /// Kill the native child processes (typst, pandoc) when this is
    /// cancelled. `None` (the default) never cancels.
    pub cancellation: Option<crate::stage::Cancellation>,

    /// Wall-clock limit for each native child process (typst, pandoc).
    /// `None` (the default) never times out, so `q2 render` lets a long
    /// run finish.
    pub child_deadline: Option<std::time::Duration>,
    /// Budget for one whole TeX compile (engines and tools together); `None` is unbounded.
    pub tex_deadline: Option<std::time::Duration>,
    /// A preview render: the TeX compile ignores `keep-tex` and `latex-output-dir`, because the
    /// server owns where a preview writes (D33). `latex-clean` is still honored.
    pub tex_preview: bool,
    /// Receives the TeX compile's progress reports (the preview's progress endpoint, plan 8.3);
    /// `None` keeps the logging sink of `q2 render`. Native only: the crate's `Event` is not
    /// compiled for wasm.
    #[cfg(not(target_arch = "wasm32"))]
    pub tex_progress: Option<crate::stage::stages::TexProgressSink>,
    /// Which TeX settings a document may choose (plan 8.4, D34): permissive for `q2 render`,
    /// shared for a `--share` preview. Native only, as `tex_progress` is.
    #[cfg(not(target_arch = "wasm32"))]
    pub tex_policy: crate::stage::stages::TexPolicy,

    /// Directory holding materialized capture outputs (plots) that the
    /// pandoc writers should be able to find, as an extra
    /// `--resource-path` entry next to the source directory (epic E10).
    /// `None` (the default) adds nothing; Plan 6 fills it.
    pub capture_materialize_dir: Option<PathBuf>,

    /// Typst only: force a PDF or the typst source regardless of
    /// `output-ext` (epic E8). `None` (the default) leaves `q2 render`
    /// unchanged. Ignored for other formats.
    pub requested_artifact: Option<RequestedArtifact>,

    /// Server-recorded engine captures spliced into the AST in place of
    /// running engines (epic E10); only the Pandoc-hybrid leg (typst,
    /// docx, ...) uses them. Their plot files are written into
    /// `capture_materialize_dir`, never beside the source. Empty (the
    /// default) splices nothing.
    pub captures: crate::pandoc_request::captures::CapturePayload,

    /// Per-render overlay (file overrides and runtime metadata; FR12).
    /// Data for whoever creates the render's runtime: the creator calls
    /// [`RenderOverlay::apply`] once, before project discovery.
    /// `ProjectPipeline::new`, `render_to_file` and
    /// `render_document_to_file` never read it, so nothing wraps twice.
    /// `None` (the default) changes nothing.
    pub overlay: Option<Arc<crate::overlay_runtime::RenderOverlay>>,

    /// How `execute: record-sources` is read (OPR-6): the command declaration (default and
    /// allowed values) and, for a render guests can reach, the host's ceiling. The list itself
    /// is read per document, inside the render, by OPR-5's early reader. There is no option to
    /// set it: the key and `-M` do.
    pub record_sources: crate::record::RenderRecordSources,
}

/// Result of rendering a document to a file.
#[derive(Debug)]
pub struct RenderToFileResult {
    /// Path to the input file this result was rendered from, as the
    /// caller passed it. Carried so the render summary can attribute
    /// per-page diagnostics to their page when coalescing repeated
    /// emissions (bd-mg3ckvp7; the missing piece bd-9hlja recorded).
    pub input_path: PathBuf,
    /// Path to the output file.
    pub output_path: PathBuf,
    /// Path to the resources directory (e.g., `document_files/`).
    pub resources_dir: PathBuf,
    /// The full render output including HTML and diagnostics.
    pub render_output: RenderOutput,
    /// Per-document resource report (`bd-o8pr` Phase 2). Contains
    /// engine-emitted (and Phase 3+ Lua-filter-emitted) supporting
    /// files. Drained by the project orchestrator after the per-doc
    /// render completes; resolved against the project root and
    /// merged with the static-channel list before the copy step.
    /// Empty for renders that produced no engine/filter resources.
    pub resource_report: crate::project_resources::DocumentResourceReport,
    /// Engine cells left unexecuted and shown as source: counted only on
    /// the Pandoc-hybrid leg under [`crate::engine::ExecutionPolicy::None`]
    /// (the preview routes), `0` otherwise.
    pub unexecuted_cells: usize,
}

/// Render a QMD document to a file (simple API).
///
/// This is the simplest entry point for rendering documents. It automatically
/// discovers the project context and handles all setup.
///
/// For multi-file projects where you want to discover once and render many files,
/// use [`render_document_to_file`] instead.
///
/// # Arguments
///
/// * `input_path` - Path to the input QMD file
/// * `format` - Output format name (e.g., "html")
/// * `options` - Render options
/// * `runtime` - System runtime for file operations
///
/// # Returns
///
/// Returns the render result with output path and diagnostics.
#[cfg(not(target_arch = "wasm32"))]
pub fn render_to_file(
    input_path: &Path,
    format: &str,
    options: &RenderToFileOptions,
    runtime: Arc<dyn SystemRuntime>,
) -> Result<RenderToFileResult> {
    // Standalone: pass `None` for project_artifacts so the
    // function flushes Project-scoped artifacts via the resolver.
    // The caller passed an explicit format string, so it must take
    // precedence over project and document format declarations.
    render_document_to_file(
        input_path,
        format,
        options,
        None,
        runtime,
        None,
        None,
        Some(format),
    )
}

/// Render a QMD document to a file (advanced API).
///
/// This function accepts an optional pre-discovered `ProjectContext`, which is
/// useful when rendering multiple files in a project - you discover once and
/// render many times without re-discovering for each file.
///
/// # Arguments
///
/// * `input_path` - Path to the input QMD file
/// * `format` - Output format name (e.g., "html")
/// * `options` - Render options
/// * `project` - Optional pre-discovered project context. If None, discovers automatically.
/// * `runtime` - System runtime for file operations
///
/// # Returns
///
/// Returns the render result with output path and diagnostics.
///
/// # Errors
///
/// Returns an error if:
/// - The input file cannot be read
/// - Project discovery fails (when project is None)
/// - Resource writing fails
/// - The render pipeline fails
/// - The output file cannot be written
#[cfg(not(target_arch = "wasm32"))]
pub fn render_document_to_file(
    input_path: &Path,
    format: &str,
    options: &RenderToFileOptions,
    project: Option<&ProjectContext>,
    runtime: Arc<dyn SystemRuntime>,
    project_index: Option<Arc<ProjectIndex>>,
    project_artifacts: Option<&mut ArtifactStore>,
    format_override: Option<&str>,
) -> Result<RenderToFileResult> {
    debug!("Rendering: {}", input_path.display());

    // Canonicalize the input defensively. `ProjectContext::discover`
    // canonicalizes internally, so a symlinked input path (macOS
    // `/var/folders` → `/private/var/folders` tempdirs) would
    // otherwise put the derived `output_path` and the project's roots
    // on different spellings of the same directory — and
    // `page_url_for`'s pathdiff then emits `../..`-laden URLs that
    // escape the site (surfaced by Case B of
    // bd-root-relative-paths-design-fc5pvkcv, which routed image
    // targets through pathdiff for the first time). Idempotent for
    // already-canonical callers like the CLI; on error (runtime
    // without canonicalization, nonexistent path) keep the caller's
    // spelling — `file_read` below reports the real problem.
    let canonical_input = runtime.canonicalize(input_path).ok();
    let input_path = canonical_input.as_deref().unwrap_or(input_path);

    // Read input file
    let input_bytes = match options.source_override.clone() {
        Some(bytes) => bytes,
        None => runtime.file_read(input_path).map_err(|e| {
            QuartoError::other(format!(
                "Failed to read input file {}: {}",
                input_path.display(),
                e
            ))
        })?,
    };

    // Use provided project or discover
    let discovered_project;
    let project = match project {
        Some(p) => p,
        None => {
            discovered_project = ProjectContext::discover(input_path, runtime.as_ref())?;
            &discovered_project
        }
    };

    // Per-document format resolution (epic FR1-FR4, F3a): the resolver reads
    // the same layers the merge stage does (project, `_metadata.yml` chain,
    // this document's front matter, runtime) and applies Quarto 1's
    // key-list rule. `format_override` is the requested format (`--to`, or
    // the project format the orchestrator decided once for a whole-book
    // render); it wins over every declaration. `format` is the caller's
    // default for a document no layer gives a format. The document layer is
    // read from `input_bytes`, the same bytes the render uses, so an
    // editor-buffer render and its format cannot disagree.
    let resolved_format = crate::format_resolution::resolve_document_format(
        project,
        input_path,
        std::str::from_utf8(&input_bytes).ok(),
        &crate::format_resolution::ScopeRequest::chapter(),
        format_override,
        runtime.as_ref(),
    )
    .key_or(format)
    .to_string();
    let format: &str = &resolved_format;

    // Discover this document's extensions once (plan 3.1a, G2): from the document's own
    // directory up to the project root. The same list serves early resolution below and
    // the pipeline (`ctx.shared_extensions`), so nothing scans `_extensions/` again.
    let discovered_extensions = Arc::new(crate::extension::discover_document_extensions(
        input_path,
        project,
        runtime.as_ref(),
    ));

    // Determine output paths. If the options don't specify an
    // explicit output path / dir, fall back to the project's
    // `output-dir` (e.g. websites render into `_site/`). Single-file
    // and default-kind projects leave `output_dir == dir`, preserving
    // the pre-Phase-1 "beside the input" behavior.
    let effective_options = apply_project_output_dir_to_options(options, project, input_path);
    // `output-ext` (Q1 semantics): for typst, `pdf` (the default) means
    // compile; any other value is literal and means "pandoc output only".
    // Resolved once, here, so path computation and the stages agree.
    // The TeX family reads `output-ext`, `pdf-engine` and `latex-auto-mk` from the document and
    // the project (plan 2.2's early settings), so the dispatch that picks the route, the writer
    // and the output extension sees what the document asked for (plan 6.5a).
    let tex_early = tex_early_settings(
        &input_bytes,
        project,
        runtime.as_ref(),
        input_path,
        format,
        options.requested_artifact,
        Some(&discovered_extensions.extensions),
    );
    let output_ext = match &tex_early {
        Some(early) => early.output_ext.clone(),
        None => typst_output_ext(
            &input_bytes,
            project,
            runtime.as_ref(),
            input_path,
            format,
            options.requested_artifact,
            Some(&discovered_extensions.extensions),
        ),
    };
    let (output_path, output_dir, output_stem) = determine_output_paths_with_ext(
        input_path,
        format,
        output_ext.as_deref(),
        &effective_options,
        runtime.as_ref(),
    )?;

    // Create output directory
    runtime.dir_create(&output_dir, true).map_err(|e| {
        QuartoError::other(format!(
            "Failed to create output directory {}: {}",
            output_dir.display(),
            e
        ))
    })?;

    // Prepare resource directory (creates {stem}_files/ but does not write CSS)
    let resource_paths =
        resources::prepare_html_resources(&output_dir, &output_stem, runtime.as_ref())?;

    // Set up render context
    let mut render_format = match &tex_early {
        Some(early) => {
            Format::resolve(format, early).map_err(|e| QuartoError::other(e.to_string()))?
        }
        None => format_from_name(format)?,
    };
    if let Some(ext) = &output_ext {
        render_format.output_extension = ext.clone();
    }
    // P7-foundation Task 3: the Pandoc-hybrid leg's `PandocWriteStage`
    // writes its output file directly at `ctx.output_path()`, whose
    // top priority is `document.output` (see `StageContext::output_path`)
    // — unlike the HTML leg, which writes via `OutputSink` using the
    // `output_path` computed above and never consults `ctx.output_path()`
    // for the actual write. Native (HTML/revealjs) renders leave
    // `document.output` unset, preserving byte-identical behavior.
    let doc_info = if render_format.identifier.is_native() {
        DocumentInfo::from_path(input_path)
    } else {
        DocumentInfo::from_path(input_path).with_output(&output_path)
    };
    // Discover binaries from the runtime so the git path (used by
    // `GitBlameProvider`) is populated alongside pandoc/typst/etc.
    let binaries = BinaryDependencies::discover(runtime.as_ref());
    let mut ctx = RenderContext::new(project, &doc_info, &render_format, &binaries);
    ctx.shared_extensions = Some(discovered_extensions.clone());
    // Book mode (P4): a per-chapter seed rides the options into the
    // context, where the crossref index/render transforms consume it.
    // `None` for non-book renders — no change to their behavior.
    if let Some(seed) = options.chapter_seed {
        ctx = ctx.with_chapter_seed(seed);
    }
    if let Some(index) = project_index {
        ctx.project_index = Some(index);
    }
    // Install the attribution provider when the CLI/YAML resolved
    // mode is `Git`. `Off` and `None` leave the slot empty, which is
    // the unflagged default code path.
    if matches!(
        options.attribution,
        Some(crate::attribution::AttributionMode::Git)
    ) {
        ctx.attribution_provider = Some(std::sync::Arc::new(
            crate::attribution::GitBlameProvider::new(),
        ));
    }
    // A client-built payload wins over git blame: the hub's Automerge
    // history is the authorship the editor shows.
    if let Some(json) = &options.attribution_json {
        ctx.attribution_provider = Some(std::sync::Arc::new(
            crate::attribution::PreBuiltAttributionProvider::new(json.clone()),
        ));
    }

    // Phase 5: build a scope-aware resolver from the doc's
    // output location and the project's lib dir. Single-doc /
    // default projects pass `lib_dir == ""` so Project-scope
    // artifacts resolve under the per-page resource dir
    // (preserving pre-Phase-5 byte-identical behavior). Website
    // projects pass `lib_dir == "site_libs"` so Project-scope
    // artifacts resolve under `{output_dir}/site_libs/`.
    let project_type = project_type_for(project);
    //
    // Pandoc-written binary formats and typst (epic P2-D1) are the
    // exception: their output may sit outside the source tree (a temp
    // or `.quarto/preview-out/` request directory), so the rewrite is
    // computed against the *source* location instead of the project's
    // output directory (see `source_mirroring_resolver`).
    let resolver = source_mirroring_resolver(
        &render_format,
        project,
        input_path,
        &output_path,
        &project_type.lib_dir(),
        &output_stem,
    )
    .unwrap_or_else(|| {
        // `project.output_dir` already reflects `q2 render --output-dir`
        // (applied at discovery, `ProjectContext::discover_with_output_dir`),
        // so it is the one site root the `OutputSink` accepts writes under
        // (GH #1133, GH #1438).
        ResourceResolverContext::website(
            &project.output_dir,
            &output_path,
            project_type.lib_dir(),
            &output_stem,
        )
        .keeping_parent_refs(project.is_single_file_beside_source(input_path, &output_path))
    });
    // Phase 6: make the same resolver available to AST transforms
    // via `RenderContext::resource_resolver` so the body-link
    // rewriter (`LinkRewriteTransform`) can compute page-relative
    // URLs the same way Phase 5's `ApplyTemplateStage` does for
    // shared assets.
    ctx.resource_resolver = Some(resolver.clone());
    let mut config = HtmlRenderConfig::with_resolver(resolver.clone());
    // bd-45yw / bd-5yff4: pick the engine registry the pipeline will
    // use. engine_registry_override takes precedence (tests / probe
    // engines). Otherwise replay_captures (one per recorded engine)
    // build the registry. Otherwise the pipeline builds its own default
    // registry.
    if let Some(reg) = options.engine_registry_override.clone() {
        config.engine_registry = Some(reg);
    } else if !options.replay_captures.is_empty() {
        config.engine_registry = Some(std::sync::Arc::new(
            crate::engine::EngineRegistry::with_replay_many(options.replay_captures.clone()),
        ));
    }

    // P7-foundation Task 3: route a Pandoc(fmt) profile (docx, pptx, ...)
    // through `render_qmd_to_pandoc` instead of the HTML pipeline.
    // `render_qmd_to_html` sets `ctx.engine_registry_override` from
    // `config.engine_registry` internally; the Pandoc leg has no
    // `HtmlRenderConfig`, so that assignment is replicated here for
    // both branches — a Pandoc render still executes code cells and
    // must honor the same engine-registry override / replay-capture
    // seam as the HTML leg.
    ctx.engine_registry_override = config.engine_registry.clone();
    // Same two-branch replication for the execution policy
    // (bd-sl79jjiq): both legs run `EngineExecutionStage`.
    config.execution_policy = options.execution_policy.clone();
    ctx.execution_policy = options.execution_policy.clone();
    ctx.cancellation = options.cancellation.clone();
    ctx.child_deadline = options.child_deadline;
    ctx.tex_deadline = options.tex_deadline;
    ctx.tex_preview = options.tex_preview;
    #[cfg(not(target_arch = "wasm32"))]
    {
        ctx.tex_progress = options.tex_progress.clone();
        ctx.tex_policy = options.tex_policy.clone();
    }
    ctx.capture_materialize_dir = options.capture_materialize_dir.clone();

    // OPR-6: read `execute: record-sources` for this document. A fresh record is spliced and the
    // engine never starts for it; a document no source supplies (and with no `engine` to fall
    // back on) is left inert. A payload the caller already carries (the preview server's hub
    // captures) wins: nothing is read then.
    let mut record_notes: Vec<quarto_error_reporting::DiagnosticMessage> = Vec::new();
    let mut spliced_record: Option<Arc<crate::record::Record>> = None;
    let mut record_no_engine = false;
    if options.captures.is_empty() {
        let target_format = render_format.identifier.to_string();
        let selection = pollster::block_on(crate::record::select_render_record(
            crate::record::SelectInputs {
                project,
                abs_path: input_path,
                runtime: &runtime,
                config: &options.record_sources,
                target_format: &target_format,
                engine_allowed: options.execution_policy.allows(input_path),
                replay: !options.replay_captures.is_empty(),
                registry: options.engine_registry_override.clone(),
            },
        ))
        .map_err(QuartoError::other)?;
        record_notes = selection.diagnostics;
        record_no_engine = selection.no_engine;
        if let Some(record) = selection.record {
            config = config.with_record(record.clone());
            spliced_record = Some(record);
        }
        if record_no_engine {
            // The skip guard: the engine stage would otherwise still resolve the engine from
            // metadata after the splice replaced its cells, and could start it.
            config.execution_policy = crate::engine::ExecutionPolicy::None;
            ctx.execution_policy = crate::engine::ExecutionPolicy::None;
        }
    }

    // Run the render pipeline
    let mut render_output = if render_format.identifier.is_native() {
        pollster::block_on(render_qmd_to_html(
            &input_bytes,
            &input_path.to_string_lossy(),
            &mut ctx,
            &config,
            runtime.clone(),
        ))?
    } else {
        let (rendered, diagnostics) = pollster::block_on(render_qmd_to_pandoc_with_captures(
            &input_bytes,
            &input_path.to_string_lossy(),
            &mut ctx,
            runtime.clone(),
            match &spliced_record {
                Some(record) => {
                    crate::pandoc_request::captures::CapturePayload::Record(record.clone())
                }
                None => options.captures.clone(),
            },
        ))?;
        // Finding 3's decision (see `render_qmd_to_pandoc`'s doc comment):
        // no binary bytes travel through `content` — `PandocWriteStage`
        // already wrote `rendered.output_path` (== `output_path` above,
        // via `doc_info.output`) directly. `html` stays empty so the
        // `sink.write` below is skipped for this branch, rather than
        // overwriting the file pandoc just wrote with zero bytes.
        RenderOutput {
            html: String::new(),
            diagnostics,
            source_context: rendered.source_context,
            execution_skipped: ctx.execution_skipped,
        }
    };

    if record_no_engine {
        // The record (or the warning above) already said what happened to the code cells; the
        // engine stage's "execution skipped" flag would report them a second time.
        render_output.execution_skipped = false;
        ctx.execution_skipped = false;
    }
    render_output.diagnostics.extend(record_notes);

    finalize_rendered_output(
        input_path,
        output_path,
        resource_paths.resource_dir,
        render_output,
        &mut ctx,
        &resolver,
        project_type.as_ref(),
        project_artifacts,
        &runtime,
        render_format.identifier.is_native(),
    )
}

/// Flush artifacts, resource copies, and (for native/HTML formats) the
/// rendered content itself through the shared [`OutputSink`], then
/// assemble the [`RenderToFileResult`].
///
/// Extracted from [`render_document_to_file`] (book-projects P2) so the
/// book single-file-merge driver — which builds its own `RenderContext`
/// and drives its own pipeline dispatch (`run_pipeline_from_ast` over a
/// merged multi-chapter document, not `render_qmd_to_html`/
/// `render_qmd_to_pandoc` over one document's raw bytes) — can reuse
/// exactly this tail instead of duplicating the sink/artifact-routing
/// dance. Pure Extract Method: the existing single-document caller's
/// behavior is unchanged.
///
/// `is_native` mirrors `render_format.identifier.is_native()`: `true`
/// writes `render_output.html` through the sink (the HTML leg);
/// `false` skips it because the Pandoc-hybrid leg's `PandocWriteStage`
/// already wrote `output_path` directly (P7-foundation Task 3, Finding 3).
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn finalize_rendered_output(
    input_path: &Path,
    output_path: PathBuf,
    resources_dir: PathBuf,
    mut render_output: RenderOutput,
    ctx: &mut RenderContext<'_>,
    resolver: &ResourceResolverContext,
    project_type: &dyn crate::project::orchestrator::ProjectType,
    project_artifacts: Option<&mut ArtifactStore>,
    runtime: &Arc<dyn SystemRuntime>,
    is_native: bool,
) -> Result<RenderToFileResult> {
    // bd-cfl67: one sink per render owns every destructive write.
    // Construct it from the resolver's declared output roots so
    // any escape (e.g. an absolute artifact path that bypassed
    // `scope_root.join`) is refused before the disk is touched.
    let mut sink = OutputSink::new(resolver.allowed_output_roots())
        .with_copy_ledger(ctx.project.copy_ledger.clone());

    // Phase 5: enqueue Page-scoped artifacts at their per-doc
    // locations. Project-scoped artifacts are drained out of the
    // per-doc store and either:
    // - merged into the orchestrator's project-wide artifact
    //   accumulator (when running under a project type that has
    //   a shared lib dir, e.g. websites), so
    //   `WebsiteProjectType::post_render` can flush them once
    //   for the whole project; OR
    // - flushed in-place via the resolver (otherwise — either
    //   no orchestrator is involved, or the orchestrator's
    //   project type has no shared lib dir, e.g. default
    //   single-doc / loose-directory projects).
    enqueue_artifacts(&ctx.artifacts, resolver, ArtifactScope::Page, &mut sink)?;
    let drained = ctx.artifacts.drain_project_scoped();

    // Shared with both Pass-2 renderers (bd-gdhk). Project-scope
    // artifacts either accumulate for a once-per-project flush, or —
    // for `lib_dir == ""` / standalone calls — enqueue into this
    // render's sink, where the resolver routes them under
    // `{stem}_files/` (pre-Phase-5 layout).
    let has_shared_lib = !project_type.lib_dir().is_empty();
    route_drained_project_artifacts(
        drained,
        project_artifacts,
        has_shared_lib,
        resolver,
        &mut sink,
        input_path,
    )?;

    // Drain user-resource copy intents (images etc. collected by
    // `ResourceCollectorTransform`) into the sink. The sink will
    // skip ops whose src and dest canonicalize equal — the common
    // single-doc case where output_dir == input_dir and the
    // resource is already where the HTML expects it.
    //
    // bd-bxrkxblx: a referenced resource whose *source* is missing is
    // a user-content problem — emit a `Q-5-6` warning (located at the
    // reference) and skip it, rather than aborting the render on the
    // ENOENT at flush. Genuine flush-time copy faults (permission,
    // disk full) become the `Q-5-7` error below.
    let resource_copies = std::mem::take(&mut ctx.resource_copies);
    let copy_warnings = crate::resource_copy_diagnostics::enqueue_resource_copies(
        resource_copies,
        &mut sink,
        runtime.as_ref(),
    )?;
    render_output.diagnostics.extend(copy_warnings);

    // Output HTML also goes through the sink so the whole render's
    // destructive output is validated and committed atomically.
    //
    // P7-foundation Task 3: skipped for the Pandoc leg. `PandocWriteStage`
    // already wrote `output_path` directly (`render_output.html` is
    // empty for that branch, per Finding 3) — enqueuing it here would
    // overwrite the real pandoc output with a zero-byte file.
    if is_native {
        sink.write(output_path.clone(), render_output.html.as_bytes().to_vec())
            .map_err(QuartoError::from)?;
    }

    // Distinguish a resource-copy fault (the bytes the user referenced
    // couldn't be placed — Q-5-7) from any other destructive write in
    // the sink (HTML output, artifact dir creation), which keep their
    // existing error path.
    sink.flush(runtime.as_ref()).map_err(|e| match &e {
        OutputSinkError::Copy { .. } => crate::resource_copy_diagnostics::copy_failure_error(&e),
        _ => QuartoError::from(e),
    })?;

    debug!("Output: {}", output_path.display());

    let resource_report = std::mem::take(&mut ctx.resource_report);
    let unexecuted_cells = ctx.unexecuted_cells;
    Ok(RenderToFileResult {
        input_path: input_path.to_path_buf(),
        output_path,
        resources_dir,
        render_output,
        resource_report,
        unexecuted_cells,
    })
}

/// Resolver for formats whose written output is consumed relative to the
/// *source* rather than served from the project output directory
/// (docx, odt, epub, pptx, typst; epic P2-D1; the TeX family on route Ours, plan 3.8), when the output is not
/// [`ProjectContext::output_in_place`](crate::project::ProjectContext::output_in_place).
///
/// `LinkRewriteTransform` rewrites every image target relative to the
/// output page. With the stock resolver (`site_root = project.output_dir`,
/// `page_output = <output file>`) that is only right when the page is
/// flushed into the project output directory; a render into an
/// arbitrary directory produces hrefs that climb out of that directory
/// to a wrong place.
///
/// - Pandoc binary formats: `site_root = project.dir` and `page_output`
///   mirrors the source path under the project, so every rewritten
///   href is correct relative to the source (pandoc resolves it from
///   `--resource-path <doc dir>`) whatever the project type.
/// - typst: the `.typ` is compiled where it is written, so `page_output`
///   stays the real output file and only `site_root` moves to `project.dir`:
///   hrefs climb from the output directory to the source file.
/// - TeX route Ours: as the Pandoc binary formats (the `.tex` is written beside the
///   source and the engine runs there).
///
/// `None` for every other format (html, revealjs, gfm, ...) and for
/// in-place renders: their hrefs keep the stock resolver.
#[cfg(not(target_arch = "wasm32"))]
fn source_mirroring_resolver(
    format: &crate::format::Format,
    project: &crate::project::ProjectContext,
    input_path: &Path,
    output_path: &Path,
    lib_dir: &str,
    output_stem: &str,
) -> Option<ResourceResolverContext> {
    use crate::format::FormatIdentifier as F;
    if project.output_in_place(input_path, output_path) {
        return None;
    }
    match format.identifier {
        F::Docx | F::Odt | F::Epub | F::Pptx => {
            // Mirror the source under the project; `with_extension` keeps
            // the stem so the page directory equals the source directory.
            let mirror = input_path.with_extension("out");
            Some(ResourceResolverContext::website(
                &project.dir,
                mirror,
                lib_dir,
                output_stem,
            ))
        }
        F::Typst => Some(ResourceResolverContext::website(
            &project.dir,
            output_path,
            lib_dir,
            output_stem,
        )),
        // The TeX family, route Ours (D43): the `.tex` is written beside the source and the
        // engine runs there, so references must be source-relative, like the Pandoc binary
        // formats, not climbed from the output directory like typst. Route None and route
        // Pandoc keep the stock resolver.
        _ if format.tex_route() == Some(crate::tex_dispatch::TexRoute::Ours) => {
            let mirror = input_path.with_extension("out");
            Some(ResourceResolverContext::website(
                &project.dir,
                mirror,
                lib_dir,
                output_stem,
            ))
        }
        _ => None,
    }
}

/// When `options` has no explicit `output_path` / `output_dir`, fall
/// back to the project's output dir so e.g. `_site/index.html` is
/// produced rather than `index.html` beside the input.
///
/// Preserves the input's subdirectory under `project_dir` so
/// `docs/api.qmd` in a website project renders to `_site/docs/api.html`.
///
/// `pub(crate)`: book-projects P2's single-file-merge driver reuses this
/// (and [`determine_output_paths`] below) against a synthetic input path
/// carrying the book's own output stem, rather than duplicating the
/// output-dir-fallback policy.
pub(crate) fn apply_project_output_dir_to_options(
    options: &RenderToFileOptions,
    project: &ProjectContext,
    input_path: &Path,
) -> RenderToFileOptions {
    if options.output_path.is_some() || options.output_dir.is_some() {
        return options.clone();
    }
    if project.output_dir == project.dir {
        return options.clone();
    }
    let relative = input_path
        .strip_prefix(&project.dir)
        .ok()
        .and_then(|r| r.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let resolved = project.output_dir.join(relative);
    let mut next = options.clone();
    next.output_dir = Some(resolved);
    next
}

/// Determine output paths from input path and options.
///
/// `pub(crate)`: see [`apply_project_output_dir_to_options`].
pub(crate) fn determine_output_paths(
    input_path: &Path,
    format: &str,
    options: &RenderToFileOptions,
    runtime: &dyn SystemRuntime,
) -> Result<(PathBuf, PathBuf, String)> {
    determine_output_paths_with_ext(input_path, format, None, options, runtime)
}

/// [`determine_output_paths`] with a resolved `output-ext` that replaces the
/// format's default extension (see [`crate::output_ext`]).
pub(crate) fn determine_output_paths_with_ext(
    input_path: &Path,
    format: &str,
    extension_override: Option<&str>,
    options: &RenderToFileOptions,
    runtime: &dyn SystemRuntime,
) -> Result<(PathBuf, PathBuf, String)> {
    // Determine file extension using the base format (strips extension prefix).
    // P7-foundation Task 3: this used to re-derive the extension via its own
    // match on `identifier.as_str()`, which never knew about `Pptx` (or
    // `Epub`/`Gfm`/`CommonMark`) and silently fell back to `"html"` for
    // every format it didn't list — reachable only once a non-native format
    // reached this far, which nothing did before Task 3 relaxed the CLI
    // gate. `output_extension_for` (`format.rs`) is the single source of
    // truth for every `FormatIdentifier` variant; `render_format` already
    // carries its result, so reuse it instead of duplicating the mapping.
    let render_format = Format::resolve(format, &crate::early::EarlySettings::default())
        .unwrap_or_else(|_| Format::html());
    let extension =
        extension_override.map_or_else(|| render_format.output_extension.clone(), str::to_string);

    // Get input stem
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| QuartoError::other("Could not determine input filename stem"))?
        .to_string();

    // Determine output path
    let output_path = if let Some(ref explicit_path) = options.output_path {
        explicit_path.clone()
    } else {
        let base_dir = options
            .output_dir
            .clone()
            .or_else(|| input_path.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));

        base_dir.join(format!("{}.{}", stem, extension))
    };

    // Refuse an output that lands on the input itself — rendering
    // would silently replace the source with its own output
    // (bd-6d2wj4zp D7). Reachable via `--output <input>` today, and
    // the guard also covers any future md-output format whose
    // default `foo.md` → `foo.md` collides. An explicit output can
    // name the input through another spelling (`sub/..`, or plain vs
    // `\\?\` on Windows), so canonical forms are compared too. An
    // output that collides with the input exists, so canonicalize
    // succeeds exactly when it matters; the lexical check covers
    // runtimes that cannot canonicalize.
    let same_file = || match (
        runtime.canonicalize(&output_path),
        runtime.canonicalize(input_path),
    ) {
        (Ok(output), Ok(input)) => output == input,
        _ => false,
    };
    if output_path == input_path || same_file() {
        return Err(QuartoError::other(format!(
            "Refusing to render {}: the output path would overwrite the input \
             file itself. Pass a different `--output` / `output-file`, or let \
             the output extension differ from the source's.",
            input_path.display()
        )));
    }

    // Determine output directory
    let output_dir = output_path
        .parent()
        .map_or_else(|| PathBuf::from("."), |p| p.to_path_buf());

    // Get output stem (may differ from input stem if explicit output path given)
    let output_stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&stem)
        .to_string();

    Ok((output_path, output_dir, output_stem))
}

/// The `output-ext` override for a typst or HTML render, `None` for every other
/// format (LaTeX's `output-ext` is the latex epic's job) or when unset.
///
/// `target` (epic E8) overrides what the document asks for: `Pdf` always
/// compiles; `Source` never compiles (an explicit `output-ext: pdf` also
/// becomes `typ`, which would otherwise select the compile recipe).
fn typst_output_ext(
    input_bytes: &[u8],
    project: &ProjectContext,
    runtime: &dyn SystemRuntime,
    input_path: &Path,
    format: &str,
    target: Option<RequestedArtifact>,
    extensions: Option<&[crate::extension::Extension]>,
) -> Option<String> {
    let render_format = Format::resolve(format, &crate::early::EarlySettings::default()).ok()?;
    // Typst, plus HTML so an extension's `html` format can set `output-ext` (plan 3.2, G2).
    let is_html = render_format.identifier == FormatIdentifier::Html;
    if render_format.identifier != FormatIdentifier::Typst && !is_html {
        return None;
    }
    if !is_html && target == Some(RequestedArtifact::Pdf) {
        return Some(crate::output_ext::TYPST_COMPILE_EXT.to_string());
    }
    let content = std::str::from_utf8(input_bytes).ok()?;
    let ext = crate::early::resolve(
        Some(crate::early::DocumentLocation {
            project,
            runtime,
            path: input_path,
        }),
        content,
        Some(&render_format.target_format),
        extensions,
    )
    .output_ext;
    if is_html {
        return ext;
    }
    if target == Some(RequestedArtifact::Source) {
        return Some(match ext {
            Some(e) if !crate::output_ext::is_typst_compile_ext(Some(&e)) => e,
            _ => "typ".to_string(),
        });
    }
    ext
}

/// The early settings of a TeX-family render, `None` for every other format.
fn tex_early_settings(
    input_bytes: &[u8],
    project: &ProjectContext,
    runtime: &dyn SystemRuntime,
    input_path: &Path,
    format: &str,
    target: Option<RequestedArtifact>,
    extensions: Option<&[crate::extension::Extension]>,
) -> Option<crate::early::EarlySettings> {
    let render_format = Format::resolve(format, &crate::early::EarlySettings::default()).ok()?;
    if !crate::tex_dispatch::is_tex_family(render_format.identifier) {
        return None;
    }
    let content = std::str::from_utf8(input_bytes).unwrap_or_default();
    let mut early = crate::early::resolve(
        Some(crate::early::DocumentLocation {
            project,
            runtime,
            path: input_path,
        }),
        content,
        Some(&render_format.target_format),
        extensions,
    );
    // The requested artifact wins over what the document asks for (plan 8.1): a PDF is built
    // whatever `output-ext` says.
    if target == Some(RequestedArtifact::Pdf) {
        early.output_ext = Some(crate::output_ext::TYPST_COMPILE_EXT.to_string());
    }
    Some(early)
}

/// Convert a format name to a Format instance.
fn format_from_name(name: &str) -> Result<Format> {
    Format::resolve(name, &crate::early::EarlySettings::default())
        .map_err(|e| QuartoError::other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_system_runtime::NativeRuntime;
    use std::fs;
    use tempfile::TempDir;

    /// Characterization of `typst_output_ext` (plan 1.1): typst-only, the
    /// `target` override, project layers, and the non-typst `None`.
    #[test]
    fn typst_output_ext_characterization() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::write(
            root.join("_quarto.yml"),
            "project:\n  type: default\nformat:\n  typst:\n    output-ext: proj\n",
        )
        .unwrap();
        let runtime = NativeRuntime::new();
        let project = ProjectContext::discover(&root, &runtime).unwrap();
        let doc = root.join("doc.qmd");
        let ext = |content: &str, format: &str, target: Option<RequestedArtifact>| {
            typst_output_ext(
                content.as_bytes(),
                &project,
                &runtime,
                &doc,
                format,
                target,
                None,
            )
        };
        // Project layer applies; the document overrides it.
        assert_eq!(ext("", "typst", None).as_deref(), Some("proj"));
        assert_eq!(
            ext("---\noutput-ext: typ\n---\n", "typst", None).as_deref(),
            Some("typ")
        );
        // Only typst reads it, even when a layer sets it for another format.
        // HTML reads `output-ext` too (plan 3.2: an extension's `html` format sets it, as in
        // Quarto 1); formats outside typst and HTML still ignore it.
        assert_eq!(
            ext("---\noutput-ext: typ\n---\n", "html", None).as_deref(),
            Some("typ")
        );
        assert_eq!(ext("---\noutput-ext: typ\n---\n", "pdf", None), None);
        // `target` overrides what the document asks for.
        assert_eq!(
            ext(
                "---\noutput-ext: typ\n---\n",
                "typst",
                Some(RequestedArtifact::Pdf)
            )
            .as_deref(),
            Some("pdf")
        );
        assert_eq!(
            ext(
                "---\noutput-ext: pdf\n---\n",
                "typst",
                Some(RequestedArtifact::Source)
            )
            .as_deref(),
            Some("typ")
        );
        assert_eq!(
            ext(
                "---\noutput-ext: foo\n---\n",
                "typst",
                Some(RequestedArtifact::Source)
            )
            .as_deref(),
            Some("foo")
        );
    }

    /// Plan 8.1: the requested artifact forces a TeX PDF whatever `output-ext` says, and
    /// leaves every other setting alone.
    #[test]
    fn a_requested_pdf_overrides_a_tex_output_ext() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::write(root.join("_quarto.yml"), "project:\n  type: default\n").unwrap();
        let runtime = NativeRuntime::new();
        let project = ProjectContext::discover(&root, &runtime).unwrap();
        let doc = root.join("doc.qmd");
        let content = b"---\nformat:\n  pdf:\n    output-ext: tex\n    pdf-engine: xelatex\n---\n";
        let early = |target| {
            tex_early_settings(content, &project, &runtime, &doc, "pdf", target, None).unwrap()
        };
        assert_eq!(early(None).output_ext.as_deref(), Some("tex"));
        let forced = early(Some(RequestedArtifact::Pdf));
        assert_eq!(forced.output_ext.as_deref(), Some("pdf"));
        assert_eq!(forced.pdf_engine.as_deref(), Some("xelatex"));
        // Not a TeX format: no early settings at all.
        assert!(
            tex_early_settings(content, &project, &runtime, &doc, "html", None, None).is_none()
        );
    }

    #[test]
    fn test_determine_output_paths_default() {
        let input = Path::new("/project/doc.qmd");
        let options = RenderToFileOptions::default();

        let (output, dir, stem) =
            determine_output_paths(input, "html", &options, &NativeRuntime::new()).unwrap();

        assert_eq!(output, PathBuf::from("/project/doc.html"));
        assert_eq!(dir, PathBuf::from("/project"));
        assert_eq!(stem, "doc");
    }

    /// bd-6d2wj4zp D7: a computed output that lands on the input
    /// itself must refuse, not silently destroy the source. Reachable
    /// today via `--output <input>`; will also guard the future
    /// `foo.md` + `format: gfm` default (`foo.md` → `foo.md`).
    #[test]
    fn output_equal_to_input_is_refused() {
        let input = Path::new("/project/notes.md");
        let options = RenderToFileOptions {
            output_path: Some(PathBuf::from("/project/notes.md")),
            ..Default::default()
        };
        let err = determine_output_paths(input, "html", &options, &NativeRuntime::new())
            .expect_err("output == input must be an error");
        let text = format!("{err}");
        assert!(
            text.contains("overwrite"),
            "error should say it would overwrite the input: {text}"
        );
    }

    #[test]
    fn test_determine_output_paths_explicit_output() {
        let input = Path::new("/project/doc.qmd");
        let options = RenderToFileOptions {
            output_path: Some(PathBuf::from("/out/custom.html")),
            ..Default::default()
        };

        let (output, dir, stem) =
            determine_output_paths(input, "html", &options, &NativeRuntime::new()).unwrap();

        assert_eq!(output, PathBuf::from("/out/custom.html"));
        assert_eq!(dir, PathBuf::from("/out"));
        assert_eq!(stem, "custom");
    }

    #[test]
    fn test_determine_output_paths_output_dir() {
        let input = Path::new("/project/doc.qmd");
        let options = RenderToFileOptions {
            output_dir: Some(PathBuf::from("/out")),
            ..Default::default()
        };

        let (output, dir, stem) =
            determine_output_paths(input, "html", &options, &NativeRuntime::new()).unwrap();

        assert_eq!(output, PathBuf::from("/out/doc.html"));
        assert_eq!(dir, PathBuf::from("/out"));
        assert_eq!(stem, "doc");
    }

    /// bd-9ez3ngt1: `reference-location` set in YAML front matter must be
    /// honored end-to-end. In document-metadata context a bare YAML string is
    /// parsed as markdown and stored as `ConfigValueKind::PandocInlines`, so
    /// the transform's `meta.get("reference-location").as_str()` returned
    /// `None` and silently fell back to the `document` default. With
    /// `as_plain_text()` the value resolves, so `reference-location: margin`
    /// produces a `margin-note` reference and NO document footnotes section.
    #[test]
    fn test_render_to_file_honors_margin_reference_location() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("margin.qmd");

        fs::write(
            &input_path,
            "---\nformat: html\nreference-location: margin\n---\nRef.^[the body]\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let options = RenderToFileOptions::default();

        let result = render_to_file(&input_path, "html", &options, runtime).unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains("margin-note"),
            "expected margin-note class for reference-location: margin; got:\n{html}"
        );
        assert!(
            !html.contains("doc-endnotes"),
            "margin mode must NOT emit a document footnotes section; got:\n{html}"
        );
    }

    // ── bd-y89ihf0i: front-matter string options must resolve through
    //    `as_plain_text()` ───────────────────────────────────────────────
    //
    // Each option below is a user-authored metadata string that, in
    // document-metadata context, is parsed as markdown and stored as
    // `ConfigValueKind::PandocInlines`. Reading it with `as_str()` returns
    // `None`, so the feature is silently dropped. These end-to-end tests write
    // the option as a bare front-matter string and assert the rendered HTML
    // reflects it. They FAIL on `as_str()` and PASS on `as_plain_text()`.

    /// `license: <string>` (bare) must produce the appendix "Reuse" section.
    /// With `as_str()` the bare value is `PandocInlines`, so
    /// `create_license_section` drops the section entirely.
    #[test]
    fn test_render_to_file_honors_license_string() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("license.qmd");
        fs::write(
            &input_path,
            "---\nformat: html\nlicense: CC BY-SA 4.0\n---\nBody.\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let result = render_to_file(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime,
        )
        .unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains("quarto-reuse"),
            "expected a quarto-reuse license section for bare `license:` string; got:\n{html}"
        );
        assert!(
            html.contains(
                r#"<a href="https://creativecommons.org/licenses/by-sa/4.0/" rel="license">CC BY-SA 4.0</a>"#
            ),
            "expected a link to the license in output; got:\n{html}"
        );
    }

    /// `license:` with a nested `text:` bare string must resolve.
    #[test]
    fn test_render_to_file_honors_license_nested_text() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("license_nested.qmd");
        fs::write(
            &input_path,
            "---\nformat: html\nlicense:\n  text: My Custom Reuse Terms\n---\nBody.\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let result = render_to_file(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime,
        )
        .unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains("My Custom Reuse Terms"),
            "expected nested license.text in output; got:\n{html}"
        );
    }

    /// A license object's `url:` becomes a link after its text (GH #1727).
    #[test]
    fn test_render_to_file_links_license_url() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("license_url.qmd");
        fs::write(
            &input_path,
            "---\nformat: html\nlicense:\n  text: \"Custom licence\"\n  url: https://example.org/licence\n---\nBody.\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let result = render_to_file(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime,
        )
        .unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains(
                r#"Custom licence<a href="https://example.org/licence" rel="license">(View License)</a>"#
            ),
            "expected a link to license.url in output; got:\n{html}"
        );
    }

    /// `copyright: <string>` (bare) must produce the appendix "Copyright" section.
    #[test]
    fn test_render_to_file_honors_copyright_string() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("copyright.qmd");
        fs::write(
            &input_path,
            "---\nformat: html\ncopyright: Copyright 2026 ACME Corp\n---\nBody.\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let result = render_to_file(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime,
        )
        .unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains("quarto-copyright"),
            "expected a quarto-copyright section for bare `copyright:` string; got:\n{html}"
        );
        assert!(
            html.contains("Copyright 2026 ACME Corp"),
            "expected the copyright text in output; got:\n{html}"
        );
    }

    /// `citation:` with a nested `url:` bare string must produce the
    /// "For attribution" citation link.
    #[test]
    fn test_render_to_file_honors_citation_url() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("citation.qmd");
        fs::write(
            &input_path,
            "---\nformat: html\ncitation:\n  url: https://example.com/cite\n---\nBody.\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let result = render_to_file(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime,
        )
        .unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains("For attribution"),
            "expected the citation-url attribution text; got:\n{html}"
        );
        assert!(
            html.contains("example.com/cite"),
            "expected the citation url in output; got:\n{html}"
        );
    }

    /// `appendix-style: plain` (bare) must set the appendix container class to
    /// `plain`. A user `::: {.appendix}` div forces a container regardless of
    /// other metadata. With `as_str()` the bare value falls back to the
    /// `default` style.
    #[test]
    fn test_render_to_file_honors_appendix_style_plain() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("appendix_style.qmd");
        fs::write(
            &input_path,
            "---\nformat: html\nappendix-style: plain\n---\nBody.\n\n::: {.appendix}\nExtra material.\n:::\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let result = render_to_file(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime,
        )
        .unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains("quarto-appendix"),
            "expected an appendix container; got:\n{html}"
        );
        assert!(
            html.contains(r#"id="quarto-appendix" class="plain""#)
                || html.contains(r#"class="plain" id="quarto-appendix""#),
            "expected appendix container with class `plain` for bare `appendix-style: plain`; got:\n{html}"
        );
    }

    /// `toc: auto` (bare string) must trigger TOC generation. With `as_str()`
    /// the bare value is `PandocInlines`, so the `== Some("auto")` comparison
    /// fails and no TOC is generated.
    #[test]
    fn test_render_to_file_honors_toc_auto_string() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("toc_auto.qmd");
        fs::write(
            &input_path,
            "---\nformat: html\ntoc: auto\n---\nIntro.\n\n## A Section\n\nText.\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let result = render_to_file(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime,
        )
        .unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains("nav-link"),
            "expected a generated TOC (nav-link) for `toc: auto`; got:\n{html}"
        );
    }

    /// `toc-title: <string>` (bare) must appear as the TOC heading. With
    /// `as_str()` the bare value is `PandocInlines`, so it falls back to the
    /// default "Table of Contents".
    #[test]
    fn test_render_to_file_honors_toc_title() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("toc_title.qmd");
        fs::write(
            &input_path,
            "---\nformat: html\ntoc: true\ntoc-title: My Custom Contents\n---\nIntro.\n\n## A Section\n\nText.\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let result = render_to_file(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime,
        )
        .unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        assert!(
            html.contains("My Custom Contents"),
            "expected the custom toc-title in output; got:\n{html}"
        );
        assert!(
            !html.contains("Table of Contents"),
            "custom toc-title must replace the default; got:\n{html}"
        );
    }

    #[test]
    fn test_render_to_file_creates_output() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("test.qmd");

        // Create a minimal QMD file
        fs::write(
            &input_path,
            r#"---
title: Test
---

Hello world.
"#,
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let options = RenderToFileOptions::default();

        let result = render_to_file(&input_path, "html", &options, runtime).unwrap();

        // Check output file was created
        assert!(result.output_path.exists());
        assert!(result.output_path.ends_with("test.html"));

        // Check resources directory was created
        assert!(result.resources_dir.exists());
        assert!(result.resources_dir.ends_with("test_files"));

        // Check HTML contains expected content
        let html = fs::read_to_string(&result.output_path).unwrap();
        assert!(html.contains("Hello world"));
        assert!(html.contains("<title>"));
    }

    /// bd-po3gn41h: end-to-end check that a named/reference-style
    /// footnote (`[^id]` reference + a `::: ^id … :::` block definition)
    /// resolves through the real `q2 render` file path. This drives
    /// `render_to_file`, the exact entry point the native CLI pass-2
    /// renderer uses (`project/pass2_renderer.rs` -> `render_document_to_file`).
    ///
    /// Before the fix, the body kept an empty
    /// `<span class="quarto-note-reference" data-reference-id="bk">` and
    /// the definition's text ("Note.") was dropped with no footnotes
    /// section emitted.
    #[test]
    fn test_render_to_file_resolves_named_footnote_reference() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("named-fn.qmd");

        fs::write(
            &input_path,
            "---\nformat: html\n---\nRef.[^bk]\n\n::: ^bk\nNote.\n:::\n",
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let options = RenderToFileOptions::default();

        let result = render_to_file(&input_path, "html", &options, runtime).unwrap();
        let html = fs::read_to_string(&result.output_path).unwrap();

        // The footnote reference must resolve to the standard fnref link...
        assert!(
            html.contains("footnote-ref"),
            "expected a footnote-ref link for the resolved [^bk] reference; got:\n{html}"
        );
        // ...and a footnotes section must be emitted carrying the body.
        assert!(
            html.contains("doc-endnotes"),
            "expected a doc-endnotes footnotes section; got:\n{html}"
        );
        assert!(
            html.contains("Note."),
            "expected the definition's text (\"Note.\") in the footnotes section; got:\n{html}"
        );
        // The unresolved lowering span must be gone.
        assert!(
            !html.contains("quarto-note-reference"),
            "the empty quarto-note-reference span should have been resolved away; got:\n{html}"
        );
    }

    #[test]
    fn test_render_to_file_with_theme() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("themed.qmd");

        // Create a QMD file with theme
        fs::write(
            &input_path,
            r#"---
title: Themed Doc
format:
  html:
    theme: cosmo
---

Themed content.
"#,
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());
        let options = RenderToFileOptions::default();

        let result = render_to_file(&input_path, "html", &options, runtime).unwrap();

        // Check CSS was written
        let css_path = result.resources_dir.join("styles.css");
        assert!(css_path.exists());

        let css = fs::read_to_string(&css_path).unwrap();
        assert!(
            css.contains(".btn"),
            "CSS should contain compiled Bootstrap from cosmo theme"
        );
    }

    #[test]
    fn test_render_document_to_file_with_project() {
        let temp = TempDir::new().unwrap();
        let input_path = temp.path().join("doc.qmd");

        fs::write(
            &input_path,
            r#"---
title: Doc
---

Content.
"#,
        )
        .unwrap();

        let runtime = Arc::new(NativeRuntime::new());

        // Pre-discover project
        let project = ProjectContext::discover(&input_path, runtime.as_ref()).unwrap();

        let options = RenderToFileOptions::default();

        // Render with pre-discovered project (standalone call: no
        // project_artifacts accumulator, so the function flushes
        // Project-scoped artifacts via the resolver itself).
        let result = render_document_to_file(
            &input_path,
            "html",
            &options,
            Some(&project),
            runtime,
            None,
            None,
            None,
        )
        .unwrap();

        assert!(result.output_path.exists());
    }

    /// book-projects P5 (plan item 46): the resume leg's write path. The
    /// orchestrator's per-chapter sequence is pause → held struct → resume
    /// via `run_pipeline_from_ast(Finalization..)` → recompute the output
    /// trio (never carried) → `finalize_rendered_output(is_native = true)`.
    /// This test runs exactly that sequence for one chapter against a real
    /// temp dir and asserts a real HTML file lands at the recomputed
    /// `output_path` (pause-harvested decorations included), that the
    /// page-scoped artifact and resource-copy intent a resumed chapter
    /// carries are drained into the output tree, and that the resource
    /// report leaves the context inside the result.
    ///
    /// The "single-shot callers stay byte-identical" half of item 46 needs
    /// no new test: the split landed in P2 as a pure Extract Method
    /// (`render_document_to_file` calls render-then-finalize back-to-back),
    /// and every render since — the whole P2–P4 suite plus e2e — exercised
    /// the split path. Recorded in the plan rather than re-proven here.
    #[test]
    fn resume_finalize_writes_real_html_and_drains_sidebands() {
        let temp = TempDir::new().unwrap();
        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());

        // A fenced code block with a `filename` attribute: the pause side
        // harvests its decoration, the resumed Finalization leg wraps it —
        // proving the written HTML came from the resumed chapter, not a
        // bare single-shot re-render.
        let input_path = temp.path().join("ch1.qmd");
        fs::write(
            &input_path,
            "---\ntitle: Chapter One\n---\n\n# Chapter One\n\n\
             ``` {filename=\"resume-write.rs\"}\nlet x = 1;\n```\n",
        )
        .unwrap();

        let project = ProjectContext {
            dir: temp.path().to_path_buf(),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![DocumentInfo::from_path(&input_path)],
            output_dir: temp.path().to_path_buf(),
            ..Default::default()
        };
        let doc = DocumentInfo::from_path(&input_path);
        let format = Format::html();
        let binaries = BinaryDependencies::new();

        // --- Pause at ..=Navigation (the orchestrator's Pass-2 stop) ---
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        let source = fs::read(&input_path).unwrap();
        let (ast, _diagnostics) = pollster::block_on(crate::pipeline::render_qmd_to_ast_partial(
            source.as_slice(),
            "ch1.qmd",
            &mut ctx,
            runtime.clone(),
            crate::transform::TransformPhase::Navigation,
            crate::pipeline::PartialKind::Native,
        ))
        .unwrap();
        let mut held = crate::pipeline::BookChapterPauseState::extract_from(&mut ctx);

        // --- Recompute, don't carry: the output trio + resolver ---
        let (output_path, output_dir, output_stem) = determine_output_paths(
            &input_path,
            "html",
            &RenderToFileOptions::default(),
            runtime.as_ref(),
        )
        .unwrap();
        runtime.dir_create(&output_dir, true).unwrap();
        let resources_dir = output_dir.join(format!("{output_stem}_files"));
        let project_type = crate::project::orchestrator::project_type_for(&project);
        let resolver = ResourceResolverContext::website(
            &project.output_dir,
            &output_path,
            project_type.lib_dir(),
            &output_stem,
        );

        // --- Resume from Finalization with the sidebands a real chapter
        // carries across the pause ---
        let mut ctx = held.build_context(&project, &doc, &format, &binaries);
        ctx.resource_resolver = Some(resolver.clone());
        ctx.artifacts.store(
            "resume-page-asset",
            crate::artifact::Artifact::from_string("asset-bytes", "text/plain")
                .with_path("resume-asset.txt"),
        );
        let resource_src = temp.path().join("figure.png");
        fs::write(&resource_src, b"png-bytes").unwrap();
        ctx.resource_copies.push(crate::render::ResourceCopyIntent {
            src: resource_src,
            dest: resources_dir.join("figure.png"),
            origin: quarto_source_map::SourceInfo::original(quarto_source_map::FileId(0), 0, 0),
        });

        let (output, _diagnostics) = pollster::block_on(crate::pipeline::run_pipeline_from_ast(
            ast,
            &mut ctx,
            runtime.clone(),
            crate::pipeline::build_html_pipeline_finishing_stages(
                crate::transform::TransformPhase::Finalization,
            ),
        ))
        .unwrap();
        let rendered = output.into_rendered_output().unwrap();

        let render_output = crate::pipeline::RenderOutput {
            html: rendered.content,
            diagnostics: Vec::new(),
            source_context: rendered.source_context,
            execution_skipped: ctx.execution_skipped,
        };

        let result = finalize_rendered_output(
            &input_path,
            output_path.clone(),
            resources_dir.clone(),
            render_output,
            &mut ctx,
            &resolver,
            project_type.as_ref(),
            None,
            &runtime,
            true,
        )
        .unwrap();

        // The recomputed output path holds real chapter HTML.
        let html = fs::read_to_string(&output_path).unwrap();
        assert!(
            html.contains("Chapter One"),
            "resume must write real chapter HTML at the recomputed path"
        );
        assert!(
            html.contains("code-with-filename") && html.contains("resume-write.rs"),
            "the written HTML must reflect the resumed chapter's decoration"
        );

        // Sidebands drained into the output tree: the page-scoped artifact
        // at its resolver route, the resource copy at its intent's dest.
        let asset_disk = resolver.on_disk_path_for(
            crate::artifact::ArtifactScope::Page,
            Path::new("resume-asset.txt"),
        );
        assert!(
            runtime.path_exists(&asset_disk, None).unwrap(),
            "the page-scoped artifact must be flushed into the output tree"
        );
        assert!(
            resources_dir.join("figure.png").exists(),
            "the resource-copy intent must be flushed into the output tree"
        );

        // The resource report left the context inside the result.
        assert!(ctx.resource_report.entries.is_empty());
        assert_eq!(result.output_path, output_path);
    }

    /// Plan 3.8 (D43): the source-mirroring resolver keys on the TeX route, not the `Pdf`
    /// identifier. Route Ours with the output away from the source mirrors the source path (the
    /// docx branch); route None and route Pandoc, and any in-place output, keep the stock
    /// resolver.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn source_mirroring_resolver_follows_the_tex_route() {
        use crate::tex_dispatch::TexRoute;
        let project = crate::project::ProjectContext {
            dir: PathBuf::from("/project"),
            output_dir: PathBuf::from("/project/_site"),
            ..Default::default()
        };
        let input = Path::new("/project/deep/doc.qmd");
        let away = Path::new("/elsewhere/doc.tex");
        let in_place = Path::new("/project/_site/deep/doc.tex");
        let resolve = |format: &crate::format::Format, output: &Path| {
            source_mirroring_resolver(format, &project, input, output, "site_libs", "doc")
        };

        let ours = crate::format::Format::latex_with_route(TexRoute::Ours);
        let resolver = resolve(&ours, away).expect("route Ours mirrors the source");
        assert_eq!(
            resolver.page_dir(),
            Path::new("/project/deep"),
            "page directory equals the source directory, like the docx branch"
        );
        assert!(
            resolve(&ours, in_place).is_none(),
            "in place: the stock resolver is right"
        );

        for route in [TexRoute::None, TexRoute::Pandoc] {
            let format = crate::format::Format::latex_with_route(route);
            assert!(resolve(&format, away).is_none(), "{route:?}");
        }
        let bare = crate::format::Format::from_format_string("latex").unwrap();
        assert!(resolve(&bare, away).is_none(), "no attached target");
    }

    /// Typst keeps its own branch: `page_output` stays the real output file.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn source_mirroring_resolver_typst_is_unchanged() {
        let project = crate::project::ProjectContext {
            dir: PathBuf::from("/project"),
            output_dir: PathBuf::from("/project/_site"),
            ..Default::default()
        };
        let format =
            crate::format::Format::resolve("typst", &crate::early::EarlySettings::default())
                .unwrap();
        let resolver = source_mirroring_resolver(
            &format,
            &project,
            Path::new("/project/deep/doc.qmd"),
            Path::new("/elsewhere/doc.pdf"),
            "site_libs",
            "doc",
        )
        .expect("typst mirrors");
        assert_eq!(resolver.page_dir(), Path::new("/elsewhere"));
    }
}
