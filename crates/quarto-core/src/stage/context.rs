/*
 * stage/context.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Stage execution context (the "activation frame" pattern).
 */

//! Stage execution context.
//!
//! The [`StageContext`] is the owned context passed to all pipeline stages.
//! It uses an "activation frame" pattern - all data is owned rather than
//! borrowed, eliminating lifetime complexity in async code.
//!
//! This design:
//! - Works cleanly with async (no lifetime complexity in futures)
//! - Supports potential task spawning for parallelization
//! - Allows stages to clone what they need without lifetime constraints

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use quarto_error_reporting::DiagnosticMessage;
use quarto_system_runtime::SystemRuntime;

use super::cancellation::Cancellation;
use super::data::PandocIncludes;
use super::error::PipelineError;
use super::observer::{NoopObserver, PipelineObserver};
use crate::artifact::ArtifactStore;
use crate::crossref::{CrossrefIndex, RefTypeRegistry};
use crate::engine::{EngineRegistry, resolution::EngineResolution};
use crate::extension::Extension;
use crate::format::Format;
use crate::project::index::ProjectIndex;
use crate::project::{DocumentInfo, ProjectContext};
use crate::resource_resolver::ResourceResolverContext;

/// Owned context passed to all pipeline stages.
///
/// This is the "activation frame" for stage execution - it contains
/// all the data a stage needs without lifetime parameters, making it
/// work cleanly with async and potential parallelization.
///
/// # Design Notes
///
/// The context is designed to be:
/// - **Owned**: No lifetime parameters, all data is either owned or `Arc`
/// - **Mutable**: Stages can modify artifacts and diagnostics
/// - **Observable**: Stages can emit events through the observer
/// - **Cancellable**: Long-running stages can check for cancellation
pub struct StageContext {
    // === Immutable shared data ===
    /// System runtime (filesystem, env, subprocesses).
    ///
    /// This is `Arc` for potential task spawning.
    pub runtime: Arc<dyn SystemRuntime>,

    // === Owned data (no lifetime complexity) ===
    /// Target format for this render
    pub format: Format,

    /// Project context (configuration, paths)
    pub project: ProjectContext,

    /// Information about the document being rendered
    pub document: DocumentInfo,

    /// Temporary directory for this pipeline run, created lazily on
    /// first [`temp_dir`](Self::temp_dir) access (bd-tky36).
    ///
    /// Most documents (pure markdown — no execution engine) never need
    /// it: the engine-execution stage's "nothing to run" fast path
    /// returns before touching it. Creating it eagerly in
    /// [`new`](Self::new) cost a per-document `mkdir` (~3% of a website
    /// render) and leaked the directory. Holding it in a `OnceLock`
    /// preserves `StageContext: Send + Sync` (`PathBuf` is both).
    temp_dir: std::sync::OnceLock<PathBuf>,

    /// Owns the directory the lazy path of [`temp_dir`](Self::temp_dir)
    /// created, so it is removed when this context drops (after the last
    /// stage ran). Empty for a caller-owned path seeded by
    /// [`with_temp_dir`](Self::with_temp_dir), which the caller cleans up.
    owned_temp_dir: std::sync::OnceLock<quarto_system_runtime::TempDir>,

    /// Extensions discovered for this document
    pub extensions: Vec<Extension>,

    /// Extensions whose manifest failed to load (each also has a Q-16-1
    /// startup diagnostic). A `format:` that names one gets the "installed
    /// but failed to load" wording of Q-16-14 instead of "not installed".
    pub failed_extensions: Vec<crate::extension::FailedExtension>,

    /// The diagnostics extension discovery produced (Q-16-1), already copied into
    /// `diagnostics`; kept so [`with_extensions`](Self::with_extensions) can replace them.
    extension_diagnostics: Vec<DiagnosticMessage>,

    /// Project variables from `_variables.yml` (project root), parsed as
    /// document metadata so markdown values render as markdown. `None` for
    /// single-file renders (Q1 parity: `var` is project-scoped) or when the
    /// file does not exist.
    pub variables: Option<quarto_pandoc_types::ConfigValue>,

    /// Project environment variables from `_environment` files
    /// (`_environment` + `_environment.local`; profile variants once
    /// bd-ev8mk1rp lands). File-defined values only — q2 never mutates
    /// the process environment, and consumers must check the real
    /// environment first so it always wins (see
    /// [`crate::project::environment`]). Empty for single-file renders
    /// (Q1 parity: env files are project-scoped).
    pub project_env: hashlink::LinkedHashMap<String, String>,

    /// The environment Lua filters and shortcodes see through
    /// `os.getenv`, taken once here — on the thread that builds the
    /// context, before any script runs — by
    /// [`crate::project::environment::snapshot_environment`] (GH #939).
    /// Shared with the per-document `LuaOptions` by `Arc`.
    pub env_snapshot: Arc<crate::project::environment::EnvSnapshot>,

    // === Mutable state ===
    /// Artifact store for dependencies and intermediates
    pub artifacts: ArtifactStore,

    /// Text includes to inject into the output document.
    ///
    /// Populated by engine execution (knitr/jupyter), shortcode resolution,
    /// and Lua filters via `quarto.doc.include_text()`.
    pub includes: PandocIncludes,

    /// Diagnostics (warnings, errors, info) collected during execution
    pub diagnostics: Vec<DiagnosticMessage>,

    /// Per-code suppression policy declared in `diagnostics:` metadata.
    ///
    /// Resolved by `MetadataMergeStage` (the first point at which
    /// project + directory + document layers have been merged) and applied
    /// by [`run_pipeline`](crate::pipeline::run_pipeline) to
    /// [`Self::diagnostics`] just before it returns — the single point every
    /// per-document diagnostic passes through, for every frontend. Empty by
    /// default, in which case application is a no-op.
    /// See [`crate::diagnostic_policy`] (bd-lone-bracket-diagnostic-mxu41qbt).
    pub diagnostic_policy: crate::diagnostic_policy::DiagnosticPolicy,

