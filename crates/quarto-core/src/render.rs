/*
 * render.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Render context for pipeline execution.
 */

//! Render context for pipeline execution.
//!
//! The `RenderContext` is the mutable state passed through all pipeline stages:
//! - Transforms can read and write to the artifact store
//! - Transforms can access project configuration and format settings
//! - Writers use the context to determine output paths

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use quarto_analysis::AnalysisContext;
use quarto_error_reporting::DiagnosticMessage;
use quarto_source_map::SourceContext;
use quarto_system_runtime::SystemRuntime;

use crate::artifact::ArtifactStore;
use std::collections::HashMap;

use crate::attribution::{
    AttributionData, AttributionRecord, AttributionSourceProvider, IdentityMap,
};
use crate::crossref::{CrossrefIndex, RefTypeRegistry, project_index::ProjectCrossrefIndex};
use crate::format::{Format, PipelineProfile};
use crate::project::index::ProjectIndex;
use crate::project::{DocumentInfo, ProjectContext};
use crate::resource_resolver::ResourceResolverContext;
use crate::stage::{NoopObserver, PandocIncludes, PipelineObserver};

/// Writer-side options populated by the Render-phase transforms and
/// read when constructing each writer's `*Config`. Per-format
/// sub-structs let HTML and JSON keep distinct lookup shapes without
/// either having to know about the other.
///
/// Defaults are `None` for every field so existing callers and tests
/// see no behaviour change.
#[derive(Debug, Clone, Default)]
pub struct FormatOptions {
    pub html: HtmlFormatOptions,
    pub json: JsonFormatOptions,
}

/// HTML writer-side options.
#[derive(Debug, Clone)]
pub struct HtmlFormatOptions {
    /// Walk-order slice of per-node `Option<AttributionRecord>`.
    /// `None` (outer) means "no attribution in scope" (off-path).
    /// `AttributionRecord.actor` is `Arc<str>` pointer-equal to the
    /// corresponding key in `attribution_identities`, preserving the
    /// Phase 1 interning invariant. Written by
    /// `AttributionRenderTransform`. Used as a regression invariant
    /// for the "lookup non-empty when attribution is on" contract;
    /// the writer queries `attribution_by_node` for per-node O(1)
    /// access.
    pub attribution_lookup: Option<Arc<[Option<AttributionRecord>]>>,

    /// Pointer-keyed map from AST node identity (`&Block` /
    /// `&Inline` cast through `*const ()` to `usize`) to the resolved
    /// `AttributionRecord`. The HTML writer's
    /// `write_block_source_attrs` / `write_inline_source_attrs` do a
    /// single `HashMap::get` to decide whether to emit
    /// `data-attr-*`. Pointer keys are stable because the transform
    /// is registered as the **last** Finalization-Phase entry — no
    /// later code mutates the AST.
    pub attribution_by_node: Option<Arc<HashMap<usize, AttributionRecord>>>,

    /// Identity table covering every distinct actor that appears in
    /// `runs`. Consumed by `AttributionViewerTransform` to emit one
    /// `[data-attr-actor="<id>"] { --attr-color: …; --attr-name: …; }`
    /// CSS rule per actor into `rendered.includes.header`. The HTML
    /// writer is identity-free; the browser paints colour via the
    /// cascade and `viewer.js` reads `--attr-name` from computed style
    /// for the hover badge.
    pub attribution_identities: Option<Arc<IdentityMap>>,

    /// Whether `AttributionViewerTransform` should auto-inject the
    /// default viewer CSS + JS pair (dotted underline + hover badge)
    /// into `rendered.includes.{header,after-body}`. Defaults to
    /// `true`; flipped to `false` only by the YAML opt-out
    /// `attribution: { source: git, viewer: false }`. The viewer
    /// transform additionally gates on `attribution_by_node.is_some()`,
    /// so the bool only matters when attribution is otherwise active.
    pub attribution_viewer_enabled: bool,
}

impl Default for HtmlFormatOptions {
    fn default() -> Self {
        Self {
            attribution_lookup: None,
            attribution_by_node: None,
            attribution_identities: None,
            attribution_viewer_enabled: true,
        }
    }
}

/// q2-debug JSON writer-side options.
#[derive(Debug, Clone, Default)]
pub struct JsonFormatOptions {
    /// Walk-order slice mirroring [`HtmlFormatOptions::attribution_lookup`].
    pub attribution_lookup: Option<Arc<[Option<AttributionRecord>]>>,

    /// Pointer-keyed map mirroring [`HtmlFormatOptions::attribution_by_node`].
    pub attribution_by_node: Option<Arc<HashMap<usize, AttributionRecord>>>,

    /// Actor → `(name, color)` table. Unlike the HTML path, the JSON
    /// wire dedupes — per-record entries carry only `{ s, actor, time }`
    /// and consumers join into this table for identity.
    pub attribution_actors: Option<Arc<IdentityMap>>,
}

