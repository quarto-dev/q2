/*
 * stage/stages/mod.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Concrete pipeline stage implementations.
 */

//! Concrete pipeline stage implementations.
//!
//! This module contains the actual stage implementations that make up
//! the Quarto render pipeline:
//!
//! - [`ParseDocumentStage`] - Parse QMD content to Pandoc AST
//! - [`MetadataMergeStage`] - Merge project/directory/document/runtime metadata
//! - [`ListingItemInfoStage`] - Auto-fill `meta.listing-item.*` (L1, `bd-izqh`)
//! - [`DocumentProfileStage`] - Extract a static profile at the pipeline checkpoint
//! - [`UnwrapProfileStage`] - Hand the AST back to downstream stages
//! - [`EngineExecutionStage`] - Execute code cells via knitr/jupyter/markdown
//! - [`UserFiltersStage`] - Apply user-specified filters (Lua, JSON, citeproc)
//! - [`AstTransformsStage`] - Apply Quarto-specific AST transforms
//! - [`RenderHtmlBodyStage`] - Render AST to HTML body
//! - [`ApplyTemplateStage`] - Apply HTML template to rendered body

mod apply_template;
mod ast_transforms;
mod attribution_generate;
// Bootstrap JS is a native-only stage: hub-client's iframe-per-render
// preview blows away stateful Bootstrap components, and excluding the
// stage on WASM keeps the 80KB bundle out of the WASM binary. See the
// module's own docs for the full rationale.
#[cfg(not(target_arch = "wasm32"))]
mod bootstrap_js;
// Capture-splice (bd-lucp): preview-time AST-level injection of
// server-recorded engine output. Built on the same EngineCapture
// wire format that bd-45yw uses for replay, but consumed via
// `quarto_core::engine::capture_splice` rather than `ReplayEngine`.
mod capture_splice;
// Clipboard-JS injection (Phase 2 of bd-1tl09): vendors the
// clipboard.js library as a Project-scoped artifact when copy-code is
// enabled. Same WASM-exclusion reasoning as `bootstrap_js`: the
// hub-client preview reinitializes its iframe on every render and
// gains nothing from the runtime injection.
// Bibliography placement after the post user filters (GH #1221): moves the
// `#refs` div the post-bucket citeproc filter appends into
// `#quarto-appendix`. Included on native and WASM.
mod appendix_bibliography;
mod authored_metadata;
#[cfg(not(target_arch = "wasm32"))]
mod clipboard_js;
mod code_highlight;
mod compile_theme_css;
mod document_profile;
mod engine_execution;
// Equation-number encoding (bd-vlhi2zkj): turns the reserved
// `quarto-eq-number` attribute into `\tag{N}` / ` \qquad(N)` / a sibling
// label for the selected math renderer. Runs after user post filters so
// Lua can rewrite the attribute first. Included on native and WASM.
mod equation_number;
mod include_expansion;
mod include_resolve;
mod inline_table_css;
mod keep_md;
mod language_resolve;
mod link_resolution;
// lmd ("lua+md") exploration spike: rewrites `{lmd}` cells into displayed,
// desugared Lua. See claude-notes/plans/2026-10-12-lmd-exploration.md.
pub(crate) mod listing_item_info;
// Listing resolution ahead of `lmd-execute` and the user pre-filters, so
// `meta.listings.<id>` is populated for Lua consumers (bd-2oqen84t).
mod listing_resolve;
mod lmd_desugar;
mod lmd_execute;
mod source_conversion;
// Math-mode stage: injects a math-rendering JS engine (MathJax / KaTeX)
// when the document contains Math elements. Included on both native
// and WASM pipelines (math display is safe under iframe reinit).
mod math_js;
// Native MathML (bd-3evfzwal): converts every `Inline::Math` with
// quarto-math when `html-math-method: mathml`; leftovers fall back to
// MathJax via math_js. Included on native and WASM.
mod math_ml;
mod metadata_merge;
// Pandoc-hybrid leg's writer stage. `prepare()` is pure and ungated (it builds
// the `PandocRequest` for the native executor and the wasm host alike);
// process spawning, disk extraction of the share tree and the typst pre-step
// stay native-only inside the module.
mod pandoc_write;
// R1: ungated (builds the `PandocRequest`; no process, no `std::fs`), so it
// is testable natively and shared with the wasm pipeline.
mod pandoc_prepare;
mod parse_document;
mod pre_engine_sugaring;
mod prefetch_remote_images;
mod rasterize_svg_images;
pub(crate) mod record_splice;
mod render_html;
mod unexecuted_cell_count;
// book-projects P2c: flushes queued resource copies (images, etc.)
// through a real `OutputSink` before `TypstCompileStage` shells out to
// `typst compile`. Native-only, like `pandoc_write`/`typst_compile` —
// exists only on the Pandoc-hybrid Typst leg.
#[cfg(not(target_arch = "wasm32"))]
mod resource_copy_flush;
mod resource_report;
// Tabsets-sync JS injection (bd-toc-tabset-titles-zq93gjvf): vendors
// the grouped-tabset sync module as a Project-scoped artifact whenever
// Bootstrap is active. Same WASM-exclusion reasoning as `bootstrap_js`.
mod dashboard_js;
#[cfg(not(target_arch = "wasm32"))]
mod search_capture;
#[cfg(not(target_arch = "wasm32"))]
mod tabsets_js;
// pandoc-hybrid-typst Phase 2: compiles PandocWriteStage's intermediate
// `.typ` output to PDF via a real `typst compile` subprocess. Native-only
// for the same reason as `pandoc_write`: shells out to a real binary, no
// WASM equivalent.
#[cfg(not(target_arch = "wasm32"))]
mod typst_compile;
// Plan 4.1: the `.tex` fixup pass over Pandoc's LaTeX output; reads and rewrites the file.
#[cfg(not(target_arch = "wasm32"))]
mod tex_compile;
#[cfg(not(target_arch = "wasm32"))]
mod tex_fixup;
mod unwrap_profile;
mod user_filters;