    /// The `language:` value of each metadata layer that sets one, lowest
    /// precedence first, flattened and path-adjusted like the merge input.
    /// Set by `MetadataMergeStage` and taken by `LanguageResolveStage`: the
    /// merged value can't be used, because a map in one layer replaces a file
    /// path in a lower layer before the file is loaded (GH #1568).
    pub language_layers: Vec<quarto_pandoc_types::ConfigValue>,

    /// Ref-type registry: built-in + `crossref.custom` + promised-id prefixes.
    ///
    /// Populated by `PreEngineSugaringStage` after metadata merge and before
    /// engine execution. Frozen thereafter. See design plan D7.
    pub ref_type_registry: Option<RefTypeRegistry>,

    /// Per-document crossref index.
    ///
    /// Populated incrementally by transforms in the crossref phase of
    /// `AstTransformsStage` and consumed by later transforms and back-end
    /// renderers. Bridged to/from `RenderContext` by `AstTransformsStage`.
    pub crossref_index: Option<CrossrefIndex>,

    /// This document's book chapter seed (book-projects P4): chapter
    /// number + appendix flag, consumed by the crossref index/render
    /// transforms (`None` for every non-book render). Bridged one-way
    /// from [`crate::render::RenderContext::chapter_seed`] — read-only
    /// input to transforms, never mutated, so nothing restores it.
    pub chapter_seed: Option<crate::render::ChapterSeed>,

    /// Project-wide crossref registry (book-projects P5): the merged
    /// multi-file-book index that
    /// [`crate::transforms::CrossChapterCrossrefResolveTransform`] consults
    /// for `@ref`s no single chapter defines (`None` for every non-book
    /// render). Bridged one-way from
    /// [`crate::render::RenderContext::cross_chapter_crossref_registry`] —
    /// read-only input, never mutated, so nothing restores it.
    pub cross_chapter_crossref_registry:
        Option<std::sync::Arc<crate::crossref::project_index::ProjectCrossrefIndex>>,

    /// Per-document resource report (`bd-o8pr`). Engine stages and
    /// (Phase 3) Lua-filter post-drain push raw paths into this; the
    /// orchestrator drains it after Pass-2 render and resolves
    /// against the project root. Static-channel resources go through
    /// a different path (the profile + project config), so this
    /// holds only engine + filter contributions.
    pub resource_report: crate::project_resources::DocumentResourceReport,

    /// Files Lua filters registered with `quarto.doc.add_format_resource` (plan 5.4). The
    /// TeX compile puts their directories on the input path, after the shared-host cap.
    pub filter_format_resources: Vec<std::path::PathBuf>,

    /// User-resource copy intents ([`crate::render::ResourceCopyIntent`])
    /// collected by AST transforms — currently
    /// [`crate::transforms::ResourceCollectorTransform`]. Bridged
    /// to/from the inner `RenderContext::resource_copies` by
    /// [`crate::stage::stages::AstTransformsStage`], then drained
    /// into the per-render [`crate::output_sink::OutputSink`] by
    /// the outer renderer (`render_document_to_file` /
    /// `RenderToHtmlRenderer` / `RenderToPreviewAstRenderer`).
    ///
    /// See bd-cfl67 for why this lives parallel to `artifacts`
    /// rather than inside it.
    pub resource_copies: Vec<crate::render::ResourceCopyIntent>,

    /// Entries `LinkResourceDiscoveryTransform` appended to
    /// `meta.resources` (bd-twfep08m). Bridged out of the inner
    /// `RenderContext` by `AstTransformsStage`; read by
    /// `ResourceReportStage` to attribute the post-filter survivors.
    pub discovered_resources: Vec<String>,

    // === Observation & Control ===
    /// Observer for tracing, progress reporting, and WASM callbacks
    pub observer: Arc<dyn PipelineObserver>,

    /// Cancellation token for graceful shutdown (Ctrl+C)
    pub cancellation: Cancellation,

    /// Wall-clock limit for each native child process a stage starts
    /// (typst, pandoc). `None` is unbounded. Copied from
    /// `RenderContext::child_deadline` by `run_pipeline`.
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

    /// Project-wide index of Pass-1 [`DocumentProfile`]s.
    ///
    /// Populated by
    /// [`ProjectPipeline::pass_two`](crate::project::orchestrator::ProjectPipeline)
    /// before each file's Pass-2 run. `None` for standalone renders
    /// and for Pass-1 runs themselves. Phase-1 does not read this
    /// anywhere; Phase-2+ stages (sidebar generate, cross-doc link
    /// rewriting) consume it.
    ///
    /// [`DocumentProfile`]: crate::document_profile::DocumentProfile
    pub project_index: Option<Arc<ProjectIndex>>,

    /// Engine resolution artifact for this document, stashed by
    /// `EngineExecutionStage` at the top of its `run` method.
    ///
    /// `None` before `EngineExecutionStage` runs (Pass-1 stages, pure-markdown
    /// documents, stages that execute before engine execution). Mirrors how
    /// `project_index` is stashed from outside the stage.
    ///
    /// Consumed by future stages that need the per-language ownership map
    /// (e.g. Pass-1 profile lift, `DocumentProfile` extension) without
    /// re-running the resolver.
    pub engine_resolution: Option<EngineResolution>,