/// Binary dependencies available for rendering
#[derive(Debug, Clone, Default)]
pub struct BinaryDependencies {
    /// dart-sass binary path (for SASS compilation)
    pub dart_sass: Option<PathBuf>,

    /// esbuild binary path (for JS bundling)
    pub esbuild: Option<PathBuf>,

    /// Pandoc binary path (for non-native formats)
    pub pandoc: Option<PathBuf>,

    /// Typst binary path
    pub typst: Option<PathBuf>,

    /// `git` binary path. Used by
    /// [`crate::attribution::GitBlameProvider`] to spawn
    /// `git blame --porcelain`. `None` when git isn't on PATH and
    /// `QUARTO_GIT` is unset; the provider degrades gracefully with
    /// a diagnostic warning in that case.
    pub git: Option<PathBuf>,
}

/// The `typst` binary: `QUARTO_TYPST`, then `PATH`. Shared by
/// [`BinaryDependencies::discover`] and the Lua environments'
/// `quarto.paths.typst()` ([`crate::lmd::lua_options`]).
pub fn find_typst(runtime: &dyn SystemRuntime) -> Option<PathBuf> {
    runtime.find_binary("typst", "QUARTO_TYPST")
}

impl BinaryDependencies {
    /// Create empty binary dependencies
    pub fn new() -> Self {
        Self::default()
    }

    /// Discover binary dependencies from environment and PATH
    pub fn discover(runtime: &dyn SystemRuntime) -> Self {
        Self {
            dart_sass: runtime.find_binary("sass", "QUARTO_DART_SASS"),
            esbuild: runtime.find_binary("esbuild", "QUARTO_ESBUILD"),
            pandoc: runtime.find_binary("pandoc", "QUARTO_PANDOC"),
            typst: find_typst(runtime),
            git: runtime.find_binary("git", "QUARTO_GIT"),
        }
    }

    /// Check if dart-sass is available
    pub fn has_sass(&self) -> bool {
        self.dart_sass.is_some()
    }

    /// Check if Pandoc is available
    pub fn has_pandoc(&self) -> bool {
        self.pandoc.is_some()
    }
}

/// A pending user-resource copy intent collected from the document AST.
///
/// Producers (e.g. [`crate::transforms::ResourceCollectorTransform`])
/// emit one of these per referenced on-disk resource (an image, etc.)
/// instead of copying directly. The drain sites
/// (`render_document_to_file`, `pass2_renderer::flush_resource_copies`)
/// validate existence and route the copy through the per-render
/// [`crate::output_sink::OutputSink`].
///
/// `origin` carries the source location of the reference that produced
/// the intent (the image's URL span, falling back to the whole-image
/// span). It lets the drain site attach a precise diagnostic — e.g.
/// `Q-5-6` underlining the offending `![](…)` — when the source file
/// is missing or the copy fails. See bd-bxrkxblx.
#[derive(Debug, Clone)]
pub struct ResourceCopyIntent {
    /// Absolute source path the resource is read from.
    pub src: PathBuf,
    /// Absolute destination path in the output tree.
    pub dest: PathBuf,
    /// Source location of the document reference that requested the
    /// copy, used for diagnostics when the copy can't be satisfied.
    pub origin: quarto_source_map::SourceInfo,
}