pub use apply_template::{ApplyTemplateConfig, ApplyTemplateStage};
pub use ast_transforms::AstTransformsStage;
pub use attribution_generate::AttributionGenerateStage;
#[cfg(not(target_arch = "wasm32"))]
pub use bootstrap_js::BootstrapJsStage;
pub use capture_splice::{CaptureSpliceStage, RECORD_STALENESS_KIND};
#[cfg(not(target_arch = "wasm32"))]
pub use clipboard_js::ClipboardJsStage;
pub use record_splice::SpliceReport;
// The embedded clipboard library + init handler bytes, re-exported for the
// native revealjs scaffold to register as `js:revealjs:*` assets (bd-lg6t6qfy).
// Native-only: like `ClipboardJsStage`, reveal copy is functional in `q2 render`
// but inert in the WASM preview / hub-client iframe (parity with plain HTML).
pub use appendix_bibliography::AppendixBibliographyStage;
pub use authored_metadata::AuthoredMetadataStage;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use clipboard_js::{CLIPBOARD_JS, CODE_COPY_INIT_JS};
pub use code_highlight::CodeHighlightStage;
pub use compile_theme_css::{
    CompileThemeCssStage, SassPerfCounters, print_sass_stats_if_enabled, sass_cache_version,
    sass_perf_counters, theme_fingerprint,
};
pub use document_profile::DocumentProfileStage;
pub use engine_execution::{
    ENGINE_CAPTURE_KIND, ENGINE_CAPTURE_RECORD_KIND, ENGINE_RECORD_KIND, EngineExecutionStage,
    merge_execute_scope,
};
pub use equation_number::{
    EQ_NUMBER_LABEL_CLASS, EQ_SIBLING_NUMBER_CLASS, EquationNumberStage, NumberEncoding,
};
pub use include_expansion::{
    IncludeExpansionStage, collect_include_paths, expand_document_includes, extract_include_path,
};
pub use include_resolve::{IncludeInlineFoldStage, IncludeResolveStage};
pub use inline_table_css::{InlineTableCssStage, inline_table_css};
pub use keep_md::KeepMdStage;
pub use language_resolve::LanguageResolveStage;
pub use link_resolution::LinkResolutionStage;
pub use listing_item_info::ListingItemInfoStage;
pub use listing_resolve::ListingResolveStage;
pub use lmd_desugar::LmdDesugarStage;
pub use lmd_execute::LmdExecuteStage;
pub use math_js::{DEFAULT_KATEX_URL_BASE, DEFAULT_MATHJAX_URL, MathEngine, MathJsStage};
pub use math_ml::MathMlStage;
pub use metadata_merge::MetadataMergeStage;
pub use pandoc_prepare::PandocPrepareStage;
#[cfg(not(target_arch = "wasm32"))]
pub use pandoc_write::{
    PANDOC_INVOCATION_KIND, pandoc_invocation_payload, resolve_and_gate_pandoc, retain_failed_json,
    retain_temp_json_unless_success,
};
pub use pandoc_write::{PandocWriteStage, PreparedPandoc, TypstPrepInputs};
pub(crate) use pandoc_write::{
    epub_extra_args, has_level_one_heading, insert_typst_section_numbering, meta_path_files,
    request_path, resolve_brand_modes, shift_heading_level_by_for, stage_lua_brand,
    typst_bibliography_files, typst_template_files,
};
pub use prefetch_remote_images::{PrefetchRemoteImagesStage, REMOTE_DIR, REMOTE_SRC_ATTR};
pub use rasterize_svg_images::{RASTER_DIR, RASTER_SRC_ATTR, RasterizeSvgImagesStage};
pub use unexecuted_cell_count::{UnexecutedCellCountStage, count_engine_cells};
// Pure, so ungated (the wasm host classifies a completion with it); the path
// `stages::classify_pandoc_completion` is unchanged.
pub use crate::pandoc_filters::diagnostics::classify_pandoc_completion;
pub use dashboard_js::DashboardJsStage;
pub use parse_document::ParseDocumentStage;
pub use pre_engine_sugaring::PreEngineSugaringStage;
pub use render_html::RenderHtmlBodyStage;
#[cfg(not(target_arch = "wasm32"))]
pub use resource_copy_flush::ResourceCopyFlushStage;
pub use resource_report::ResourceReportStage;
#[cfg(not(target_arch = "wasm32"))]
pub use search_capture::SearchCaptureStage;
pub use source_conversion::SourceConversionStage;
#[cfg(not(target_arch = "wasm32"))]
pub use tabsets_js::TabsetsJsStage;
#[cfg(not(target_arch = "wasm32"))]
pub use tex_compile::{
    AUX_EXTENSIONS, CompileLock, HostTexSettings, QuartoExec, StopReason, TexCompileStage,
    TexEvent, TexPolicy, TexProgress, TexProgressSink, begin_compile, tex_engine_available,
};
#[cfg(not(target_arch = "wasm32"))]
pub use tex_fixup::TexFixupStage;
#[cfg(not(target_arch = "wasm32"))]
pub use typst_compile::TypstCompileStage;
pub use unwrap_profile::UnwrapProfileStage;
pub use user_filters::UserFiltersStage;