    /// This document's Pass-1 [`DocumentProfile`], stashed by
    /// `UnwrapProfileStage` as it hands the AST back to downstream
    /// stages (bd-0rsk07il). `None` until that stage runs — and for
    /// Pass-1 head pipelines, which stop at the `AtProfile` bundle
    /// and never reach the unwrap (the orchestrator holds the profile
    /// itself there).
    ///
    /// `run_pipeline` bridges it back to
    /// `RenderContext::document_profile`, where response builders
    /// (the WASM `RenderResponse` comment summary; future native
    /// consumers) read it without re-parsing the document.
    ///
    /// [`DocumentProfile`]: crate::document_profile::DocumentProfile
    pub document_profile: Option<crate::document_profile::DocumentProfile>,

    /// Engine registry for this render — carried from `project.registry`.
    /// Shared via Arc so clones across pipeline stages are cheap.
    ///
    /// The engine registry comes from `project.registry` (built once at
    /// project construction in Task 7b); per-document format/filter extension
    /// discovery stays separate (handled by `discover_extensions` above).
    ///
    /// `run_pipeline` may replace this with an override supplied via
    /// `RenderContext.engine_registry_override` (e.g. a `ReplayEngine`
    /// registry for testing, set from `HtmlRenderConfig.engine_registry`).
    pub registry: Arc<EngineRegistry>,

    /// Which documents may execute code (bd-sl79jjiq); threaded from
    /// `RenderContext::execution_policy` by `run_pipeline`. Consulted by
    /// `EngineExecutionStage` after engine resolution.
    pub execution_policy: crate::engine::ExecutionPolicy,

    /// Extra pandoc `--resource-path` entry for materialized capture
    /// plots; threaded from `RenderContext::capture_materialize_dir`.
    pub capture_materialize_dir: Option<PathBuf>,

    /// Set by `EngineExecutionStage` when the policy excluded this
    /// document although it resolved to a code-executing engine.
    pub execution_skipped: bool,

    /// Set by `SourceConversionStage` (Task 10) when an engine claims a
    /// non-QMD file; consumed by `resolve_engines` (Task 9) to
    /// short-circuit to the single claiming engine. `None` for `.qmd`.
    pub claimed_engine_name: Option<String>,

    /// Conversion provenance stashed by `ParseDocumentStage` (Plan 7c
    /// seam 2) so `run_pipeline`'s StageError arm can rebuild a
    /// `SourceContext` that resolves diagnostics against the converted
    /// buffer, the original file, and any per-cell virtual files. `None`
    /// unless the document was engine-converted. Mirrors
    /// `claimed_engine_name`'s stash pattern.
    pub conversion_stash: Option<crate::stage::ConversionStash>,

    /// Per-page scope-aware resolver for HTML asset URLs and
    /// cross-document body links.
    ///
    /// Populated by the top-level render entry points
    /// ([`crate::render_to_file::render_document_to_file`] for the
    /// CLI; the equivalent setup in `wasm-quarto-hub-client` for
    /// the browser). Threaded through to the inner
    /// [`RenderContext`](crate::render::RenderContext) inside
    /// [`AstTransformsStage`](crate::stage::stages::AstTransformsStage)
    /// so AST transforms (Phase 6's `LinkRewriteTransform`,
    /// future body-link / footer-text consumers) can compute
    /// page-relative URLs without re-deriving the resolver.
    pub resource_resolver: Option<ResourceResolverContext>,

    /// Optional attribution-data producer, set by the CLI
    /// `--attribution` flag plumbing or the WASM
    /// `parse_qmd_to_ast_with_attribution` entry point. Consumed by
    /// [`crate::stage::stages::AttributionGenerateStage`], which
    /// runs *before* [`UserFiltersStage::pre`] so user filters can
    /// query attribution via the `quarto.attribution.*` Lua surface.
    /// `None` means attribution is off for this render — the
    /// generate stage short-circuits and `attribution_data` stays
    /// `None`.
    pub attribution_provider: Option<Arc<dyn crate::attribution::AttributionSourceProvider>>,

    /// Per-document attribution sidecar, populated by
    /// [`crate::stage::stages::AttributionGenerateStage`] before
    /// user filters run, then bridged into the inner `RenderContext`
    /// by [`crate::stage::stages::AstTransformsStage`] so
    /// `AttributionRenderTransform` can bake the writer-side lookup
    /// table. The Lua host binding registered by
    /// [`crate::stage::stages::UserFiltersStage`] reads this directly
    /// to back the `quarto.attribution.*` namespace. `None` when no
    /// provider was installed.
    pub attribution_data: Option<Arc<crate::attribution::AttributionData>>,

    /// Resolved listings for this page, produced by the
    /// `listing-resolve` stage before `lmd-execute` and bridged into
    /// `RenderContext::resolved_listings` by `AstTransformsStage`, so
    /// the listing render / categories / feed transforms consume the
    /// same set the metadata bridge published at `meta.listings.<id>`
    /// (bd-2oqen84t, M2). Empty when the page declares no listing.
    pub resolved_listings: Vec<crate::project::listing::ResolvedListing>,

    /// Whether `listing-resolve` ran for this page. Bridged to
    /// `RenderContext::listings_resolved`; see its docs for why the
    /// `Vec` alone is not enough.
    pub listings_resolved: bool,

    /// Code-block decoration sideband (book-projects P5 bridge):
    /// `CodeBlockGenerateTransform` (Normalization) writes it and
    /// `CodeBlockRenderTransform` (Finalization) reads it — both inside
    /// `AstTransformsStage`'s inner `RenderContext`, but on *opposite
    /// sides* of a book chapter's pause/resume split, so the map must
    /// survive on the stage context across the two pipeline calls
    /// instead of living only inside one inner context. Single-shot
    /// renders never notice it: both legs move it straight through.
    pub code_block_decorations: std::collections::HashMap<
        crate::transforms::CodeBlockDecorationKey,
        crate::transforms::CodeBlockDecoration,
    >,