/// Context for a single document render operation.
///
/// This is the mutable state passed through all pipeline stages.
/// It contains:
/// - References to project and document configuration (immutable borrows)
/// - The artifact store (mutable, for collecting dependencies and intermediates)
/// - The target format
/// - Binary dependencies
///
/// `RenderContext` implements [`AnalysisContext`], allowing analysis transforms
/// from `quarto-analysis` to be used directly in the render pipeline.
pub struct RenderContext<'a> {
    /// Artifact store for dependencies and intermediates
    pub artifacts: ArtifactStore,

    /// Project context (configuration, paths)
    pub project: &'a ProjectContext,

    /// Information about the document being rendered
    pub document: &'a DocumentInfo,

    /// Target format for this render
    pub format: &'a Format,

    /// Pipeline-composition profile derived from `format.target_format`
    /// (see [`PipelineProfile::from_format`]). The single typed seam a
    /// transform matches on instead of reconstructing profile-equivalent
    /// logic from `ctx.format.identifier.is_html_based()` — which cannot
    /// see the render/preview axis `PipelineProfile` makes explicit.
    pub pipeline_profile: PipelineProfile,

    /// Binary dependencies
    pub binaries: &'a BinaryDependencies,

    /// Render options
    pub options: RenderOptions,

    /// Text includes to inject into the output document.
    ///
    /// Populated by shortcode transforms via `quarto.doc.include_text()`.
    /// Bridged to/from `StageContext` by `AstTransformsStage`.
    pub includes: PandocIncludes,

    /// Diagnostics (warnings, errors, info) collected during transforms
    pub diagnostics: Vec<DiagnosticMessage>,

    /// Ref-type registry: built-in + `crossref.custom` + promised-id prefixes.
    ///
    /// Populated by `PreEngineSugaringStage` before the transform pipeline
    /// runs. Bridged from `StageContext` by `AstTransformsStage`. `None` when
    /// the pipeline is invoked directly without the pre-engine stage (e.g.
    /// some unit tests).
    pub ref_type_registry: Option<RefTypeRegistry>,

    /// Per-document crossref index.
    ///
    /// Populated by `CrossrefIndexTransform` during the crossref phase;
    /// consumed by `CrossrefResolveTransform` and later by back-end renderers.
    /// Bridged to/from `StageContext` by `AstTransformsStage`.
    pub crossref_index: Option<CrossrefIndex>,

    /// Project-wide index of Pass-1 profiles.
    ///
    /// Populated by
    /// [`ProjectPipeline`](crate::project::orchestrator::ProjectPipeline)
    /// before each file's Pass-2 render, transferred into
    /// [`StageContext::project_index`](crate::stage::StageContext) by
    /// [`run_pipeline`](crate::pipeline::run_pipeline). `None` for
    /// standalone renders.
    pub project_index: Option<Arc<ProjectIndex>>,

    /// Per-page scope-aware resolver for HTML asset URLs and
    /// cross-document body links.
    ///
    /// Populated alongside `project_index` in
    /// [`crate::render_to_file::render_document_to_file`] (Phase 5
    /// constructs the resolver for `HtmlRenderConfig`; Phase 6
    /// makes the same resolver available to AST transforms via this
    /// field). `None` when no per-page resolver has been built —
    /// e.g. unit tests that construct a `RenderContext` directly,
    /// or pipeline drivers that don't go through
    /// `render_document_to_file`.
    pub resource_resolver: Option<ResourceResolverContext>,

    /// The document's `SourceContext` — the lookup table that maps
    /// `FileId` values (carried by every `SourceInfo`) to file paths.
    ///
    /// Bridged from `doc.ast_context.source_context` by
    /// `AstTransformsStage`. Transforms that need to resolve a
    /// `SourceInfo`'s `FileId` back to a path (e.g. to figure out
    /// which YAML file an href was authored in) read from here.
    ///
    /// `None` when callers construct a `RenderContext` directly
    /// without bridging from an `AstTransformsStage` (unit tests,
    /// out-of-band drivers). Consumers must tolerate the `None` case
    /// — typically by falling back to today's project-root-relative
    /// interpretation.
    pub source_context: Option<&'a SourceContext>,

    /// Observer for pipeline tracing.
    ///
    /// Bridged from `StageContext` by `AstTransformsStage` so that
    /// inner transforms can emit data trace events.
    pub observer: Arc<dyn PipelineObserver>,

    /// Optional provider of user-defined tree-sitter grammars. Transferred
    /// to `StageContext` by `run_pipeline` before the pipeline starts.
    ///
    /// Callers: the native CLI typically leaves this `None` and lets
    /// `CodeHighlightStage` load grammars from `_quarto/grammars/`. The
    /// browser hub-client sets this to a `JsUserGrammars` (Phase 4.3 of
    /// the syntax-highlighting plan) so JS-backed user grammars flow
    /// through the same `CodeHighlightStage` code path.
    pub user_grammar_provider: Option<Rc<RefCell<dyn quarto_highlight::UserGrammarProvider>>>,

    /// Per-document resource report (`bd-o8pr`). Mirrors
    /// [`crate::stage::StageContext::resource_report`]; `run_pipeline`
    /// transfers entries from the inner stage context back here so
    /// the caller (`render_document_to_file`) can stuff them into
    /// the per-doc render result for the orchestrator to drain.
    pub resource_report: crate::project_resources::DocumentResourceReport,

    /// User-authored resource files (images, etc.) discovered in the
    /// AST that must be copied from the source tree to the output
    /// tree before the render is committed.
    ///
    /// Each entry is a [`ResourceCopyIntent`] (`src`, `dest`,
    /// `origin` span). The destination is computed by the producing
    /// transform from [`ResourceResolverContext::page_dir`] joined
    /// with the URL the document references — so the copied file lands
    /// at the same relative location the rendered HTML expects.
    ///
    /// Drained into the per-render [`crate::output_sink::OutputSink`]
    /// by `render_document_to_file` after the pipeline finishes.
    /// Producers (e.g.
    /// [`crate::transforms::ResourceCollectorTransform`]) push into
    /// this field rather than calling `runtime.file_copy` directly,
    /// so every destructive disk write in the render flows through
    /// the one validated sink — see bd-cfl67.
    pub resource_copies: Vec<ResourceCopyIntent>,

    /// Paths [`crate::transforms::LinkResourceDiscoveryTransform`]
    /// appended to `meta.resources`, as written there (doc-relative,
    /// `/`-separated). `ResourceReportStage` uses the list to tell
    /// auto-discovered entries from filter additions (bd-twfep08m).
    /// Bridged to/from `StageContext::discovered_resources` by
    /// `AstTransformsStage`.
    pub discovered_resources: Vec<String>,

    /// The virtual files `pandoc.read` minted in Lua shortcode handlers
    /// (GH #884). `AstTransformsStage` registers them in the document's
    /// source contexts once the transforms finish, so the spans of nodes a
    /// handler built with `pandoc.read` resolve into that text.
    pub read_sources: Vec<pampa::lua::ReadSource>,

    /// Resolved listings produced by `ListingGenerateTransform` and
    /// consumed by `ListingRenderTransform`. Populated only when the
    /// host page declares a `listing:` key. Both transforms run
    /// inside `AstTransformsStage` and share this context directly,
    /// so no `StageContext` bridge is needed.
    ///
    /// This is the impl-time revision of the L3 sub-plan's D2: the
    /// original design called for round-tripping through
    /// `meta.listings.<id>` for Lua-mutation forward-compat, but
    /// per D13 there is no Lua filter slot between generate and
    /// render today. When `bd-0fd0` (Lua injection slot) lands, the
    /// natural integration point is a meta serialize/deserialize
    /// bridge at the injection boundary; this typed in-memory shape
    /// stays unchanged.
    pub resolved_listings: Vec<crate::project::listing::ResolvedListing>,

    /// Whether listing resolution already ran for this page, upstream
    /// of the transforms: the `listing-resolve` stage (bd-2oqen84t, M2)
    /// sets it as it bridges `resolved_listings` in, so
    /// `ListingGenerateTransform` does not resolve (and diagnose) a
    /// second time — `resolved_listings.is_empty()` alone cannot tell
    /// "not yet resolved" from "resolved, and the page's `listing:` was
    /// unusable".
    pub listings_resolved: bool,

    /// Code-block decorations produced by
    /// [`CodeBlockGenerateTransform`](crate::transforms::CodeBlockGenerateTransform)
    /// and consumed by
    /// [`CodeBlockRenderTransform`](crate::transforms::CodeBlockRenderTransform).
    /// Populated only for `CodeBlock`s that carry at least one
    /// decoration-triggering attribute (filename, code-copy, code-fold,
    /// …) or that are affected by a document-level default. Both
    /// transforms run inside `AstTransformsStage` and share this
    /// context directly, so no `StageContext` bridge is needed.
    ///
    /// Keyed by [`CodeBlockDecorationKey`](crate::transforms::CodeBlockDecorationKey)
    /// — a `(file_id, start_offset, end_offset)` triple derived from
    /// the block's `SourceInfo::Original`. See the key type's docs
    /// for the non-`Original` skip rule and the user-filter timing
    /// argument that makes the key stable in practice.
    ///
    /// Decision pinned in
    /// `claude-notes/plans/2026-05-19-code-block-features.md`
    /// (sideband map preferred over a `DecoratedCodeBlock` CustomNode
    /// to avoid the nested-CustomNode complexity Q1 ran into).
    pub code_block_decorations: std::collections::HashMap<
        crate::transforms::CodeBlockDecorationKey,
        crate::transforms::CodeBlockDecoration,
    >,

    /// Opt-in signal: when `Some`, the
    /// [`AttributionGenerateTransform`](crate::transforms::AttributionGenerateTransform)
    /// will call the provider's `build()` and merge the result with
    /// any user-authored `meta.attribution.identities`.
    ///
    /// Set by the CLI flag plumbing (Phase 3c) or the WASM entry
    /// point (Phase 3b). **Read by `AttributionGenerateTransform`
    /// only.** No other transform should consult this field.
    pub attribution_provider: Option<Arc<dyn AttributionSourceProvider>>,

    /// Sidecar carrying the canonical merged attribution form
    /// between the Generate and Render stages.
    ///
    /// Written by `AttributionGenerateTransform`; read by
    /// `AttributionRenderTransform`. **No other transform reads or
    /// writes this field.** The entire Finalization Phase runs
    /// between Generate and Render with this slot populated; future
    /// Finalization transforms must treat it as opaque.
    ///
    /// `Arc` so the value travels between transforms (and into the
    /// writer config via `format_options`) without re-copying.
    pub attribution_data: Option<Arc<AttributionData>>,

    /// Per-format writer-side options bag. Populated by Render-phase
    /// transforms and read when constructing each writer's `*Config`.
    pub format_options: FormatOptions,

    /// The extensions discovered once for this document by the render entry point
    /// ([`crate::extension::discover_document_extensions`], plan 3.1a). `None` means the
    /// pipeline discovers its own, as before (preview, tests).
    pub shared_extensions: Option<Arc<crate::extension::DiscoveredExtensions>>,

    /// Optional engine registry override for this render.
    ///
    /// `None` (the default) means `run_pipeline` will use the registry
    /// already threaded onto `StageContext` from `project.registry`.
    /// Set by callers that need to substitute a custom registry for
    /// testing or replay — e.g. `HtmlRenderConfig.engine_registry`
    /// (test seam) or `render_qmd_to_preview_ast` (for preview record
    /// capture).  Applied in `run_pipeline` after `StageContext::new()`
    /// by writing into `stage_ctx.registry`, mirroring how
    /// `project_index` and `resource_resolver` are threaded.
    pub engine_registry_override: Option<Arc<crate::engine::EngineRegistry>>,

    /// Which documents may execute code (bd-sl79jjiq). Threaded onto
    /// `StageContext` by `run_pipeline` the same way the registry
    /// override is. Default `All`.
    pub execution_policy: crate::engine::ExecutionPolicy,

    /// Cancels the native child processes (typst, pandoc) of this render.
    /// Copied onto `StageContext::cancellation` by `run_pipeline`.
    pub cancellation: Option<crate::stage::Cancellation>,

    /// Wall-clock limit for each native child process. `None` is unbounded.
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

    /// Extra directory pandoc searches for images (`--resource-path`),
    /// where capture plots are materialized. Threaded from
    /// `RenderToFileOptions::capture_materialize_dir`.
    pub capture_materialize_dir: Option<std::path::PathBuf>,

    /// Bridged back from `StageContext::execution_skipped` by
    /// `run_pipeline`: the policy excluded this document although it
    /// resolved to a code-executing engine.
    pub execution_skipped: bool,

    /// The document's Pass-1 [`DocumentProfile`], bridged back from
    /// `StageContext::document_profile` by `run_pipeline` after the
    /// pipeline finishes (bd-0rsk07il). `None` before a render, and
    /// for pipelines that stop before `UnwrapProfileStage` (which is
    /// the stage that stashes it).
    ///
    /// Read by response builders — the WASM `RenderResponse` comment
    /// summary today; any native consumer that wants the profile of a
    /// document it just rendered without re-parsing.
    ///
    /// [`DocumentProfile`]: crate::document_profile::DocumentProfile
    pub document_profile: Option<crate::document_profile::DocumentProfile>,

    /// Book chapter seed for this document: the 1-based chapter number
    /// (appendix-local for appendix chapters) the section counter should
    /// start from, plus whether this chapter is an appendix (which switches
    /// `Chapter N`/section-number presentation to `Appendix <letter>`).
    ///
    /// `None` for ordinary (non-book, or unseeded) renders — the section
    /// counter then starts at zero, today's behavior. Book mode (P4) sets
    /// one seed per chapter via `RenderToFileOptions`; P0 builds the
    /// mechanism itself and P4 is its first real consumer. See
    /// `claude-notes/plans/2026-09-21-book-projects-P0-number-sections.md`.
    pub chapter_seed: Option<ChapterSeed>,

    /// Defer citeproc out of this render's `UserFiltersStage::pre()`.
    ///
    /// `false` (the default) runs citeproc normally when `"citeproc"`
    /// appears in `meta["filters"]`. `true` makes the stage strip the
    /// entry before filter resolution reads it — the caller takes
    /// responsibility for running citeproc itself, later. book-projects
    /// P2's single-file merge sets this on every per-chapter paused
    /// render and runs `pampa::citeproc_filter::apply_citeproc_filter`
    /// once on the merged document, so the book gets one deduplicated
    /// bibliography and one citation-numbering pass instead of N
    /// per-chapter ones.
    pub defer_citeproc: bool,

    /// Never install the JSON trace writer for this render, even when the document says
    /// `trace: true` (KNR-6). Input-only, like `defer_citeproc`. The Pass-1 profile pass
    /// sets it: it runs before the real render, which writes the trace, and its own trace
    /// would replace the recording a replay is reading.
    pub suppress_trace_output: bool,

    /// Host inputs to `PandocPrepareStage` (the wasm entry point sets the
    /// share root as temp root, a click-time `SOURCE_DATE_EPOCH` and
    /// `collect_resources`). `None` (native) means
    /// `PrepareOptions::native(temp_dir)`. Input-only, like `defer_citeproc`:
    /// bridged one way into the `StageContext`, which also gets its temp dir
    /// pre-seeded from `temp_root`.
    pub prepare_options: Option<crate::pandoc_request::PrepareOptions>,

    /// The request `PandocPrepareStage` built, handed back out of the stage
    /// context by `restore_render_context` (the `citation_manifest`
    /// pattern). `None` until that stage has run.
    pub pandoc_request: Option<crate::pandoc_request::PandocRequest>,

    /// Engine cells that stayed unexecuted (no cached result), set by the
    /// pandoc-request pipeline's `UnexecutedCellCountStage`; `0` when that
    /// stage is not in the list. Output-only, like `pandoc_request`.
    pub unexecuted_cells: usize,

    /// Project-wide crossref registry for multi-file books (book-projects
    /// P5): every chapter's crossref targets, keyed by identifier, built by
    /// aggregating all chapters' inventories after they pause post-Navigation
    /// and before any chapter resumes into Finalization.
    ///
    /// `None` (the default) for every non-book render — the
    /// `CrossChapterCrossrefResolveTransform` that consults it no-ops, so
    /// registering that transform unconditionally in the shared transform
    /// pipeline is safe. See
    /// `claude-notes/plans/2026-09-21-book-projects-P5-crossref-registry.md`.
    pub cross_chapter_crossref_registry: Option<std::sync::Arc<ProjectCrossrefIndex>>,

    /// This chapter's harvested citation manifest (book-projects P6),
    /// populated by `UserFiltersStage::pre()`/`post()` alongside a
    /// chapter's own unchanged per-document citeproc pass. `None` when
    /// citeproc did not run or resolved no citations. Bridged to/from
    /// `StageContext` by [`crate::pipeline::stage_context_from_render_context`]/
    /// [`crate::pipeline::restore_render_context`], the same shape as
    /// `crossref_index`.
    pub citation_manifest: Option<pampa::citeproc_filter::ChapterCitationManifest>,

    /// Book-projects P6 input: when `true`, `UserFiltersStage::pre()` sets
    /// `suppress-bibliography: true` in this chapter's metadata before
    /// filter resolution reads it, so this chapter's own per-chapter
    /// citeproc pass renders in-text citations but appends no local
    /// bibliography div (`insert_bibliography`'s auto-append path would
    /// otherwise leave every non-references chapter with its own
    /// duplicate, unmerged bibliography). Input-only, like
    /// `defer_citeproc`/`chapter_seed` — the book orchestrator sets it
    /// fresh per chapter before each pause-leg render; nothing restores it.
    pub suppress_book_bibliography: bool,

    /// Book-projects P6 output: set by `UserFiltersStage::pre()` when
    /// filter resolution placed `"citeproc"` into the `.post` group
    /// (after the `quarto` sentinel) rather than `.pre` — meaning this
    /// chapter's citations resolve *after* `AstTransformsStage`/the pause
    /// point, so `citation_manifest` above was never captured for it. The
    /// book orchestrator turns this into a diagnostic naming the chapter
    /// rather than silently dropping its references from the merged
    /// bibliography. Output-only, like `execution_skipped`.
    pub citeproc_filter_in_post: bool,

    /// The chapter title `BookChapterTitleTransform` moved out of this
    /// page's body into its title block, if it did. `CrossrefIndexTransform`
    /// reads it in the same transform run: the chapter heading it used to
    /// number from, and register `@sec-` from, is no longer in the body.
    pub lifted_chapter_title: Option<crate::transforms::LiftedChapterTitle>,
}

