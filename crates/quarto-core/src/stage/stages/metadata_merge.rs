/*
 * stage/stages/metadata_merge.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Merge project, directory, document, and runtime metadata.
 */

//! Merge metadata layers into a single flattened config.
//!
//! The layers (project, extension, `_metadata.yml` chain, document, runtime)
//! and their order are computed by [`crate::metadata_layers`], which the
//! format resolver shares; this stage flattens each layer for the target
//! format (`format.{target}.*`), adjusts its paths and merges them, lowest
//! to highest precedence.
//!
//! After this stage, `doc.ast.meta` contains the fully merged and
//! format-flattened config. Downstream stages (AST transforms, rendering)
//! can read metadata without knowing about the layering.

use std::path::Path;

use async_trait::async_trait;
use quarto_config::{
    LIST_JOIN_KEYS, MergedConfig, SCALAR_LIST_KEYS, coerce_list_join_keys, coerce_list_join_layers,
    dedup_scalar_list_keys, normalize_scalar_list_keys, resolve_format_config,
};
use quarto_pandoc_types::{ConfigMapEntry, ConfigValue, ConfigValueKind};
use quarto_source_map::{By, SourceInfo};
use quarto_system_runtime::SystemRuntime;

use crate::format::format_key_for_layer;
use crate::metadata_layers::{
    DocumentLayer, ExtensionFormatLookup, LayerInputs, LayerKind, MetadataLayer,
    collect_metadata_layers, extension_format_layer,
};
use crate::project::adjust_paths_to_project_root;
use crate::stage::{
    EventLevel, PipelineData, PipelineDataKind, PipelineError, PipelineStage, StageContext,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::stage::{JsonTraceObserver, SummaryTraceObserver};
use crate::trace_event;

/// Flatten one collected layer for `base_format`, rewrite its marked
/// paths into pivot form and mark path-shaped format values.
///
/// Returns the prepared layer and the missing-css diagnostics marking
/// produced. The project layer's diagnostics are dropped here (the
/// orchestrator reports them once per project render,
/// `missing_project_css_diagnostics`, not once per page).
fn prepare_layer(
    layer: &MetadataLayer,
    base_format: &str,
    target_format: &str,
    project_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> (ConfigValue, Vec<quarto_error_reporting::DiagnosticMessage>) {
    use crate::project::format_paths::mark_format_path_values;

    // A format name with variants or modifiers (`latex+without`, `html-smart`) or an
    // extension prefix (`foo-typst`, GH #1630) is its own entry in a `format:` map, as in
    // Quarto 1: only that exact entry applies to it, at every layer, and the base entry's
    // settings never do (plan 2.1).
    let base_format = format_key_for_layer(base_format, target_format);

    // Q1's `fixupMergeableScalars`: one string at these keys is a one-element
    // list, per layer and before the layer is flattened, so layers combine
    // (plan 2.2).
    let config = normalize_scalar_list_keys(&layer.config, SCALAR_LIST_KEYS);
    // Q1's array rule for `theme`: a string beside a list in one layer joins
    // it (plan 2.3).
    let config = coerce_list_join_keys(&config, LIST_JOIN_KEYS);

    match layer.kind {
        // Extension metadata fills gaps below the project; its `!path`
        // values are relative to the extension dir.
        LayerKind::ExtensionContribution => {
            let mut flattened = resolve_format_config(&config, base_format);
            adjust_paths_to_project_root(&mut flattened, &layer.base_dir, project_dir);
            (flattened, Vec::new())
        }
        // Project config paths are relative to the project root. Marking
        // runs after the `!path` adjustment so explicit Path values are
        // rebased exactly once (bd-format-css-not-copied-crn3bjdz;
        // generalized for bd-oejuizi9 / GH #455, see project/format_paths.rs).
        LayerKind::Project => {
            let mut flattened = resolve_format_config(&config, base_format);
            adjust_paths_to_project_root(&mut flattened, project_dir, project_dir);
            let _ = mark_format_path_values(&mut flattened, project_dir, project_dir, runtime);
            (flattened, Vec::new())
        }
        // Already specific to the target format (looked up by full format
        // name), so not flattened again.
        LayerKind::ExtensionFormat => {
            let mut config = config;
            adjust_paths_to_project_root(&mut config, &layer.base_dir, project_dir);
            (config, Vec::new())
        }
        // Directory and document entries resolve against their declaring
        // file's directory. An explicit `!path` in a `_metadata.yml` was
        // already rewritten by `directory_metadata_for_document`; a
        // front-matter `!path` is rewritten here so every marked value
        // is in pivot form (bd-okqrjh8v).
        LayerKind::Directory | LayerKind::Document => {
            let mut flattened = resolve_format_config(&config, base_format);
            if layer.kind == LayerKind::Document {
                adjust_paths_to_project_root(&mut flattened, &layer.base_dir, project_dir);
            }
            let diagnostics =
                mark_format_path_values(&mut flattened, &layer.base_dir, project_dir, runtime);
            (flattened, diagnostics)
        }
        LayerKind::Runtime => (resolve_format_config(&config, base_format), Vec::new()),
    }
}

/// The `theme` the layers give an html page, flattened and path-marked as
/// for an html render (so a theme `.scss` path resolves the same way).
///
/// Q1 forwards the merged `format.html.theme` to a website\'s dashboard
/// pages, overriding even a theme the page sets for itself (its
/// `format.dashboard.theme` alone wins). q2 forwards it only when the
/// dashboard metadata has no `theme` at all (dashboard plan D5).
fn site_html_theme(
    collected: &[MetadataLayer],
    project_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Option<ConfigValue> {
    let html = crate::format::FormatIdentifier::Html.as_str();
    let mut prepared: Vec<ConfigValue> = collected
        .iter()
        .map(|layer| prepare_layer(layer, html, html, project_dir, runtime).0)
        .collect();
    coerce_list_join_layers(&mut prepared, LIST_JOIN_KEYS);
    let mut merged = MergedConfig::new(prepared.iter().collect())
        .materialize()
        .ok()?;
    dedup_scalar_list_keys(&mut merged, LIST_JOIN_KEYS);
    merged.get("theme").cloned()
}

/// Merge project, directory, document, and runtime metadata.
///
/// This stage takes a `DocumentAst` and replaces `doc.ast.meta` with the
/// fully merged and format-flattened config. It does not modify the AST
/// structure — only the metadata map.
///
/// # Input
///
/// - `DocumentAst` - Parsed Pandoc AST with source context
///
/// # Output
///
/// - `DocumentAst` - Same AST with merged metadata in `doc.ast.meta`
pub struct MetadataMergeStage;

impl MetadataMergeStage {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MetadataMergeStage {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait(?Send)]
impl PipelineStage for MetadataMergeStage {
    fn name(&self) -> &str {
        "metadata-merge"
    }

    fn input_kind(&self) -> PipelineDataKind {
        PipelineDataKind::DocumentAst
    }

    fn output_kind(&self) -> PipelineDataKind {
        PipelineDataKind::DocumentAst
    }

    async fn run(
        &self,
        input: PipelineData,
        ctx: &mut StageContext,
    ) -> Result<PipelineData, PipelineError> {
        let PipelineData::DocumentAst(mut doc) = input else {
            return Err(PipelineError::unexpected_input(
                self.name(),
                self.input_kind(),
                input.kind(),
            ));
        };

        // Merge the metadata layers, lowest to highest precedence, as
        // computed by `collect_metadata_layers` (the single place that
        // knows the order and membership; see `metadata_layers.rs`). Each
        // layer is flattened for the target format and its paths adjusted
        // before merging.
        //
        // base_format is the Pandoc format name (e.g., "html") used to flatten
        // format-specific settings from project/directory/document YAML.
        //
        // bd-y259zb57: the reveal **preview** pseudo-format (`q2-slides`) has
        // `FormatIdentifier::Html`, but the deck's options live under
        // `format.revealjs.*` (the author writes `format: revealjs`, not
        // `format: q2-slides`). Flattening on the raw identifier would bury
        // `theme:`, `incremental:`, etc., so the preview silently fell back to
        // the default reveal theme for every named theme / brand. Map the
        // reveal preview back to the `revealjs` base format so its
        // format-specific YAML is flattened the same way `q2 render` does it.
        // (`q2 render` already flattens `revealjs` because its identifier is
        // `Revealjs`; this only changes the `q2-slides` preview path.)
        let base_format = crate::format::flatten_base_format(
            &ctx.format.target_format,
            ctx.format.identifier.as_str(),
        );
        // target_format is the full format string (e.g., "acm-html") used
        // to look up extension metadata. Cloned so `ctx` stays mutably
        // borrowable for the css-marking diagnostics below.
        let target_format = ctx.format.target_format.clone();
        let target_format = target_format.as_str();

        // Project-relative paths and the like resolve against the document
        // directory.
        let document_dir = doc
            .path
            .parent()
            .map_or_else(|| ctx.project.dir.clone(), |p| p.to_path_buf());
        let is_book = ctx.project.config.project_kind == crate::project::ProjectKind::Book;
        check_extension_bundle(ctx, target_format, is_book)?;
        let collected = collect_metadata_layers(&LayerInputs {
            project: &ctx.project,
            document_path: &ctx.document.input,
            document_dir: document_dir.clone(),
            document: DocumentLayer::Parsed(&doc.ast.meta),
            extensions: Some(&ctx.extensions),
            target_format: Some(target_format),
            is_book,
            runtime: ctx.runtime.as_ref(),
        });

        // Register the YAML metadata layer files (`_quarto.yml` +
        // each `_metadata.yml`) in the document's SourceContexts
        // under their hash-based FileIds
        // (`quarto_yaml::file_id_for_filename`), so downstream
        // provenance consumers can map a merged value's `SourceInfo`
        // back to the file it was written in — listing contents-glob
        // base-dir resolution (bd-v7ixzsp5) reads this, and ariadne
        // diagnostics gain renderable spans into these files.
        //
        // Registration goes to BOTH `doc.ast_context.source_context`
        // and `doc.source_context`, appending to each in the same
        // order: `IncludeExpansionStage` keeps the two contexts'
        // sequential FileIds in lockstep (it debug-asserts parity),
        // and appending to only one would desynchronize the shared
        // index space.
        {
            // Each path is read at most once per document: extension
            // manifests are registered under two ids (below), and a read
            // per registration was most of this stage's cost on a
            // website render.
            let mut contents: std::collections::HashMap<std::path::PathBuf, Option<String>> =
                std::collections::HashMap::new();
            let mut register_as = |id: quarto_source_map::FileId, path: &std::path::Path| {
                let path_str = path.to_string_lossy().to_string();
                for source_context in [&mut doc.ast_context.source_context, &mut doc.source_context]
                {
                    // Skip when already registered (pipeline
                    // re-entry) or on the astronomically unlikely
                    // hash collision with a sequential doc-file id —
                    // `add_file_with_id` would panic on a duplicate.
                    if source_context.get_file(id).is_none() {
                        let content = contents
                            .entry(path.to_path_buf())
                            .or_insert_with(|| ctx.runtime.file_read_string(path).ok())
                            .clone();
                        source_context.add_file_with_id(id, path_str.clone(), content);
                    }
                }
            };
            let mut register = |path: &std::path::Path| {
                register_as(
                    quarto_yaml::file_id_for_filename(&path.to_string_lossy()),
                    path,
                );
            };
            if let Some(config_path) = ctx.project.config.config_path.as_deref() {
                register(config_path);
            }
            // Project-profile overlays (`_quarto-<name>.yml`) and
            // `_quarto.yml.local` (bd-fu16z22k): values merged from
            // these layers keep their own filename-hash FileIds, so
            // the files must be registered like `_quarto.yml` itself
            // or overlay-anchored diagnostics render span-less.
            for path in &ctx.project.config.profile_config_paths {
                register(path);
            }
            for layer in collected.iter().filter(|l| l.kind == LayerKind::Directory) {
                if let Some(path) = layer.source.as_deref() {
                    register(path);
                }
            }
            // Extension manifests too (bd-r64mj1aa): values merged from
            // `contributes.metadata` / `contributes.format` keep their
            // `_extension.yml`-hash FileIds, and without this registration
            // every doc-scoped diagnostic anchored in a manifest rendered
            // span-less.
            for path in &ctx.project.config.extension_manifest_paths {
                register(path);
            }
            // Each manifest's project fragment is a virtual file of its
            // own — same path and bytes, its own id — so that its values
            // resolve against the project root (bd-0x1znhgb).
            for path in &ctx.project.config.extension_manifest_paths {
                register_as(crate::config_paths::project_fragment_file_id(path), path);
            }
        }

        // Directory-metadata and front-matter path-shaped entries
        // (css / theme / include-*) resolve against their declaring
        // file's directory; marking normalizes them to document-relative
        // Path values and returns a Q-5-29 per missing css file,
        // surfaced through this document's own diagnostics
        // (bd-format-css-not-copied-crn3bjdz; bd-oejuizi9).
        let mut css_diagnostics: Vec<quarto_error_reporting::DiagnosticMessage> = Vec::new();
        let mut prepared: Vec<(LayerKind, ConfigValue)> = collected
            .iter()
            .map(|layer| {
                let (config, diagnostics) = prepare_layer(
                    layer,
                    base_format,
                    target_format,
                    &ctx.project.dir,
                    ctx.runtime.as_ref(),
                );
                css_diagnostics.extend(diagnostics);
                (layer.kind, config)
            })
            .collect();
        // Native only: the WASM VFS is not authoritative for non-qmd
        // project files (an on-disk stylesheet may simply not be
        // synced), so surfacing these there yields false warnings.
        // See the matching gate on `missing_project_css_diagnostics`
        // in the orchestrator.
        #[cfg(not(target_arch = "wasm32"))]
        ctx.add_diagnostics(css_diagnostics);
        #[cfg(target_arch = "wasm32")]
        drop(css_diagnostics);

        // Q1's array rule for `theme` across layers: a string beside a list in
        // any layer joins it, lowest layer first (plan 2.3).
        {
            let mut configs: Vec<ConfigValue> = prepared.iter().map(|(_, c)| c.clone()).collect();
            coerce_list_join_layers(&mut configs, LIST_JOIN_KEYS);
            for ((_, slot), config) in prepared.iter_mut().zip(configs) {
                *slot = config;
            }
        }
        // `LanguageResolveStage` loads the `language:` files of every layer.
        ctx.language_layers = prepared
            .iter()
            .filter_map(|(_, config)| config.get("language").cloned())
            .collect();
        let has_kind = |kind: LayerKind| prepared.iter().any(|(k, _)| *k == kind);
        let layers: Vec<&ConfigValue> = prepared.iter().map(|(_, c)| c).collect();
        let dir_layer_count = prepared
            .iter()
            .filter(|(k, _)| *k == LayerKind::Directory)
            .count();

        // Merge all layers
        let layer_count = layers.len();
        let merged = MergedConfig::new(layers);
        if let Ok(mut materialized) = merged.materialize() {
            // Q1's array merge drops an exact duplicate (plan 2.2).
            dedup_scalar_list_keys(&mut materialized, SCALAR_LIST_KEYS);
            dedup_scalar_list_keys(&mut materialized, LIST_JOIN_KEYS);
            let has_ext = if has_kind(LayerKind::ExtensionFormat) {
                " + ext"
            } else {
                ""
            };
            let has_runtime = if has_kind(LayerKind::Runtime) {
                " + runtime"
            } else {
                ""
            };
            trace_event!(
                ctx,
                EventLevel::Debug,
                "merged {} metadata layers for format '{}' (project{} + {} dir + doc{})",
                layer_count,
                target_format,
                has_ext,
                dir_layer_count,
                has_runtime
            );
            doc.ast.meta = materialized;
        }
        // Note: If materialization fails (shouldn't happen with well-formed configs),
        // we silently continue with the original document metadata.

        // A dashboard page in a website takes the site's html theme when it
        // sets none itself (Q1 `format-dashboard.ts` forwards
        // `format.html.theme`; dashboard plan Phase 9).
        if base_format == crate::format::FormatIdentifier::Dashboard.as_str()
            && ctx.project.config.project_kind == crate::project::ProjectKind::Website
            && doc.ast.meta.get("theme").is_none()
            && let Some(theme) = site_html_theme(&collected, &ctx.project.dir, ctx.runtime.as_ref())
            && let ConfigValueKind::Map(ref mut entries) = doc.ast.meta.value
        {
            entries.push(ConfigMapEntry {
                key: "theme".to_string(),
                key_source: SourceInfo::generated(By::programmatic_config()),
                value: theme,
            });
        }

        // Inject resolved format name into merged metadata.
        // The Format struct doesn't cross the WASM serialization boundary,
        // so we communicate the format name via the metadata map.
        // In quarto-cli this is done via Format.identifier.kTargetFormat
        // and QUARTO_FILTER_PARAMS; we use the metadata map instead.
        if let ConfigValueKind::Map(ref mut entries) = doc.ast.meta.value {
            entries.retain(|e| e.key != "format");
            entries.push(ConfigMapEntry {
                key: "format".to_string(),
                key_source: SourceInfo::generated(By::programmatic_config()),
                value: ConfigValue::new_string(
                    &ctx.format.target_format,
                    SourceInfo::generated(By::programmatic_config()),
                ),
            });
        }

        // Check merged metadata for trace activation.
        // If `trace: true`, swap the observer to a tracing observer.
        // The trace file is written to `.quarto/trace/<stem>/latest.json`.
        activate_trace_from_metadata(&doc.ast.meta, &doc.path, ctx);

        // Resolve the `diagnostics:` suppression policy here — this is the
        // first point at which project, directory, and document layers have
        // been merged, so precedence between them is whatever the merge
        // already decided rather than a second set of rules. The policy is
        // *applied* much later, in `run_pipeline`
        // (bd-lone-bracket-diagnostic-mxu41qbt).
        let (policy, policy_diagnostics) =
            crate::diagnostic_policy::DiagnosticPolicy::from_metadata(&doc.ast.meta);
        ctx.diagnostic_policy = policy;
        ctx.add_diagnostics(policy_diagnostics);

        // Q-5-37 (bd-yl1bpj82): a Q1-style brand file the merged metadata
        // never references. Checked here because this is where "is there a
        // `brand:` for this document" is finally decidable. Pushed through
        // `add_diagnostics`, so the `diagnostics:` policy resolved above
        // suppresses it like any other. Native only: the WASM VFS is not
        // authoritative for non-qmd project files, so probing for
        // `_brand.yml` there would misfire (same reasoning as the css gate
        // above).
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(diagnostic) = crate::project::unreferenced_brand_diagnostic(
            &doc.ast.meta,
            &ctx.project.dir,
            ctx.runtime.as_ref(),
        ) {
            ctx.add_diagnostics(vec![diagnostic]);
        }

        Ok(PipelineData::DocumentAst(doc))
    }
}

/// Check merged metadata for `trace: true` and activate tracing if present.
///
/// On native targets:
/// - `trace: true` installs a `JsonTraceObserver` that writes to
///   `.quarto/trace/<filename>/latest.json.gz` relative to the project
///   directory. The on-disk format is gzipped compact JSON (bd-5qnj);
///   `quarto trace show` and the trace-viewer SPA decompress
///   transparently. While replaying (`ctx.registry.is_replaying()`) or when the render
///   context suppresses trace output (the Pass-1 profile pass) it installs nothing and
///   logs one info event, so a replay cannot overwrite the trace it reads.
/// - `trace: "summary"` installs a `SummaryTraceObserver` that prints
///   to stderr.
///
/// On WASM targets: neither observer is available (both require
/// `std::fs` / `std::time::Instant`), so the no-op observer is kept and
/// a warning is logged. This preserves the invariant that `trace: true`
/// in hub-client does not crash the render.
fn activate_trace_from_metadata(
    meta: &ConfigValue,
    doc_path: &std::path::Path,
    ctx: &mut StageContext,
) {
    let trace_value = match meta.get("trace") {
        Some(v) => v,
        None => return,
    };

    let wants_json = trace_value.as_bool() == Some(true) || trace_value.is_string_value("true");
    let wants_summary = trace_value.is_string_value("summary");

    if !wants_json && !wants_summary {
        return;
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if wants_json && (ctx.suppress_trace_output || ctx.registry.is_replaying()) {
            // A replay's input usually sits at this very path, and the Pass-1 profile pass would
            // replace it before the real render runs; never overwrite it.
            trace_event!(
                ctx,
                EventLevel::Info,
                "`trace: true` is ignored here (replay or profile pass); no trace is written"
            );
        } else if wants_json {
            let stem = doc_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("document");
            let trace_dir = ctx.project.dir.join(".quarto").join("trace").join(stem);
            let trace_path = trace_dir.join("latest.json.gz");

            trace_event!(
                ctx,
                EventLevel::Info,
                "Trace enabled, writing to {}",
                trace_path.display()
            );

            let render = quarto_trace::RenderInfo {
                input_path: Some(doc_path.display().to_string()),
                format_target: Some(ctx.format.target_format.clone()),
                ..Default::default()
            };

            ctx.observer = std::sync::Arc::new(JsonTraceObserver::new(trace_path, render));
        } else if wants_summary {
            trace_event!(ctx, EventLevel::Info, "Trace enabled (summary mode)");
            ctx.observer = std::sync::Arc::new(SummaryTraceObserver::new());
        }
    }

    #[cfg(target_arch = "wasm32")]
    {
        // Avoid unused-variable warnings in the WASM branch.
        let _ = doc_path;
        let _ = wants_json;
        let _ = wants_summary;
        trace_event!(
            ctx,
            EventLevel::Warn,
            "Trace enabled in metadata, but trace output is not yet supported in the WASM build; ignoring."
        );
    }
}

/// The one emitter of extension-bundle diagnostics in this stage (plan 2.4).
///
/// - A `format:` naming an extension that is not installed fails the render
///   (Q-16-14), as Quarto 1 does; when discovery recorded a load failure for
///   that name the message says so and points at the Q-16-1 warning.
/// - An installed extension that lacks the requested format warns (Q-16-15)
///   and the bare format renders.
///
/// Plans 3.4 and 5.1 add their checks beside these.
fn check_extension_bundle(
    ctx: &mut StageContext,
    target_format: &str,
    is_book: bool,
) -> Result<(), PipelineError> {
    // Internal preview pseudo-formats (`q2-dashboard` parses as extension `q2`)
    // are not extension references.
    if crate::format::is_builtin_pseudo_format(target_format) {
        return Ok(());
    }
    match extension_format_layer(&ctx.extensions, target_format, is_book) {
        ExtensionFormatLookup::NotInstalled { name } => {
            let failed = ctx.failed_extensions.iter().find(|f| f.matches(&name));
            let builder =
                quarto_error_reporting::DiagnosticMessageBuilder::error("Extension not installed")
                    .with_code("Q-16-14");
            let diag = match failed {
                Some(f) => builder
                    .problem(format!(
                        "The extension '{name}' named in `format` is installed but failed to load."
                    ))
                    .add_detail(format!("Manifest: {}", f.manifest.display()))
                    .add_hint("See the Q-16-1 (\"Extension not loaded\") message for the cause.")
                    .build(),
                None => builder
                    .problem(format!(
                        "Unable to read the extension '{name}'. Please ensure that you provided \
                         the correct id and that the extension is installed."
                    ))
                    .build(),
            };
            Err(PipelineError::stage_error_with_diagnostics(
                "metadata-merge",
                vec![diag],
            ))
        }
        ExtensionFormatLookup::FormatAbsent {
            name,
            requested,
            offered,
        } => {
            let offers = if offered.is_empty() {
                "no formats".to_string()
            } else {
                offered
                    .iter()
                    .map(|f| format!("`{f}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            ctx.add_diagnostic(
                quarto_error_reporting::DiagnosticMessageBuilder::warning(
                    "Extension does not provide the format",
                )
                .with_code("Q-16-15")
                .problem(format!(
                    "The extension '{name}' is installed but does not provide the format \
                     `{requested}`; it offers {offers}. Rendering the bare format."
                ))
                .add_hint("Check the spelling of the format name in `format:`.")
                .build(),
            );
            Ok(())
        }
        ExtensionFormatLookup::Found(bundle, _) => {
            warn_unapplied_revealjs_plugins(ctx, target_format, &bundle);
            check_format_resources(ctx, target_format, is_book)
        }
        ExtensionFormatLookup::NoExtensionNamed => Ok(()),
    }
}

/// The selected format's `format-resources` (plan 5.1).
///
/// A listed file that does not exist fails the render for every format (Q-16-16, Quarto 1's
/// wording, with the raw string). On a route that cannot apply the key (the Pandoc-built TeX
/// route, and every non-TeX format other than Typst) a non-empty list warns once (Q-16-17).
/// The source is the extension's own bundle, never merged metadata: a document-set
/// `format-resources` is not copied on any route (a small departure from Quarto 1).
fn check_format_resources(
    ctx: &mut StageContext,
    target_format: &str,
    is_book: bool,
) -> Result<(), PipelineError> {
    use crate::format_resources::{Applies, applies, selected_resources};

    let resources = selected_resources(&ctx.extensions, target_format, is_book);
    if resources.is_empty() {
        return Ok(());
    }
    let missing: Vec<_> = resources.iter().filter(|r| !r.path.exists()).collect();
    if !missing.is_empty() {
        let diagnostics = missing
            .iter()
            .map(|r| {
                quarto_error_reporting::DiagnosticMessageBuilder::error("Format resource not found")
                    .with_code("Q-16-16")
                    .problem(format!(
                        "The referenced format resource '{}' does not exist.",
                        r.raw
                    ))
                    .build()
            })
            .collect();
        return Err(PipelineError::stage_error_with_diagnostics(
            "metadata-merge",
            diagnostics,
        ));
    }
    if applies(ctx.format.pandoc_target) == Applies::Unapplied {
        let listed = resources
            .iter()
            .map(|r| format!("`{}`", r.raw))
            .collect::<Vec<_>>()
            .join(", ");
        ctx.add_diagnostic(
            quarto_error_reporting::DiagnosticMessageBuilder::warning(
                "Format resources not applied",
            )
            .with_code("Q-16-17")
            .problem(format!(
                "`format-resources` ({listed}) cannot be applied for `{target_format}`, so the \
                 files are ignored."
            ))
            .add_hint(
                "Quarto 2 applies `format-resources` for Typst output and for PDF output built \
                 with Quarto's own LaTeX loop (leave `latex-auto-mk` unset).",
            )
            .build(),
        );
    }
    Ok(())
}

/// Q-16-18 (plan 3.4): the selected format's bundle lists `revealjs-plugins`, which q2 cannot
/// apply yet. One warning per render (the check sees only the selected format's bundle, so
/// it is once per extension). A map entry is named by its `path` or `name` key.
fn warn_unapplied_revealjs_plugins(
    ctx: &mut StageContext,
    target_format: &str,
    bundle: &quarto_pandoc_types::config_value::ConfigValue,
) {
    let Some(items) = bundle
        .get("revealjs-plugins")
        .and_then(|plugins| plugins.as_array())
    else {
        return;
    };
    let mut names: Vec<String> = Vec::new();
    for item in items {
        let name = item.as_plain_text().or_else(|| {
            ["path", "name"]
                .iter()
                .find_map(|k| item.get(k).and_then(|v| v.as_plain_text()))
        });
        if let Some(name) = name
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    if names.is_empty() {
        return;
    }
    let extension = crate::extension::discover::parse_format_descriptor(target_format)
        .extension_name
        .unwrap_or_default();
    let listed = names
        .iter()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ");
    ctx.add_diagnostic(
        quarto_error_reporting::DiagnosticMessageBuilder::warning("Reveal.js plugins not applied")
            .with_code("Q-16-18")
            .problem(format!(
                "The extension '{extension}' lists `revealjs-plugins` for `{target_format}` \
                 ({listed}); Quarto 2 cannot apply Reveal.js plugins yet, so they are ignored."
            ))
            .build(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Format;
    use crate::metadata_layers::{
        ExtensionFormatLookup, extension_contribution_layers, extension_format_layer,
    };
    use crate::project::{DocumentInfo, ProjectConfig, ProjectContext};
    use crate::stage::DocumentAst;
    use quarto_pandoc_types::pandoc::Pandoc;
    use quarto_source_map::SourceContext;
    use quarto_system_runtime::TempDir;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    // Mock runtime for testing
    struct MockRuntime;

    #[async_trait::async_trait]
    impl quarto_system_runtime::SystemRuntime for MockRuntime {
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
        fn temp_dir(&self, _template: &str) -> quarto_system_runtime::RuntimeResult<TempDir> {
            Ok(TempDir::new(PathBuf::from("/nonexistent/q2-mock-temp-dir")))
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
                "mock".to_string(),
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

    /// Helper to create a ConfigValue map from key-value pairs
    fn config_map(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
        use quarto_pandoc_types::ConfigMapEntry;
        let map_entries: Vec<ConfigMapEntry> = entries
            .into_iter()
            .map(|(k, v)| ConfigMapEntry {
                key: k.to_string(),
                key_source: SourceInfo::for_test(),
                value: v,
            })
            .collect();
        ConfigValue::new_map(map_entries, SourceInfo::for_test())
    }

    /// Helper to create a scalar string ConfigValue
    fn config_str(s: &str) -> ConfigValue {
        ConfigValue::new_string(s, SourceInfo::for_test())
    }

    /// Helper to create a scalar bool ConfigValue
    fn config_bool(b: bool) -> ConfigValue {
        ConfigValue::new_bool(b, SourceInfo::for_test())
    }

    // ============================================================================
    // Project Metadata Merging Tests
    // ============================================================================

    /// Run the stage over `trace: true` with `registry` installed; return the context so the
    /// caller can read which observer ended up installed.
    async fn run_trace_true(
        registry: Option<crate::engine::EngineRegistry>,
        suppress_trace_output: bool,
    ) -> StageContext {
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let mut ctx =
            StageContext::new(Arc::new(MockRuntime), Format::html(), project, doc).unwrap();
        if let Some(registry) = registry {
            ctx.registry = Arc::new(registry);
        }
        ctx.suppress_trace_output = suppress_trace_output;
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: config_map(vec![("trace", config_bool(true))]),
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };
        MetadataMergeStage::new()
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();
        ctx
    }

    /// Control: an ordinary render of a `trace: true` document installs the JSON trace observer
    /// (the one that asks the engines for execution records).
    #[tokio::test]
    async fn trace_true_installs_the_json_trace_observer() {
        let ctx = run_trace_true(None, false).await;
        assert!(ctx.observer.wants_execution_record());
    }

    /// KNR-6: the Pass-1 profile pass runs before the real render and must not write a trace of
    /// its own; during a replay that file is the recording being read.
    #[tokio::test]
    async fn trace_true_is_ignored_when_trace_output_is_suppressed() {
        let ctx = run_trace_true(None, true).await;
        assert!(
            !ctx.observer.wants_execution_record(),
            "a suppressed pass must not install the trace writer"
        );
    }

    /// KNR-6: a replay never writes a trace. The document still says `trace: true`, and the
    /// default trace path is where the recording being replayed usually lives, so writing there
    /// would replace it.
    #[tokio::test]
    async fn trace_true_is_ignored_while_replaying() {
        use crate::engine::{EngineRegistry, ReplayEngine};
        use quarto_trace::EngineCapture;

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(ReplayEngine::new(EngineCapture {
            engine_name: "mock-replay-engine".into(),
            input_qmd: String::new(),
            result: serde_json::json!({}),
            record: None,
            files: Vec::new(),
        })));
        let ctx = run_trace_true(Some(registry), false).await;
        assert!(
            !ctx.observer.wants_execution_record(),
            "a replay must not install the trace writer"
        );
    }

    #[tokio::test]
    async fn test_project_metadata_merging_basic() {
        // Project has title, document has author
        // Result should have both
        let runtime = Arc::new(MockRuntime);

        let project_metadata = config_map(vec![("title", config_str("Project Title"))]);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(project_metadata),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        // Document has author metadata
        let doc_metadata = config_map(vec![("author", config_str("John Doe"))]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // Both title from project and author from document should be present
        assert!(result.ast.meta.get("title").is_some());
        assert!(result.ast.meta.get("author").is_some());
        assert_eq!(
            result.ast.meta.get("title").unwrap().as_str(),
            Some("Project Title")
        );
        assert_eq!(
            result.ast.meta.get("author").unwrap().as_str(),
            Some("John Doe")
        );
    }

    #[tokio::test]
    async fn test_project_metadata_document_overrides_project() {
        // Both project and document have title
        // Document title should win
        let runtime = Arc::new(MockRuntime);

        let project_metadata = config_map(vec![("title", config_str("Project Title"))]);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(project_metadata),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        // Document also has title
        let doc_metadata = config_map(vec![("title", config_str("Document Title"))]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // Document title should override project title
        assert_eq!(
            result.ast.meta.get("title").unwrap().as_str(),
            Some("Document Title")
        );
    }

    /// GH #1001: bare execute options are folded into `execute:` per layer
    /// *before* the layers merge, so cross-layer precedence is unchanged
    /// (a document `execute:` key beats a project bare key, as in Q1) and
    /// keys from different layers combine.
    #[tokio::test]
    async fn test_bare_execute_options_fold_per_layer() {
        let runtime = Arc::new(MockRuntime);
        let project_metadata = config_map(vec![
            ("fig-format", config_str("svg")),
            ("df-print", config_str("kable")),
        ]);
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(project_metadata),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let mut ctx = StageContext::new(runtime, Format::html(), project, doc).unwrap();

        let doc_metadata = config_map(vec![
            (
                "execute",
                config_map(vec![("fig-format", config_str("pdf"))]),
            ),
            (
                "format",
                config_map(vec![(
                    "html",
                    config_map(vec![("fig-dpi", config_str("300"))]),
                )]),
            ),
        ]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };
        let output = MetadataMergeStage::new()
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();
        let meta = output.into_document_ast().unwrap().ast.meta;
        let execute = meta.get("execute").expect("execute map");

        assert_eq!(
            execute.get("fig-format").unwrap().as_str(),
            Some("pdf"),
            "document execute: beats project bare key"
        );
        assert_eq!(
            execute.get("df-print").unwrap().as_str(),
            Some("kable"),
            "project bare key survives the merge"
        );
        assert_eq!(
            execute.get("fig-dpi").unwrap().as_str(),
            Some("300"),
            "document format.html bare key folds in"
        );
    }

    #[tokio::test]
    async fn test_project_format_specific_settings_inherited() {
        // Project has format.html.toc: true
        // Document should inherit toc setting when rendering to HTML
        let runtime = Arc::new(MockRuntime);

        let project_metadata = config_map(vec![(
            "format",
            config_map(vec![("html", config_map(vec![("toc", config_bool(true))]))]),
        )]);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(project_metadata),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        // Document has no metadata
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // toc should be inherited from project's format.html settings
        assert_eq!(result.ast.meta.get("toc").unwrap().as_bool(), Some(true));
        // format name should be injected after merge
        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("html"),
            "format name should be injected after merge"
        );
    }

    #[tokio::test]
    async fn test_document_format_specific_overrides_project() {
        // Project has format.html.toc: true
        // Document has format.html.toc: false
        // Document setting should win
        let runtime = Arc::new(MockRuntime);

        let project_metadata = config_map(vec![(
            "format",
            config_map(vec![("html", config_map(vec![("toc", config_bool(true))]))]),
        )]);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(project_metadata),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        // Document has format.html.toc: false
        let doc_metadata = config_map(vec![(
            "format",
            config_map(vec![(
                "html",
                config_map(vec![("toc", config_bool(false))]),
            )]),
        )]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // Document's toc: false should override project's toc: true
        assert_eq!(result.ast.meta.get("toc").unwrap().as_bool(), Some(false));
    }

    #[tokio::test]
    async fn test_non_target_format_settings_ignored() {
        // Project has format.pdf.documentclass
        // Should be ignored when rendering to HTML
        let runtime = Arc::new(MockRuntime);

        let project_metadata = config_map(vec![
            ("title", config_str("My Doc")),
            (
                "format",
                config_map(vec![(
                    "pdf",
                    config_map(vec![("documentclass", config_str("article"))]),
                )]),
            ),
        ]);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(project_metadata),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html(); // Rendering to HTML, not PDF

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // title should be present
        assert_eq!(
            result.ast.meta.get("title").unwrap().as_str(),
            Some("My Doc")
        );
        // documentclass from pdf format should NOT be present
        assert!(result.ast.meta.get("documentclass").is_none());
        // format name should be injected after merge
        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("html"),
            "format name should be injected after merge"
        );
    }

    #[tokio::test]
    async fn test_top_level_overridden_by_format_specific() {
        // Project has top-level toc: true and format.html.toc: false
        // format.html.toc should win
        let runtime = Arc::new(MockRuntime);

        let project_metadata = config_map(vec![
            ("toc", config_bool(true)),
            (
                "format",
                config_map(vec![(
                    "html",
                    config_map(vec![("toc", config_bool(false))]),
                )]),
            ),
        ]);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(project_metadata),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // format.html.toc: false should override top-level toc: true
        assert_eq!(result.ast.meta.get("toc").unwrap().as_bool(), Some(false));
    }

    // ============================================================================
    // Runtime Metadata Tests
    // ============================================================================

    /// Mock runtime that returns configurable runtime metadata
    struct MockRuntimeWithMetadata {
        metadata: Option<serde_json::Value>,
    }

    impl MockRuntimeWithMetadata {
        fn new(metadata: serde_json::Value) -> Self {
            Self {
                metadata: Some(metadata),
            }
        }
    }

    #[async_trait::async_trait]
    impl quarto_system_runtime::SystemRuntime for MockRuntimeWithMetadata {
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
        fn temp_dir(&self, _template: &str) -> quarto_system_runtime::RuntimeResult<TempDir> {
            Ok(TempDir::new(PathBuf::from("/nonexistent/q2-mock-temp-dir")))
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
                "mock".to_string(),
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
        fn runtime_metadata(&self) -> Option<serde_json::Value> {
            self.metadata.clone()
        }
    }

    #[tokio::test]
    async fn test_runtime_metadata_applied() {
        // Runtime provides source-location, document has title
        // Both should appear in merged result
        let runtime = Arc::new(MockRuntimeWithMetadata::new(serde_json::json!({
            "source-location": "full"
        })));

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(config_map(vec![])),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_metadata = config_map(vec![("title", config_str("Hello"))]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(
            result.ast.meta.get("title").unwrap().as_str(),
            Some("Hello")
        );
        assert_eq!(
            result.ast.meta.get("source-location").unwrap().as_str(),
            Some("full")
        );
    }

    #[tokio::test]
    async fn test_runtime_metadata_overrides_document() {
        // Runtime sets toc: false, document sets toc: true
        // Runtime should win (highest precedence)
        let runtime = Arc::new(MockRuntimeWithMetadata::new(serde_json::json!({
            "toc": false
        })));

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(config_map(vec![])),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_metadata = config_map(vec![("toc", config_bool(true))]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(result.ast.meta.get("toc").unwrap().as_bool(), Some(false));
    }

    #[tokio::test]
    async fn test_runtime_metadata_overrides_project() {
        // Project sets toc: true, runtime sets toc: false
        // Runtime should win
        let runtime = Arc::new(MockRuntimeWithMetadata::new(serde_json::json!({
            "toc": false
        })));

        let project_metadata = config_map(vec![("toc", config_bool(true))]);
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(project_metadata),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(result.ast.meta.get("toc").unwrap().as_bool(), Some(false));
    }

    #[tokio::test]
    async fn test_runtime_metadata_format_specific() {
        // Runtime provides format.html.source-location: full
        // Should be flattened to source-location: full in merged result
        let runtime = Arc::new(MockRuntimeWithMetadata::new(serde_json::json!({
            "format": {
                "html": {
                    "source-location": "full"
                }
            }
        })));

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(config_map(vec![])),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(
            result.ast.meta.get("source-location").unwrap().as_str(),
            Some("full")
        );
        // format name should be injected after merge
        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("html"),
            "format name should be injected after merge"
        );
    }

    #[tokio::test]
    async fn test_runtime_scalar_format_is_tolerated_by_the_merge() {
        // F3a: `-M format:typst` puts a scalar `format` in the runtime layer.
        // The stage still picks the selected format's settings from the
        // project's and the document's `format.<key>:` maps, ignores the
        // other formats', and ends with `format` set to the format's name.
        let runtime = Arc::new(MockRuntimeWithMetadata::new(serde_json::json!({
            "format": "typst"
        })));

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(config_map(vec![(
                "format",
                config_map(vec![
                    ("typst", config_map(vec![("toc", config_bool(true))])),
                    ("html", config_map(vec![("html-only", config_bool(true))])),
                ]),
            )])),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::resolve("typst", &crate::early::EarlySettings::default()).unwrap();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: config_map(vec![(
                    "format",
                    config_map(vec![(
                        "typst",
                        config_map(vec![("number-sections", config_bool(true))]),
                    )]),
                )]),
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let output = stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(result.ast.meta.get("toc").unwrap().as_bool(), Some(true));
        assert_eq!(
            result.ast.meta.get("number-sections").unwrap().as_bool(),
            Some(true)
        );
        assert!(
            result.ast.meta.get("html-only").is_none(),
            "another format's settings must not leak in"
        );
        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("typst"),
            "format is dropped and re-injected as the name"
        );
    }

    // ============================================================================
    // Format name preservation tests
    // ============================================================================

    #[tokio::test]
    async fn test_format_name_preserved_simple_string() {
        // Document has format: q2-slides (simple string)
        // After merge, format key should be preserved so hub-client can detect it
        let runtime = Arc::new(MockRuntime);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::resolve("q2-slides", &crate::early::EarlySettings::default()).unwrap();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        // Document has format: q2-slides
        let doc_metadata = config_map(vec![
            ("title", config_str("My Slides")),
            ("format", config_str("q2-slides")),
        ]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // title should be preserved
        assert_eq!(
            result.ast.meta.get("title").unwrap().as_str(),
            Some("My Slides")
        );
        // format name should be preserved as a string
        assert!(
            result.ast.meta.get("format").is_some(),
            "format key must be preserved after metadata merge"
        );
        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("q2-slides"),
            "format value must be 'q2-slides'"
        );
    }

    #[tokio::test]
    async fn test_format_name_preserved_map_format() {
        // Document has format: { html: { toc: true } }
        // After merge, format key should contain "html"
        let runtime = Arc::new(MockRuntime);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        // Document has format: { html: { toc: true } }
        let doc_metadata = config_map(vec![(
            "format",
            config_map(vec![("html", config_map(vec![("toc", config_bool(true))]))]),
        )]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // toc should be flattened
        assert_eq!(result.ast.meta.get("toc").unwrap().as_bool(), Some(true));
        // format name should be preserved
        assert!(
            result.ast.meta.get("format").is_some(),
            "format key must be preserved after metadata merge"
        );
        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("html"),
            "format value must be 'html' (the matched format key)"
        );
    }

    #[tokio::test]
    async fn test_format_name_injected_when_no_format_key() {
        // Document has no format key at all — should still get format: "html" injected
        let runtime = Arc::new(MockRuntime);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_metadata = config_map(vec![("title", config_str("No Format"))]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("html"),
            "format name should be injected even when document has no format key"
        );
    }

    #[tokio::test]
    async fn test_format_name_preserved_extension_format() {
        // format: acm-html with Format::resolve("acm-html", &crate::early::EarlySettings::default())
        let runtime = Arc::new(MockRuntime);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::resolve("acm-html", &crate::early::EarlySettings::default()).unwrap();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        // The named extension must be installed (plan 2.4: otherwise the render fails).
        let mut formats = std::collections::HashMap::new();
        formats.insert("html".to_string(), config_map(vec![]));
        ctx.extensions.push(make_extension("acm", formats));
        let stage = MetadataMergeStage::new();

        let doc_metadata = config_map(vec![
            ("title", config_str("ACM Paper")),
            ("format", config_str("acm-html")),
        ]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("acm-html"),
            "format name should be the target_format from StageContext"
        );
    }

    #[tokio::test]
    async fn test_format_injection_uses_context_not_document() {
        // Document has format: unknown-garbage but StageContext has Format::html()
        // The injected format should be "html" (from ctx), not "unknown-garbage"
        let runtime = Arc::new(MockRuntime);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_metadata = config_map(vec![
            ("title", config_str("Bad Format")),
            ("format", config_str("unknown-garbage")),
        ]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("html"),
            "injected format should come from ctx.format.target_format, not document"
        );
    }

    #[tokio::test]
    async fn test_runtime_metadata_none_no_change() {
        // Runtime returns None — should behave exactly like existing tests
        let runtime = Arc::new(MockRuntime); // MockRuntime has default None

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::with_metadata(config_map(vec![])),
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_metadata = config_map(vec![("title", config_str("Hello"))]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(
            result.ast.meta.get("title").unwrap().as_str(),
            Some("Hello")
        );
    }

    #[tokio::test]
    async fn test_runtime_metadata_without_project_config() {
        // No project config (config: None), but runtime provides metadata
        // Runtime metadata should still be merged into document metadata
        let runtime = Arc::new(MockRuntimeWithMetadata::new(serde_json::json!({
            "source-location": "full"
        })));

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(), // No project config
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        let doc_metadata = config_map(vec![("title", config_str("Hello"))]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(
            result.ast.meta.get("title").unwrap().as_str(),
            Some("Hello")
        );
        assert_eq!(
            result.ast.meta.get("source-location").unwrap().as_str(),
            Some("full")
        );
    }

    // ============================================================================
    // Single-file format flattening bug
    // ============================================================================

    #[tokio::test]
    async fn test_single_file_format_flattening() {
        // BUG: Single-file renders (config: None, no runtime metadata) skip
        // the merge gate entirely, so format.html.toc stays nested instead
        // of being flattened to top-level toc.
        let runtime = Arc::new(MockRuntime);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(), // Single-file render, no project config
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        let stage = MetadataMergeStage::new();

        // Document has format.html.toc: true in frontmatter
        let doc_metadata = config_map(vec![(
            "format",
            config_map(vec![("html", config_map(vec![("toc", config_bool(true))]))]),
        )]);
        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta: doc_metadata,
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // After merge, toc should be flattened to top level
        assert_eq!(
            result.ast.meta.get("toc").unwrap().as_bool(),
            Some(true),
            "format.html.toc should be flattened to top-level toc for single-file renders"
        );
        // format name should be injected after merge
        assert_eq!(
            result.ast.meta.get("format").unwrap().as_str(),
            Some("html"),
            "format name should be injected after merge"
        );
    }

    // ============================================================================
    // Extension Metadata Merge Tests
    // ============================================================================

    use crate::extension::Extension;
    use crate::extension::types::{Contributes, ExtensionId};

    fn make_extension(
        name: &str,
        formats: std::collections::HashMap<String, ConfigValue>,
    ) -> Extension {
        Extension {
            id: ExtensionId::new(name),
            title: Some(name.to_string()),
            author: Some("Test".to_string()),
            version: None,
            quarto_required: None,
            path: PathBuf::from("/extensions").join(name),
            contributes: Contributes {
                formats,
                ..Default::default()
            },
        }
    }

    #[tokio::test]
    async fn test_extension_contributes_format_metadata() {
        // Extension contributes formats.html.toc: true, document has no toc
        // → merged metadata should have toc: true
        let runtime = Arc::new(MockRuntime);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        // Use from_format_string so target_format is "test-ext-html"
        let format =
            Format::resolve("test-ext-html", &crate::early::EarlySettings::default()).unwrap();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();

        // Inject extension with format name "test-ext-html" → extension "test-ext", base "html"
        let mut formats = std::collections::HashMap::new();
        formats.insert(
            "html".to_string(),
            config_map(vec![("toc", config_bool(true))]),
        );
        ctx.extensions = vec![make_extension("test-ext", formats)];

        // Now run the full MetadataMergeStage — it should pick up extension metadata
        let stage = MetadataMergeStage::new();

        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();

        if let PipelineData::DocumentAst(doc_ast) = output {
            let toc = doc_ast.ast.meta.get("toc").and_then(|v| v.as_bool());
            assert_eq!(
                toc,
                Some(true),
                "Extension toc:true should appear in merged metadata"
            );
        } else {
            panic!("Expected DocumentAst output");
        }
    }

    #[tokio::test]
    async fn test_extension_metadata_not_applied_for_plain_format() {
        // When format is just "html" (no extension prefix), no extension layer
        let runtime = Arc::new(MockRuntime);

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();

        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();

        let mut formats = std::collections::HashMap::new();
        formats.insert(
            "html".to_string(),
            config_map(vec![("toc", config_bool(true))]),
        );
        ctx.extensions = vec![make_extension("test-ext", formats)];

        let stage = MetadataMergeStage::new();

        let doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().unwrap();

        // toc should NOT be set because format is "html" not "test-ext-html"
        assert!(result.ast.meta.get("toc").is_none());
    }

    // ============================================================================
    // Typst-book default extension tests (book-projects P2)
    // ============================================================================

    /// Build a minimal stage context for a document rendered with
    /// `format_str` in a project of `project_kind`, carrying `extensions`.
    fn book_default_test_ctx(
        format_str: &str,
        project_kind: crate::project::ProjectKind,
        extensions: Vec<Extension>,
    ) -> StageContext {
        let runtime = Arc::new(MockRuntime);
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig {
                project_kind,
                ..Default::default()
            },
            is_single_file: false,
            files: vec![],
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::resolve(format_str, &crate::early::EarlySettings::default()).unwrap();
        let mut ctx = StageContext::new(runtime, format, project, doc).unwrap();
        ctx.extensions = extensions;
        ctx
    }

    fn empty_doc_ast() -> DocumentAst {
        DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        }
    }

    async fn merged_meta(ctx: &mut StageContext) -> ConfigValue {
        let stage = MetadataMergeStage::new();
        let output = stage
            .run(PipelineData::DocumentAst(empty_doc_ast()), ctx)
            .await
            .unwrap();
        output.into_document_ast().unwrap().ast.meta
    }

    #[tokio::test]
    async fn test_typst_book_default_extension_metadata_applied() {
        // Book project + bare `--to typst` → orange-book's
        // contributes.formats.typst metadata rides in with no explicit
        // extension named anywhere (Q1's zero-config default).
        let mut formats = std::collections::HashMap::new();
        formats.insert(
            "typst".to_string(),
            config_map(vec![("toc", config_bool(true))]),
        );
        let mut ctx = book_default_test_ctx(
            "typst",
            crate::project::ProjectKind::Book,
            vec![make_extension("orange-book", formats)],
        );

        let meta = merged_meta(&mut ctx).await;
        assert_eq!(
            meta.get("toc").and_then(|v| v.as_bool()),
            Some(true),
            "book + bare typst must resolve to orange-book's format metadata"
        );
    }

    #[tokio::test]
    async fn test_typst_book_default_not_applied_for_non_book() {
        // Same extension present, but a non-book project targeting typst
        // must not see orange-book's metadata.
        let mut formats = std::collections::HashMap::new();
        formats.insert(
            "typst".to_string(),
            config_map(vec![("toc", config_bool(true))]),
        );
        let mut ctx = book_default_test_ctx(
            "typst",
            crate::project::ProjectKind::Default,
            vec![make_extension("orange-book", formats)],
        );

        let meta = merged_meta(&mut ctx).await;
        assert!(
            meta.get("toc").is_none(),
            "non-book + bare typst must not resolve to orange-book"
        );
    }

    #[tokio::test]
    async fn test_typst_book_default_respects_explicit_extension_choice() {
        // Book project that names its own Typst extension gets that one —
        // the orange-book default must not piggyback on it.
        let mut other_formats = std::collections::HashMap::new();
        other_formats.insert(
            "typst".to_string(),
            config_map(vec![("toc", config_bool(true))]),
        );
        let mut orange_formats = std::collections::HashMap::new();
        orange_formats.insert(
            "typst".to_string(),
            config_map(vec![("number-sections", config_bool(true))]),
        );
        let mut ctx = book_default_test_ctx(
            "other-typst",
            crate::project::ProjectKind::Book,
            vec![
                make_extension("other", other_formats),
                make_extension("orange-book", orange_formats),
            ],
        );

        let meta = merged_meta(&mut ctx).await;
        assert_eq!(
            meta.get("toc").and_then(|v| v.as_bool()),
            Some(true),
            "explicitly-named extension's metadata must apply"
        );
        assert!(
            meta.get("number-sections").is_none(),
            "orange-book default must not apply when an extension is named explicitly"
        );
    }

    #[test]
    fn test_build_extension_metadata_layer_basic() {
        let mut formats = std::collections::HashMap::new();
        formats.insert(
            "html".to_string(),
            config_map(vec![
                ("toc", config_bool(true)),
                ("number-sections", config_bool(true)),
            ]),
        );
        let ext = make_extension("acm", formats);

        let layer = extension_format_layer(&[ext], "acm-html", false).into_found();
        assert!(layer.is_some());
        let (cv, ext_path) = layer.unwrap();
        assert_eq!(cv.get("toc").unwrap().as_bool(), Some(true));
        assert_eq!(cv.get("number-sections").unwrap().as_bool(), Some(true));
        assert_eq!(ext_path, PathBuf::from("/extensions/acm"));
    }

    #[test]
    fn test_build_extension_metadata_layer_no_match() {
        let mut formats = std::collections::HashMap::new();
        formats.insert(
            "html".to_string(),
            config_map(vec![("toc", config_bool(true))]),
        );
        let ext = make_extension("acm", formats);

        // Wrong extension name: not installed (G1's error).
        assert!(matches!(
            extension_format_layer(&[ext.clone()], "other-html", false),
            ExtensionFormatLookup::NotInstalled { name } if name == "other"
        ));

        // Plain format (no extension prefix)
        assert!(matches!(
            extension_format_layer(&[ext.clone()], "html", false),
            ExtensionFormatLookup::NoExtensionNamed
        ));

        // Right extension but wrong base format: installed, format absent (G1's warning).
        match extension_format_layer(&[ext], "acm-pdf", false) {
            ExtensionFormatLookup::FormatAbsent {
                name,
                requested,
                offered,
            } => {
                assert_eq!(name, "acm");
                assert_eq!(requested, "pdf");
                assert_eq!(offered, vec!["html".to_string()]);
            }
            other => panic!("expected FormatAbsent, got {other:?}"),
        }
    }

    #[test]
    fn test_build_extension_metadata_layer_no_extensions() {
        let layer = extension_format_layer(&[], "acm-html", false).into_found();
        assert!(layer.is_none());
    }

    #[test]
    fn test_no_extensions_existing_behavior_unchanged() {
        // Regression test: with no extensions, behavior is identical to before
        let layer = extension_format_layer(&[], "html", false).into_found();
        assert!(layer.is_none());
    }

    // === plan 3.5: a format name with variants or modifiers is its own `format:` key ===

    #[test]
    fn a_derived_target_reads_its_own_key_at_every_layer() {
        assert_eq!(
            format_key_for_layer("latex", "latex+without"),
            "latex+without"
        );
        assert_eq!(format_key_for_layer("latex", "latex-smart"), "latex-smart");
        assert_eq!(format_key_for_layer("html", "acm-html"), "acm-html");
        assert_eq!(format_key_for_layer("latex", "latex"), "latex");
        // Not derived: the preview pseudo-formats keep their base.
        assert_eq!(format_key_for_layer("html", "q2-preview"), "html");
        assert_eq!(
            format_key_for_layer("dashboard", "q2-dashboard"),
            "dashboard"
        );
        assert_eq!(format_key_for_layer("revealjs", "q2-slides"), "revealjs");
    }

    /// A document layer whose front matter is `yaml`, prepared for `target`
    /// (base `base`), as the stage prepares it.
    fn prepare_document_layer(yaml: &str, base: &str, target: &str) -> ConfigValue {
        let layer = MetadataLayer {
            kind: LayerKind::Document,
            source: None,
            config: crate::metadata_layers::document_layer_from_content(&format!(
                "---\n{yaml}\n---\n"
            )),
            base_dir: PathBuf::from("/project"),
        };
        prepare_layer(&layer, base, target, Path::new("/project"), &MockRuntime).0
    }

    // GH #1630: options under an extension format's own key apply to it, as in Quarto 1.
    #[test]
    fn an_extension_format_key_flattens_on_its_own_entry() {
        let flat = prepare_document_layer(
            "format:\n  foo-typst:\n    keep-typ: true",
            "typst",
            "foo-typst",
        );
        assert_eq!(flat.get("keep-typ").and_then(|v| v.as_bool()), Some(true));
    }

    // GH #1630: when the extension format is declared, the base key's options do not apply
    // to it (Quarto 1 ignores `typst:` when rendering `foo-typst`).
    #[test]
    fn a_declared_extension_format_ignores_the_base_key() {
        let flat = prepare_document_layer(
            "format:\n  foo-typst: default\n  typst:\n    keep-typ: true",
            "typst",
            "foo-typst",
        );
        assert_eq!(flat.get("keep-typ"), None);
    }

    // Plan 2.1: an undeclared derived key contributes nothing; the base key does not apply.
    #[test]
    fn an_undeclared_extension_format_ignores_the_base_key() {
        let flat = prepare_document_layer(
            "format:\n  typst:\n    keep-typ: true",
            "typst",
            "foo-typst",
        );
        assert_eq!(flat.get("keep-typ"), None);
    }

    // The extension's bundle is `formats[base+modifiers]` else `formats[base]`, never merged.
    #[test]
    fn extension_bundle_takes_modifiers_key_else_base_never_merged() {
        let mut formats = std::collections::HashMap::new();
        formats.insert(
            "html".to_string(),
            config_map(vec![("toc", config_bool(true)), ("a", config_bool(true))]),
        );
        formats.insert(
            "html+draft".to_string(),
            config_map(vec![("b", config_bool(true))]),
        );
        formats.insert(
            "acme-html".to_string(),
            config_map(vec![("ignored", config_bool(true))]),
        );
        let ext = make_extension("acme", formats);
        let (draft, _) = extension_format_layer(&[ext.clone()], "acme-html+draft", false)
            .into_found()
            .unwrap();
        assert!(draft.get("b").is_some());
        assert!(draft.get("a").is_none(), "html+draft replaces html");
        let (plain, _) = extension_format_layer(&[ext.clone()], "acme-html", false)
            .into_found()
            .unwrap();
        assert!(plain.get("a").is_some());
        assert!(
            plain.get("ignored").is_none(),
            "<ext>-<base> key is never read"
        );
        // An unlisted modifier falls back to the base key.
        let (other, _) = extension_format_layer(&[ext], "acme-html+other", false)
            .into_found()
            .unwrap();
        assert!(other.get("a").is_some());
    }

    // === extension `contributes.metadata` layers (bd-ad7i1pc6 Phase 5) ===

    /// The contribution layers as the stage merges them: flattened for
    /// `base_format`, paths rebased to the document directory.
    fn build_metadata_contribution_layers(
        extensions: &[Extension],
        base_format: &str,
        project_root: &Path,
    ) -> Vec<ConfigValue> {
        extension_contribution_layers(extensions)
            .iter()
            .map(|layer| {
                prepare_layer(layer, base_format, base_format, project_root, &MockRuntime).0
            })
            .collect()
    }

    fn make_metadata_extension(name: &str, metadata: ConfigValue) -> Extension {
        Extension {
            id: ExtensionId::new(name),
            title: Some(name.to_string()),
            author: Some("Test".to_string()),
            version: None,
            quarto_required: None,
            path: PathBuf::from("/project/_extensions").join(name),
            contributes: Contributes {
                metadata: Some(metadata),
                ..Default::default()
            },
        }
    }

    #[test]
    fn metadata_contribution_layer_strips_project_and_flattens_format() {
        let meta = config_map(vec![
            (
                "project",
                config_map(vec![("pre-render", config_str("x.ts"))]),
            ),
            ("author-notice", config_str("from extension")),
            (
                "format",
                config_map(vec![("html", config_map(vec![("toc", config_bool(true))]))]),
            ),
        ]);
        let ext = make_metadata_extension("meta-ext", meta);

        let layers = build_metadata_contribution_layers(&[ext], "html", Path::new("/project"));
        assert_eq!(layers.len(), 1);
        let layer = &layers[0];
        assert!(
            layer.get("project").is_none(),
            "`project` is a project-config concern, merged in parse_config"
        );
        assert_eq!(
            layer.get("author-notice").and_then(|v| v.as_str()),
            Some("from extension")
        );
        // `format.html.*` flattens for the html render, like every
        // other metadata layer.
        assert_eq!(layer.get("toc").and_then(|v| v.as_bool()), Some(true));
        assert!(layer.get("format").is_none());
    }

    #[test]
    fn metadata_contribution_layer_rebases_path_values_to_document_dir() {
        let css = ConfigValue {
            value: ConfigValueKind::Path("assets/extra.css".to_string()),
            source_info: SourceInfo::for_test(),
            merge_op: Default::default(),
        };
        let meta = config_map(vec![("css", css)]);
        let ext = make_metadata_extension("meta-ext", meta);

        let layers = build_metadata_contribution_layers(&[ext], "html", Path::new("/project"));
        assert_eq!(layers.len(), 1);
        assert_eq!(
            // `css` is a scalar-list key: a string is a one-element list (plan 2.2).
            layers[0]
                .get("css")
                .and_then(|v| v.as_array())
                .and_then(|items| items.first())
                .and_then(|v| v.as_str()),
            Some("_extensions/meta-ext/assets/extra.css"),
            "Path-kind values rebase ext dir → document dir"
        );
    }

    #[test]
    fn metadata_contribution_layer_absent_when_only_project_key() {
        let meta = config_map(vec![(
            "project",
            config_map(vec![("pre-render", config_str("x.ts"))]),
        )]);
        let ext = make_metadata_extension("meta-ext", meta);
        let layers = build_metadata_contribution_layers(&[ext], "html", Path::new("/project"));
        assert!(layers.is_empty());
    }

    #[tokio::test]
    async fn metadata_contribution_reaches_merged_doc_meta_below_document() {
        let runtime = Arc::new(MockRuntime);
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let mut ctx = StageContext::new(runtime, Format::html(), project, doc).unwrap();
        ctx.extensions = vec![make_metadata_extension(
            "meta-ext",
            config_map(vec![
                ("author-notice", config_str("from extension")),
                ("subtitle", config_str("extension subtitle")),
            ]),
        )];

        let mut doc_ast = DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc::default(),
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };
        // The document sets its own subtitle — it must win.
        doc_ast.ast.meta = config_map(vec![("subtitle", config_str("doc subtitle"))]);

        let stage = MetadataMergeStage::new();
        let output = stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();
        let result = output.into_document_ast().unwrap();

        assert_eq!(
            result
                .ast
                .meta
                .get("author-notice")
                .and_then(|v| v.as_str()),
            Some("from extension"),
            "extension metadata fills gaps in document metadata"
        );
        assert_eq!(
            result.ast.meta.get("subtitle").and_then(|v| v.as_str()),
            Some("doc subtitle"),
            "document metadata wins over extension metadata"
        );
    }

    #[test]
    fn test_extension_format_shortcode_paths_rebased_through_merge() {
        // Extension contributes formats.html.shortcodes: [handler.lua]
        // After mark_path_valued_keys (Phase 3.1), these become ConfigValueKind::Path.
        // build_extension_metadata_layer should preserve the Path kind so that
        // adjust_paths_to_project_root() can rebase them during full merge.
        let shortcodes_array = ConfigValue {
            value: ConfigValueKind::Array(vec![ConfigValue {
                value: ConfigValueKind::Path("handler.lua".to_string()),
                source_info: SourceInfo::for_test(),
                merge_op: Default::default(),
            }]),
            source_info: SourceInfo::for_test(),
            merge_op: Default::default(),
        };

        let mut formats = std::collections::HashMap::new();
        formats.insert(
            "html".to_string(),
            config_map(vec![("shortcodes", shortcodes_array)]),
        );
        let ext = make_extension("myext", formats);

        let layer = extension_format_layer(&[ext], "myext-html", false).into_found();
        assert!(layer.is_some());
        let (cv, ext_path) = layer.unwrap();
        assert_eq!(ext_path, PathBuf::from("/extensions/myext"));

        // Verify shortcodes key is present with Path-typed entries
        let sc = cv.get("shortcodes").expect("shortcodes key should exist");
        let items = sc.as_array().expect("shortcodes should be an array");
        assert_eq!(items.len(), 1);
        match &items[0].value {
            ConfigValueKind::Path(p) => assert_eq!(p, "handler.lua"),
            other => panic!("Expected Path, got {:?}", other),
        }
    }
}