    /// Per-format writer-side options, populated by Render-phase
    /// transforms inside [`crate::stage::stages::AstTransformsStage`]
    /// and bridged back here after the inner pipeline runs. Consumed
    /// by downstream stages that build the writer config (e.g.
    /// [`crate::stage::stages::RenderHtmlBodyStage`] passes the
    /// HTML sub-bag to `pampa::writers::html`). Defaults to all
    /// `None` fields so existing stages and tests see no behaviour
    /// change.
    pub format_options: crate::render::FormatOptions,

    /// Optional provider of user-defined tree-sitter grammars, consulted
    /// by `CodeHighlightStage` before falling back to the built-in
    /// registry. Set by the top-level render entry points:
    ///
    /// - **Native CLI**: typically left `None` here; the stage builds a
    ///   native `UserGrammars` on-demand from `<project.dir>/_quarto/grammars/`.
    ///   (An advanced native caller could set this directly to override
    ///   the disk-scan behavior; no caller does so today.)
    /// - **Browser (hub-client)**: set to a `JsUserGrammars` handle that
    ///   forwards highlight requests to JS callbacks backed by
    ///   `web-tree-sitter`. See `crates/wasm-quarto-hub-client/src/lib.rs`.
    pub user_grammar_provider: Option<Rc<RefCell<dyn quarto_highlight::UserGrammarProvider>>>,

    /// Defer citeproc out of this render's `UserFiltersStage::pre()`.
    /// Bridged one-way from [`crate::render::RenderContext::defer_citeproc`]
    /// by `run_pipeline` — see that field for semantics. `false` by
    /// default (citeproc runs when `"citeproc"` appears in
    /// `meta["filters"]`).
    pub defer_citeproc: bool,

    /// Bridged one-way from [`crate::render::RenderContext::suppress_trace_output`]:
    /// `trace: true` installs no JSON trace writer. `false` by default.
    pub suppress_trace_output: bool,

    /// Input-only host options for [`crate::stage::stages::PandocPrepareStage`],
    /// bridged one way from [`crate::render::RenderContext::prepare_options`].
    /// When set, `run_pipeline` also pre-seeds this context's temp dir with
    /// `temp_root` (see [`StageContext::with_temp_dir`]).
    pub prepare_options: Option<crate::pandoc_request::PrepareOptions>,

    /// Output of [`crate::stage::stages::PandocPrepareStage`], restored into
    /// [`crate::render::RenderContext::pandoc_request`] by `run_pipeline`.
    pub pandoc_request: Option<crate::pandoc_request::PandocRequest>,

    /// Engine cells left after the capture splice, counted by
    /// [`crate::stage::stages::UnexecutedCellCountStage`] and restored into
    /// [`crate::render::RenderContext::unexecuted_cells`] by `run_pipeline`.
    pub unexecuted_cells: usize,

    /// One entry per braced executable block, in document order, as
    /// `PreEngineSugaringStage` saw it before rewriting anything: the author's
    /// text and the text the engine sees (EXR-5; epic decision 36). The engine
    /// stage aligns it with its unit scan to recover the author text crossref
    /// sugaring strips (label and caption lines). Empty when the sugaring stage
    /// did not run, in which case the scanned text stands in.
    pub sugared_blocks: Vec<crate::record::SugaredBlock>,

    /// What the record splice decided per unit (EXR-14): staleness for every document unit and
    /// the record cells nothing matched. `None` until a record has been spliced. EXR-15 reads
    /// it for the hub status surface.
    pub record_splice_report: Option<crate::stage::stages::SpliceReport>,

    /// This chapter's harvested citation manifest (book-projects P6),
    /// set by [`crate::stage::stages::UserFiltersStage`] from the
    /// citeproc filter's output alongside its existing, unchanged
    /// per-chapter citeproc pass. `None` when citeproc did not run or
    /// resolved no citations. Bridged to/from
    /// [`crate::render::RenderContext::citation_manifest`] by
    /// [`crate::pipeline::stage_context_from_render_context`]/
    /// [`crate::pipeline::restore_render_context`].
    pub citation_manifest: Option<pampa::citeproc_filter::ChapterCitationManifest>,

    /// Book-projects P6 input, bridged one-way from
    /// [`crate::render::RenderContext::suppress_book_bibliography`] — see
    /// that field for semantics. `false` by default.
    pub suppress_book_bibliography: bool,

    /// Book-projects P6 output, set by
    /// [`crate::stage::stages::UserFiltersStage::pre`] when filter
    /// resolution placed `"citeproc"` into the `.post` group. Bridged
    /// one-way to [`crate::render::RenderContext::citeproc_filter_in_post`]
    /// by [`crate::pipeline::restore_render_context`].
    pub citeproc_filter_in_post: bool,

    /// bd-3ln6nhld: the keys Typst's native bibliography resolves, set by
    /// [`crate::stage::stages::UserFiltersStage::post`] on a Typst render
    /// whose user post filters are forwarded to `main.lua`. The
    /// unknown-key rewrite then runs in `main.lua` after those filters
    /// ([`crate::typst_citations::deferred_key_check_filter`]), added by
    /// `PandocWriteStage`, instead of before them. `None` otherwise.
    pub deferred_citation_keys: Option<std::collections::HashSet<String>>,
}