/// Seed for a book chapter's section numbering: render this document as if
/// all chapters before it had already advanced the top-level section
/// counter. See [`RenderContext::chapter_seed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChapterSeed {
    /// 1-based chapter number this document should start numbering from
    /// (its own first level-1 heading becomes this number). For appendix
    /// chapters this is the 1-based *appendix-local* number (1 → "A").
    pub chapter_number: u32,

    /// Whether this chapter is an appendix. Switches the level-1 heading's
    /// presentation from "Chapter N" to "Appendix <letter>" and formats the
    /// top level of section addresses as a letter (`A.1`, not `N.1`).
    pub is_appendix: bool,
}

/// Options for rendering
#[derive(Debug, Clone, Default)]
pub struct RenderOptions {
    /// Whether to enable verbose/debug output
    pub verbose: bool,

    /// Whether to execute code cells (false for markdown-only engine)
    pub execute: bool,

    /// Whether to use cached execution results
    pub use_freeze: bool,

    /// Custom output path (overrides format-determined path)
    pub output_path: Option<PathBuf>,
}

impl<'a> RenderContext<'a> {
    /// Create a new render context
    pub fn new(
        project: &'a ProjectContext,
        document: &'a DocumentInfo,
        format: &'a Format,
        binaries: &'a BinaryDependencies,
    ) -> Self {
        Self {
            artifacts: ArtifactStore::new(),
            project,
            document,
            format,
            pipeline_profile: PipelineProfile::from_format(&format.target_format),
            binaries,
            options: RenderOptions::default(),
            includes: PandocIncludes::default(),
            diagnostics: Vec::new(),
            ref_type_registry: None,
            crossref_index: None,
            project_index: None,
            resource_resolver: None,
            source_context: None,
            shared_extensions: None,
            observer: Arc::new(NoopObserver),
            user_grammar_provider: None,
            resource_report: crate::project_resources::DocumentResourceReport::new(),
            resource_copies: Vec::new(),
            discovered_resources: Vec::new(),
            read_sources: Vec::new(),
            resolved_listings: Vec::new(),
            listings_resolved: false,
            code_block_decorations: std::collections::HashMap::new(),
            attribution_provider: None,
            attribution_data: None,
            format_options: FormatOptions::default(),
            engine_registry_override: None,
            execution_policy: crate::engine::ExecutionPolicy::default(),
            cancellation: None,
            child_deadline: None,
            tex_deadline: None,
            tex_preview: false,
            #[cfg(not(target_arch = "wasm32"))]
            tex_progress: None,
            #[cfg(not(target_arch = "wasm32"))]
            tex_policy: crate::stage::stages::TexPolicy::default(),
            capture_materialize_dir: None,
            execution_skipped: false,
            document_profile: None,
            chapter_seed: None,
            defer_citeproc: false,
            suppress_trace_output: false,
            prepare_options: None,
            pandoc_request: None,
            unexecuted_cells: 0,
            cross_chapter_crossref_registry: None,
            citation_manifest: None,
            suppress_book_bibliography: false,
            citeproc_filter_in_post: false,
            lifted_chapter_title: None,
        }
    }

    /// Attach a project-wide [`ProjectIndex`] to this context.
    ///
    /// Called by
    /// [`ProjectPipeline`](crate::project::orchestrator::ProjectPipeline)
    /// before each file's Pass-2 render.
    pub fn with_project_index(mut self, index: Arc<ProjectIndex>) -> Self {
        self.project_index = Some(index);
        self
    }

    /// Attach a [`ResourceResolverContext`] to this context.
    ///
    /// Production callers receive their resolver through the
    /// `StageContext` ↔ `RenderContext` bridge inside the
    /// pipeline; this builder is primarily for test scaffolding
    /// and out-of-band callers (e.g. unit tests that drive a
    /// single Render transform directly without standing up a
    /// full pipeline).
    pub fn with_resource_resolver(mut self, resolver: ResourceResolverContext) -> Self {
        self.resource_resolver = Some(resolver);
        self
    }

    /// Create with custom options
    pub fn with_options(mut self, options: RenderOptions) -> Self {
        self.options = options;
        self
    }

    /// Attach a book [`ChapterSeed`] to this context.
    ///
    /// Book mode (P4) calls this with the chapter's computed number before
    /// rendering; the crossref index transform reads it to seed the section
    /// counter and to switch level-1-heading presentation between
    /// "Chapter N" and "Appendix <letter>". Matches the
    /// [`with_project_index`](Self::with_project_index) builder idiom.
    pub fn with_chapter_seed(mut self, seed: ChapterSeed) -> Self {
        self.chapter_seed = Some(seed);
        self
    }