impl StageContext {
    /// Create a new stage context.
    ///
    /// The pipeline's temporary directory is **not** created here — it
    /// is allocated lazily on the first [`temp_dir`](Self::temp_dir)
    /// call (bd-tky36), so documents that never run an execution engine
    /// pay no `mkdir` and leak no directory.
    ///
    /// # Errors
    ///
    /// Returns an error if extension discovery fails. (Temp-dir
    /// creation errors now surface from [`temp_dir`](Self::temp_dir).)
    pub fn new(
        runtime: Arc<dyn SystemRuntime>,
        format: Format,
        project: ProjectContext,
        document: DocumentInfo,
    ) -> Result<Self, PipelineError> {
        let discovered = crate::extension::discover_document_extensions(
            &document.input,
            &project,
            runtime.as_ref(),
        );
        Self::new_with_extensions(runtime, format, project, document, discovered)
    }

    /// [`new`](Self::new) with the extension list already discovered (plan 3.1a, G2).
    ///
    /// A render entry point discovers once per document
    /// ([`crate::extension::discover_document_extensions`]), uses the list for early
    /// resolution, and hands the same list here, so nothing scans `_extensions/` again.
    ///
    /// # Errors
    ///
    /// As [`new`](Self::new).
    pub fn new_with_extensions(
        runtime: Arc<dyn SystemRuntime>,
        format: Format,
        project: ProjectContext,
        document: DocumentInfo,
        discovered: crate::extension::DiscoveredExtensions,
    ) -> Result<Self, PipelineError> {
        let crate::extension::DiscoveredExtensions {
            extensions,
            diagnostics: extension_diagnostics,
            failed: failed_extensions,
        } = discovered;
        let mut startup_diagnostics = extension_diagnostics.clone();

        // Clone the project registry before moving `project` into the struct.
        let registry = project.registry.clone();

        let variables =
            load_project_variables(runtime.as_ref(), &project, &mut startup_diagnostics);

        let active_profile_names: Vec<String> = project
            .config
            .active_config_profiles
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let project_env = crate::project::environment::load_project_environment(
            runtime.as_ref(),
            &project,
            &active_profile_names,
            &mut startup_diagnostics,
        );
        let env_snapshot = Arc::new(crate::project::environment::snapshot_environment(
            runtime.env_all().unwrap_or_default(),
            &project_env,
            crate::project::project_profile::quarto_profile_env_value(
                &project.config.active_config_profiles,
            )
            .as_deref(),
        ));

        Ok(Self {
            runtime,
            format,
            project,
            document,
            temp_dir: std::sync::OnceLock::new(),
            owned_temp_dir: std::sync::OnceLock::new(),
            extensions,
            failed_extensions,
            extension_diagnostics,
            variables,
            project_env,
            env_snapshot,
            artifacts: ArtifactStore::new(),
            includes: PandocIncludes::default(),
            diagnostics: startup_diagnostics,
            diagnostic_policy: crate::diagnostic_policy::DiagnosticPolicy::default(),
            language_layers: Vec::new(),
            ref_type_registry: None,
            crossref_index: None,
            resource_report: crate::project_resources::DocumentResourceReport::new(),
            filter_format_resources: Vec::new(),
            resource_copies: Vec::new(),
            discovered_resources: Vec::new(),
            project_index: None,
            engine_resolution: None,
            document_profile: None,
            registry,
            execution_policy: crate::engine::ExecutionPolicy::default(),
            capture_materialize_dir: None,
            execution_skipped: false,
            claimed_engine_name: None,
            conversion_stash: None,
            resource_resolver: None,
            observer: Arc::new(NoopObserver),
            cancellation: Cancellation::new(),
            child_deadline: None,
            tex_deadline: None,
            tex_preview: false,
            #[cfg(not(target_arch = "wasm32"))]
            tex_progress: None,
            #[cfg(not(target_arch = "wasm32"))]
            tex_policy: crate::stage::stages::TexPolicy::default(),
            attribution_provider: None,
            attribution_data: None,
            resolved_listings: Vec::new(),
            listings_resolved: false,
            code_block_decorations: std::collections::HashMap::new(),
            format_options: crate::render::FormatOptions::default(),
            user_grammar_provider: None,
            defer_citeproc: false,
            suppress_trace_output: false,
            prepare_options: None,
            pandoc_request: None,
            unexecuted_cells: 0,
            sugared_blocks: Vec::new(),
            record_splice_report: None,
            chapter_seed: None,
            cross_chapter_crossref_registry: None,
            citation_manifest: None,
            suppress_book_bibliography: false,
            citeproc_filter_in_post: false,
            deferred_citation_keys: None,
        })
    }

    /// Replace the discovered extension list, the failed-load ids and the discovery
    /// diagnostics (plan 3.1a). For a context already built by [`new`](Self::new); a caller
    /// that has the list before building should use
    /// [`new_with_extensions`](Self::new_with_extensions), which scans nothing.
    pub fn with_extensions(mut self, discovered: crate::extension::DiscoveredExtensions) -> Self {
        let old = std::mem::take(&mut self.extension_diagnostics);
        self.diagnostics.retain(|d| !old.contains(d));
        self.diagnostics
            .extend(discovered.diagnostics.iter().cloned());
        self.extensions = discovered.extensions;
        self.failed_extensions = discovered.failed;
        self.extension_diagnostics = discovered.diagnostics;
        self
    }

    /// Set a custom observer for tracing and progress.
    pub fn with_observer(mut self, observer: Arc<dyn PipelineObserver>) -> Self {
        self.observer = observer;
        self
    }

    /// Set a custom cancellation token (for CLI integration).
    pub fn with_cancellation(mut self, token: Cancellation) -> Self {
        self.cancellation = token;
        self
    }