    /// Attach the project-wide crossref registry to this context.
    ///
    /// Book mode (P5) calls this on each chapter's reconstructed resume
    /// context, after all chapters have paused and the registry has been
    /// aggregated; P8's preview analyzer will feed the same field from a
    /// cheaper pre-engine producer. Matches the
    /// [`with_chapter_seed`](Self::with_chapter_seed) builder idiom.
    pub fn with_cross_chapter_crossref_registry(
        mut self,
        registry: std::sync::Arc<ProjectCrossrefIndex>,
    ) -> Self {
        self.cross_chapter_crossref_registry = Some(registry);
        self
    }

    /// Get the output path for this render
    ///
    /// Priority:
    /// 1. Custom output path from options
    /// 2. Document's output path
    /// 3. Format-determined path from input
    pub fn output_path(&self) -> PathBuf {
        if let Some(ref path) = self.options.output_path {
            return path.clone();
        }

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

    /// Check if this is a native Rust pipeline render
    pub fn is_native(&self) -> bool {
        self.format.native_pipeline
    }
}

impl AnalysisContext for RenderContext<'_> {
    fn add_diagnostic(&mut self, msg: DiagnosticMessage) {
        self.diagnostics.push(msg);
    }
}

/// Result of a render operation
#[derive(Debug)]
pub struct RenderResult {
    /// Primary output file
    pub output_file: PathBuf,