    /// The pipeline's temporary directory, created on first access and
    /// cached for the lifetime of this context (bd-tky36).
    ///
    /// Only callers that genuinely need scratch space (execution
    /// engines) hit this; pure-markdown renders never do, so the
    /// directory is never created for them.
    ///
    /// # Errors
    ///
    /// Returns an error if the directory cannot be created.
    pub fn temp_dir(&self) -> Result<&Path, PipelineError> {
        if let Some(path) = self.temp_dir.get() {
            return Ok(path.as_path());
        }
        let owned = self
            .runtime
            .temp_dir("quarto-pipeline")
            .map_err(|e| PipelineError::other(format!("Failed to create temp directory: {}", e)))?;
        let path = owned.path().to_path_buf();
        // Each `StageContext` is single-threaded, so the only way the
        // cells are already set here is a benign race we don't expect.
        // If we lose it, `owned` drops here and removes its own
        // (unused) directory; the winner's path is what we return.
        if self.temp_dir.set(path).is_ok() {
            let _ = self.owned_temp_dir.set(owned);
        }
        Ok(self
            .temp_dir
            .get()
            .expect("temp_dir was just set")
            .as_path())
    }

    /// Set a custom temporary directory, pre-seeding the lazy cell so
    /// [`temp_dir`](Self::temp_dir) returns it without asking the
    /// runtime to create one.
    pub fn with_temp_dir(self, temp_dir: PathBuf) -> Self {
        // Replace any previously-cached value. `new()` leaves the cell
        // empty, so in the common builder usage this just seeds it.
        let _ = self.temp_dir.set(temp_dir);
        self
    }

    /// Check if cancellation has been requested.
    ///
    /// Stages should call this periodically during long-running
    /// operations to enable graceful cancellation.
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    /// Limits for a native child process started by a stage.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn child_limits(&self) -> crate::child_runner::ChildLimits {
        crate::child_runner::ChildLimits {
            deadline: self.child_deadline,
            cancellation: Some(self.cancellation.clone()),
        }
    }

    /// Add a diagnostic to the context.
    ///
    /// Diagnostics are issues (warnings, errors, info) discovered during stage execution.
    pub fn add_diagnostic(&mut self, diagnostic: DiagnosticMessage) {
        self.diagnostics.push(diagnostic);
    }

    /// Add multiple diagnostics to the context.
    pub fn add_diagnostics(&mut self, diagnostics: impl IntoIterator<Item = DiagnosticMessage>) {
        self.diagnostics.extend(diagnostics);
    }

    /// Get the output path for this render.
    ///
    /// Priority:
    /// 1. Document's explicit output path
    /// 2. Format-determined path from input
    pub fn output_path(&self) -> PathBuf {
        if let Some(ref path) = self.document.output {
            return path.clone();
        }

        // Determine from format
        let output = self.format.output_path(&self.document.input);

        // If project has output_dir, make path relative to that
        if self.project.output_dir != self.project.dir
            && let Ok(relative) = self.document.input.strip_prefix(&self.project.dir)
        {
            let mut result = self.project.output_dir.join(relative);
            result.set_extension(&self.format.output_extension);
            return result;
        }

        output
    }

    /// Check if this is a native Rust pipeline render.
    pub fn is_native(&self) -> bool {
        self.format.native_pipeline
    }
}

impl std::fmt::Debug for StageContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StageContext")
            .field("format", &self.format.identifier)
            .field("project_dir", &self.project.dir)
            .field("document", &self.document.input)
            .field("temp_dir", &self.temp_dir.get())
            .field("artifacts_count", &self.artifacts.len())
            .field("diagnostics_count", &self.diagnostics.len())
            .field("is_cancelled", &self.is_cancelled())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::ProjectContext;
    use std::sync::Arc;

    // Mock runtime for testing
    struct MockRuntime {
        temp_path: PathBuf,
        /// Number of times `temp_dir` has been called — lets tests
        /// assert lazy temp-dir creation (bd-tky36).
        temp_dir_calls: std::sync::atomic::AtomicUsize,
    }

    impl MockRuntime {
        fn new() -> Self {
            Self {
                temp_path: PathBuf::from("/nonexistent/q2-mock-temp-dir"),
                temp_dir_calls: std::sync::atomic::AtomicUsize::new(0),
            }
        }

        fn temp_dir_calls(&self) -> usize {
            self.temp_dir_calls
                .load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    #[async_trait::async_trait]
    impl SystemRuntime for MockRuntime {
        fn file_read(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            Ok(vec![])
        }

        fn file_write(
            &self,
            _path: &std::path::Path,
            _contents: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }

        fn path_exists(
            &self,
            _path: &std::path::Path,
            _kind: Option<quarto_system_runtime::PathKind>,
        ) -> quarto_system_runtime::RuntimeResult<bool> {
            Ok(true)
        }

        fn canonicalize(
            &self,
            path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(path.to_path_buf())
        }

        fn path_metadata(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata> {
            unimplemented!()
        }

        fn file_copy(
            &self,
            _src: &std::path::Path,
            _dst: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }

        fn path_rename(
            &self,
            _old: &std::path::Path,
            _new: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }

        fn file_remove(&self, _path: &std::path::Path) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }

        fn dir_create(
            &self,
            _path: &std::path::Path,
            _recursive: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }

        fn dir_remove(
            &self,
            _path: &std::path::Path,
            _recursive: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }

        fn dir_list(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
            Ok(vec![])
        }

        fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(PathBuf::from("/"))
        }

        fn temp_dir(
            &self,
            _template: &str,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::TempDir> {
            self.temp_dir_calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(quarto_system_runtime::TempDir::new(self.temp_path.clone()))
        }

        fn exec_pipe(
            &self,
            _command: &str,
            _args: &[&str],
            _stdin: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            Ok(vec![])
        }

        fn exec_command(
            &self,
            _command: &str,
            _args: &[&str],
            _stdin: Option<&[u8]>,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput> {
            Ok(quarto_system_runtime::CommandOutput {
                code: 0,
                stdout: vec![],
                stderr: vec![],
            })
        }

        fn env_get(&self, _name: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
            Ok(None)
        }

        fn env_all(
            &self,
        ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>>
        {
            Ok(std::collections::HashMap::new())
        }

        async fn fetch_url(
            &self,
            _url: &str,
        ) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
            Err(quarto_system_runtime::RuntimeError::NotSupported(
                "fetch not implemented".to_string(),
            ))
        }

        fn os_name(&self) -> &'static str {
            "mock"
        }

        fn arch(&self) -> &'static str {
            "mock"
        }

        fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
            Ok(0)
        }

        fn xdg_dir(
            &self,
            _kind: quarto_system_runtime::XdgDirKind,
            _subpath: Option<&std::path::Path>,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(PathBuf::from("/xdg"))
        }

        fn stdout_write(&self, _data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }

        fn stderr_write(&self, _data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
    }

    fn make_test_project() -> ProjectContext {
        ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![DocumentInfo::from_path("/project/test.qmd")],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        }
    }

    #[test]
    fn test_context_creation() {
        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let ctx = StageContext::new(runtime, format, project, doc).unwrap();

        assert_eq!(ctx.document.input, PathBuf::from("/project/test.qmd"));
        assert!(!ctx.is_cancelled());
        assert!(ctx.diagnostics.is_empty());
        assert!(ctx.artifacts.is_empty());
    }

    fn failed_ext(name: &str) -> crate::extension::DiscoveredExtensions {
        crate::extension::DiscoveredExtensions {
            extensions: Vec::new(),
            diagnostics: vec![DiagnosticMessage::warning(format!("{name} not loaded"))],
            failed: vec![crate::extension::FailedExtension {
                organization: None,
                name: name.to_string(),
                manifest: PathBuf::from(format!("/project/_extensions/{name}/_extension.yml")),
            }],
        }
    }

    /// Plan 3.1a: a context built from a shared list carries the list, the failed ids and the
    /// discovery diagnostics without scanning anything itself.
    #[test]
    fn new_with_extensions_carries_the_shared_list() {
        let runtime = Arc::new(MockRuntime::new());
        let ctx = StageContext::new_with_extensions(
            runtime,
            Format::html(),
            make_test_project(),
            DocumentInfo::from_path("/project/test.qmd"),
            failed_ext("acme"),
        )
        .unwrap();
        assert_eq!(ctx.failed_extensions.len(), 1);
        assert_eq!(ctx.failed_extensions[0].name, "acme");
        assert_eq!(ctx.diagnostics.len(), 1);
    }

    /// `with_extensions` replaces the list, the failed ids and the discovery diagnostics, and
    /// leaves other diagnostics alone.
    #[test]
    fn with_extensions_replaces_the_discovery_result() {
        let runtime = Arc::new(MockRuntime::new());
        let mut ctx = StageContext::new_with_extensions(
            runtime,
            Format::html(),
            make_test_project(),
            DocumentInfo::from_path("/project/test.qmd"),
            failed_ext("old"),
        )
        .unwrap();
        ctx.add_diagnostic(DiagnosticMessage::warning("unrelated"));
        let ctx = ctx.with_extensions(failed_ext("new"));
        assert_eq!(ctx.failed_extensions.len(), 1);
        assert_eq!(ctx.failed_extensions[0].name, "new");
        assert_eq!(ctx.diagnostics.len(), 2, "{:?}", ctx.diagnostics);
    }

    /// bd-tky36: the per-document temp dir must be created lazily — only
    /// on first access, not in `new()`. Pure-markdown documents never
    /// touch it (the engine-execution fast path returns first), so they
    /// must not pay the per-page `mkdir` (or leak the directory).
    #[test]
    fn temp_dir_created_lazily_on_first_access() {
        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let ctx = StageContext::new(runtime.clone(), format, project, doc).unwrap();
        assert_eq!(
            runtime.temp_dir_calls(),
            0,
            "StageContext::new must NOT create a temp dir eagerly",
        );

        let first = ctx.temp_dir().unwrap().to_path_buf();
        assert_eq!(
            runtime.temp_dir_calls(),
            1,
            "first temp_dir() access must create the dir exactly once",
        );

        let second = ctx.temp_dir().unwrap().to_path_buf();
        assert_eq!(
            runtime.temp_dir_calls(),
            1,
            "subsequent temp_dir() accesses must return the cached dir",
        );
        assert_eq!(first, second, "temp_dir() must be stable across calls");
    }

    /// `with_temp_dir` pre-seeds the cell: the accessor returns the
    /// explicit path and the runtime is never asked to create one.
    #[test]
    fn with_temp_dir_pins_path_without_runtime_call() {
        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let explicit = PathBuf::from("/explicit/temp");
        let ctx = StageContext::new(runtime.clone(), format, project, doc)
            .unwrap()
            .with_temp_dir(explicit.clone());

        assert_eq!(ctx.temp_dir().unwrap(), explicit.as_path());
        assert_eq!(
            runtime.temp_dir_calls(),
            0,
            "with_temp_dir must not trigger runtime temp-dir creation",
        );
    }

    #[test]
    fn test_context_with_observer() {
        use super::super::observer::TracingObserver;

        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let ctx = StageContext::new(runtime, format, project, doc)
            .unwrap()
            .with_observer(Arc::new(TracingObserver::new()));

        // Just verify it compiles and runs
        ctx.observer.on_pipeline_start(1);
    }

    #[test]
    fn test_context_cancellation() {
        use super::super::cancellation::Cancellation;

        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let token = Cancellation::new();
        let ctx = StageContext::new(runtime, format, project, doc)
            .unwrap()
            .with_cancellation(token.clone());

        assert!(!ctx.is_cancelled());
        token.cancel();
        assert!(ctx.is_cancelled());
    }

    #[test]
    fn test_context_diagnostics() {
        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();

        assert!(ctx.diagnostics.is_empty());

        ctx.add_diagnostic(DiagnosticMessage::warning("Test warning".to_string()));
        assert_eq!(ctx.diagnostics.len(), 1);

        ctx.add_diagnostics([
            DiagnosticMessage::warning("Warning 2".to_string()),
            DiagnosticMessage::warning("Warning 3".to_string()),
        ]);
        assert_eq!(ctx.diagnostics.len(), 3);
    }

    #[test]
    fn test_context_output_path() {
        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let ctx = StageContext::new(runtime, format, project, doc).unwrap();

        assert_eq!(ctx.output_path(), PathBuf::from("/project/test.html"));
    }

    #[test]
    fn test_context_debug() {
        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let ctx = StageContext::new(runtime, format, project, doc).unwrap();

        let debug = format!("{:?}", ctx);
        assert!(debug.contains("StageContext"));
        assert!(debug.contains("Html")); // FormatIdentifier::Html in Debug format
    }

    /// Task 8 threading: `project.registry` must flow into `stage_ctx.registry`
    /// through `StageContext::new`. A project carrying a distinctive engine
    /// ("sentinel-engine") must produce a context whose registry has that engine.
    ///
    /// Named revert: drop `registry: project.registry.clone()` in `new()` and
    /// replace with `registry: Arc::new(EngineRegistry::new())` — the sentinel
    /// engine is absent and this test goes RED.
    #[test]
    fn test_registry_flows_from_project_to_stage_ctx() {
        use crate::engine::ExecuteResult;
        use crate::engine::{EngineRegistry, ExecutionContext, ExecutionEngine, ExecutionError};

        // A no-op sentinel engine whose name we can look up.
        struct SentinelEngine;
        impl ExecutionEngine for SentinelEngine {
            fn name(&self) -> &str {
                "sentinel-engine"
            }
            fn execute(
                &self,
                input: &str,
                _ctx: &ExecutionContext,
            ) -> Result<ExecuteResult, ExecutionError> {
                Ok(ExecuteResult::passthrough(input))
            }
            fn is_available(&self) -> bool {
                true
            }
        }

        let mut reg = EngineRegistry::new();
        reg.register(Arc::new(SentinelEngine));

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            registry: Arc::new(reg),
            is_single_file: true,
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        };
        let runtime = Arc::new(MockRuntime::new());
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let ctx = StageContext::new(runtime, format, project, doc).unwrap();

        assert!(
            ctx.registry.has_engine("sentinel-engine"),
            "stage_ctx.registry must carry the project's sentinel engine"
        );
    }

    /// Task 8: `claimed_engine_name` must default to `None` at construction.
    /// It is set later by `SourceConversionStage` (Task 10) for non-QMD files.
    #[test]
    fn test_claimed_engine_name_defaults_to_none() {
        let runtime = Arc::new(MockRuntime::new());
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let ctx = StageContext::new(runtime, format, project, doc).unwrap();
        assert_eq!(ctx.claimed_engine_name, None);
    }

    #[test]
    fn variables_yaml_syntax_error_warning_names_the_position() {
        // bd-x30aq7ae: quarto-yaml >= 0.4.0 keeps the position out of the
        // message, so the warning's prose must spell it out. The unclosed
        // flow sequence fails at the `:` of `b:` (line 3, column 2).
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("_quarto.yml"),
            "project:\n  type: default\n",
        )
        .unwrap();
        std::fs::write(tmp.path().join("_variables.yml"), "a: 1\nlist: [x\nb: 2\n").unwrap();
        std::fs::write(tmp.path().join("index.qmd"), "# Hi\n").unwrap();
        let runtime = quarto_system_runtime::NativeRuntime::new();
        let project = ProjectContext::discover(tmp.path(), &runtime).unwrap();

        let mut diagnostics = Vec::new();
        assert!(load_project_variables(&runtime, &project, &mut diagnostics).is_none());
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        let text = diagnostics[0].to_text(None);
        assert!(text.contains("(line 3, column 2)"), "{text}");
    }
}