    /// Additional files produced (lib/, resources, etc.)
    pub supporting_files: Vec<PathBuf>,

    /// Warnings generated during rendering
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::DocumentInfo;

    fn make_test_project() -> ProjectContext {
        ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![DocumentInfo::from_path("/project/doc.qmd")],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        }
    }

    fn make_test_project_with_output_dir() -> ProjectContext {
        ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: false,
            files: vec![DocumentInfo::from_path("/project/doc.qmd")],
            output_dir: PathBuf::from("/project/_site"),

            ..Default::default()
        }
    }

    // === BinaryDependencies tests ===

    #[test]
    fn test_binary_dependencies_new() {
        let deps = BinaryDependencies::new();
        assert!(deps.dart_sass.is_none());
        assert!(deps.pandoc.is_none());
        assert!(!deps.has_sass());
        assert!(!deps.has_pandoc());
    }

    #[test]
    fn test_binary_dependencies_default() {
        let deps = BinaryDependencies::default();
        assert!(deps.dart_sass.is_none());
        assert!(deps.esbuild.is_none());
        assert!(deps.pandoc.is_none());
        assert!(deps.typst.is_none());
    }

    #[test]
    fn test_binary_dependencies_has_sass_with_path() {
        let deps = BinaryDependencies {
            dart_sass: Some(PathBuf::from("/usr/bin/sass")),
            ..Default::default()
        };
        assert!(deps.has_sass());
        assert!(!deps.has_pandoc());
    }

    #[test]
    fn test_binary_dependencies_has_pandoc_with_path() {
        let deps = BinaryDependencies {
            pandoc: Some(PathBuf::from("/usr/bin/pandoc")),
            ..Default::default()
        };
        assert!(!deps.has_sass());
        assert!(deps.has_pandoc());
    }

    #[test]
    fn test_binary_dependencies_clone() {
        let deps = BinaryDependencies {
            dart_sass: Some(PathBuf::from("/usr/bin/sass")),
            pandoc: Some(PathBuf::from("/usr/bin/pandoc")),
            ..Default::default()
        };
        let cloned = deps.clone();
        assert_eq!(deps.dart_sass, cloned.dart_sass);
        assert_eq!(deps.pandoc, cloned.pandoc);
    }

    // === RenderOptions tests ===

    #[test]
    fn test_render_options_default() {
        let options = RenderOptions::default();
        assert!(!options.verbose);
        assert!(!options.execute);
        assert!(!options.use_freeze);
        assert!(options.output_path.is_none());
    }

    #[test]
    fn test_render_options_clone() {
        let options = RenderOptions {
            verbose: true,
            execute: true,
            use_freeze: false,
            output_path: Some(PathBuf::from("/output")),
        };
        let cloned = options.clone();
        assert_eq!(options.verbose, cloned.verbose);
        assert_eq!(options.execute, cloned.execute);
        assert_eq!(options.output_path, cloned.output_path);
    }

    // === RenderContext tests ===

    #[test]
    fn test_render_context_output_path() {
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();

        let ctx = RenderContext::new(&project, &doc, &format, &binaries);
        let output = ctx.output_path();

        assert_eq!(output, PathBuf::from("/project/doc.html"));
    }

    #[test]
    fn test_render_context_custom_output() {
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();

        let options = RenderOptions {
            output_path: Some(PathBuf::from("/custom/output.html")),
            ..Default::default()
        };

        let ctx = RenderContext::new(&project, &doc, &format, &binaries).with_options(options);
        let output = ctx.output_path();

        assert_eq!(output, PathBuf::from("/custom/output.html"));
    }

    #[test]
    fn test_render_context_document_output() {
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd").with_output("/project/custom.html");
        let format = Format::html();
        let binaries = BinaryDependencies::new();

        let ctx = RenderContext::new(&project, &doc, &format, &binaries);
        let output = ctx.output_path();

        // Document output takes priority when no custom option is set
        assert_eq!(output, PathBuf::from("/project/custom.html"));
    }

    #[test]
    fn test_render_context_output_path_with_output_dir() {
        let project = make_test_project_with_output_dir();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();

        let ctx = RenderContext::new(&project, &doc, &format, &binaries);
        let output = ctx.output_path();

        // When project has output_dir different from dir, output goes there
        assert_eq!(output, PathBuf::from("/project/_site/doc.html"));
    }

    #[test]
    fn test_render_context_is_native_html() {
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();

        let ctx = RenderContext::new(&project, &doc, &format, &binaries);
        assert!(ctx.is_native());
    }

    #[test]
    fn test_render_context_is_native_pdf() {
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::pdf();
        let binaries = BinaryDependencies::new();

        let ctx = RenderContext::new(&project, &doc, &format, &binaries);
        assert!(!ctx.is_native());
    }

    #[test]
    fn test_render_context_pipeline_profile_docx() {
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::docx();
        let binaries = BinaryDependencies::new();

        let ctx = RenderContext::new(&project, &doc, &format, &binaries);
        assert_eq!(
            ctx.pipeline_profile,
            crate::format::PipelineProfile::Pandoc("docx".to_string())
        );
    }

    #[test]
    fn test_render_context_add_diagnostic() {
        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();

        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        assert!(ctx.diagnostics.is_empty());

        ctx.add_diagnostic(DiagnosticMessage::warning("Test warning".to_string()));
        assert_eq!(ctx.diagnostics.len(), 1);
    }

    // === RenderResult tests ===

    #[test]
    fn test_render_result() {
        let result = RenderResult {
            output_file: PathBuf::from("/output/doc.html"),
            supporting_files: vec![
                PathBuf::from("/output/lib/styles.css"),
                PathBuf::from("/output/lib/script.js"),
            ],
            warnings: vec!["Warning 1".to_string()],
        };

        assert_eq!(result.output_file, PathBuf::from("/output/doc.html"));
        assert_eq!(result.supporting_files.len(), 2);
        assert_eq!(result.warnings.len(), 1);
    }

    #[test]
    fn test_render_result_debug() {
        let result = RenderResult {
            output_file: PathBuf::from("/output.html"),
            supporting_files: vec![],
            warnings: vec![],
        };

        let debug = format!("{:?}", result);
        assert!(debug.contains("RenderResult"));
        assert!(debug.contains("output_file"));
    }
}