/// Resolve the path to built-in extensions.
///
/// - **Native**: extracts the embedded `ResourceBundle` to a temp dir.
/// - **WASM**: returns the VFS path `/__quarto_resources__/extensions`
///   if it exists (populated during WASM init).
/// Load `<project dir>/_variables.yml` for the `var` shortcode.
///
/// Project-scoped like Q1 (no variables in single-file mode). A missing
/// file is normal; a file that exists but fails to parse produces a
/// warning diagnostic naming the file.
fn load_project_variables(
    runtime: &dyn SystemRuntime,
    project: &crate::project::ProjectContext,
    diagnostics: &mut Vec<DiagnosticMessage>,
) -> Option<quarto_pandoc_types::ConfigValue> {
    if project.is_single_file {
        return None;
    }
    let path = project.dir.join("_variables.yml");
    let content = runtime.file_read_string(&path).ok()?;
    match quarto_yaml::parse_file(&content, &path.display().to_string()) {
        Ok(yaml) => {
            let mut collector = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
            Some(pampa::pandoc::yaml_to_config_value(
                yaml,
                quarto_pandoc_types::InterpretationContext::DocumentMetadata,
                &mut collector,
            ))
        }
        Err(e) => {
            diagnostics.push(
                quarto_error_reporting::DiagnosticMessageBuilder::warning(
                    "Project variables not loaded",
                )
                .problem(format!(
                    "`{}` could not be parsed: {}; `var` shortcodes will not resolve",
                    path.display(),
                    pampa::utils::yaml_syntax_error::describe_yaml_error(&content, e)
                ))
                .build(),
            );
            None
        }
    }
}
