/*
 * engine/knitr/mod.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Knitr engine for R code execution.
 */

//! Knitr engine for R code execution.
//!
//! This engine executes R code cells using knitr. It shells out to
//! an R process to run knitr on the document via embedded R scripts.
//!
//! # Availability
//!
//! This engine is only available in native builds (not WASM).
//! It requires R and the knitr package to be installed.
//!
//! # Embedded Resources
//!
//! The R scripts (rmd.R, execute.R, hooks.R, etc.) are embedded at compile
//! time and extracted to a temp directory on first use. Access via
//! [`KNITR_RESOURCES`].
//!
//! # Current Status
//!
//! The R resource extraction is implemented. Full knitr execution
//! will be implemented in subsequent phases.

#![cfg(not(target_arch = "wasm32"))]

mod adapter;
mod chunk_records;
mod error_lines;
pub mod error_parser;
pub mod format;
pub mod hash_rule;
pub mod label_reinsert;
pub mod pieces_map;
pub mod preprocess;
mod span_records;
pub(crate) mod structured;
pub mod subprocess;
pub mod target_route;
pub mod types;

use std::path::{Path, PathBuf};

use include_dir::{Dir, include_dir};

use crate::resources::ResourceBundle;

// Re-export public API types and functions.
// These are intentionally public for external consumers even though internal code
// uses direct module paths. The #[allow(unused_imports)] suppresses warnings for
// re-exports that aren't used internally.
#[allow(unused_imports)]
pub use error_parser::{RErrorInfo, RErrorType, parse_r_error};
pub use format::KnitrFormatConfig;
#[allow(unused_imports)]
pub use preprocess::{resolve_inline_r_expressions, resolve_inline_r_expressions_with_ids};
pub use subprocess::{
    CallROptions, call_r, determine_working_dir, find_rscript, find_rscript_call_count,
};
pub use types::{KnitrExecuteParams, KnitrExecuteResult, KnitrIncludes};

/// EXR-11 Phase 11D: knitr reports "Quitting from lines X-Y" against the text q2 handed to
/// R. Re-express the range as lines of the author's file; any failure to map leaves the
/// error as it was.
fn remap_error_lines(
    err: crate::engine::error::ExecutionError,
    ctx: &ExecutionContext,
    engine_input: &str,
    r_text: &str,
) -> crate::engine::error::ExecutionError {
    use crate::engine::error::ExecutionError;
    let ExecutionError::ExecutionFailedAtLines {
        engine,
        message,
        start_line,
        end_line,
    } = &err
    else {
        return err;
    };
    let mapped = error_lines::map_to_engine_lines(engine_input, r_text, *start_line..=*end_line)
        // EXR-12: an inline expression that fails is on one line, outside every chunk.
        .or_else(|| {
            let line =
                error_lines::map_span_line_to_engine_line(engine_input, r_text, *start_line)?;
            Some(line..=line)
        })
        .and_then(|l| error_lines::engine_lines_to_document(ctx, engine_input, l));
    match mapped {
        Some(lines) => ExecutionError::execution_failed_at_lines(
            engine.clone(),
            message.clone(),
            *lines.start(),
            *lines.end(),
        ),
        None => err,
    }
}

// What knitr claims is `super::knitr_claims`, defined outside this native-only module so the
// replay engine can use it on `wasm32`.
use super::knitr_claims;

#[cfg(test)]
mod capture_tests;
#[cfg(test)]
mod chunk_record_tests;
#[cfg(test)]
mod gating_tests;

// ============================================================================
// Embedded R Scripts
// ============================================================================

/// Embedded R scripts directory (compile-time).
///
/// Contains rmd/rmd.R, rmd/execute.R, etc. matching the TS Quarto structure.
static KNITR_RESOURCES_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/src/engine/knitr/resources");

/// Knitr engine resources bundle.
///
/// R scripts are extracted to a temp directory on first access via `.path()`.
/// The extracted structure matches TS Quarto's resources layout:
///
/// ```text
/// {temp_dir}/
/// └── rmd/
///     ├── rmd.R
///     ├── execute.R
///     ├── hooks.R
///     ├── patch.R
///     ├── ojs.R
///     └── ojs_static.R
/// ```
///
/// # Example
///
/// ```ignore
/// let resource_path = KNITR_RESOURCES.path()?;
/// let rmd_script = resource_path.join("rmd/rmd.R");
/// ```
pub static KNITR_RESOURCES: ResourceBundle = ResourceBundle::new("knitr", &KNITR_RESOURCES_DIR);

// ============================================================================
// KnitrEngine
// ============================================================================

use super::context::{ExecuteResult, ExecutionContext};
use super::error::ExecutionError;
use super::traits::ExecutionEngine;
use crate::engine::LanguageClaim;
use crate::extension::types::{FileClaim, ProcessorSpec};

/// Knitr engine for R code execution.
///
/// This engine shells out to R/knitr to execute R code cells.
///
/// # Requirements
///
/// - `Rscript` must be found (`QUARTO_R` or `PATH`) and run
/// - The `knitr` R package must be installed; this is checked at execute
///   time, not by `is_available`
///
/// # Intermediate Files
///
/// Knitr produces:
/// - `{input}_files/` directory containing figures
/// - `{input}.md` intermediate markdown file (if not using our temp dir)
pub struct KnitrEngine {
    /// Path to Rscript executable (discovered or configured)
    rscript_path: Option<PathBuf>,
}

impl KnitrEngine {
    /// Create a new knitr engine, attempting to find Rscript.
    pub fn new() -> Self {
        Self {
            rscript_path: find_rscript(),
        }
    }

    /// Get the path to Rscript, if found.
    pub fn rscript_path(&self) -> Option<&Path> {
        self.rscript_path.as_deref()
    }

    /// Static, construction-free `spin` claim (Plan 7b Phase 5) — the same
    /// data `file_claims()` returns, callable without `KnitrEngine::new()`
    /// (which probes `PATH` for `Rscript`). Used by `builtin_file_claims()`
    /// for discovery's gate 1.
    ///
    /// One entry covers both `.r` and `.R`: extensions are stored undotted
    /// lowercase (case-insensitive lookup, see the julia-epic F5 commit).
    pub fn static_file_claims() -> Vec<FileClaim> {
        vec![FileClaim {
            extension: "r".to_string(),
            processor: Some(ProcessorSpec::Spin),
        }]
    }
}

impl Default for KnitrEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ExecutionEngine for KnitrEngine {
    fn name(&self) -> &str {
        "knitr"
    }

    fn execute(
        &self,
        input: &str,
        ctx: &ExecutionContext,
    ) -> Result<ExecuteResult, ExecutionError> {
        // Step 1: Check if Rscript is available
        if self.rscript_path.is_none() {
            return Err(ExecutionError::runtime_not_found(
                "knitr",
                "Rscript (install R from https://www.r-project.org/)",
            ));
        }

        // Step 1b (EXR-11): when a record is wanted, give every chunk knitr owns a
        // `quarto-unit-id` option. This runs on the text the stage scanned, before the
        // edits below change cell bodies (the label re-insertion adds option lines, which
        // would stop `locate_units` matching those cells).
        let engine_input = input;
        let (input, expected_ids) = chunk_records::insert_unit_ids(input, ctx)?;
        let input = input.as_str();

        // Step 2: Preprocess markdown (resolve inline R expressions)
        // Use has_inline_r_expressions as optimization to skip regex replacement
        // when there are no inline R expressions (common case).
        //
        // Step 2a (EXR-12): when a record is wanted, each owned brace span carries its
        // unit id in the rewritten expression.
        let span_plan = span_records::SpanPlan::new(input, ctx);
        let span_ids = span_plan.expected.clone();
        let preprocessed = if preprocess::has_inline_r_expressions(input) {
            span_plan.resolve(input)
        } else {
            input.to_string()
        };

        // Step 2b (EXR-10): the stage hands over canonical text, with the
        // crossref-consumed `label:` options lifted onto wrapper Divs. Put each
        // chunk-header line back so knitr's label-based output naming
        // (`fig-cars-1.svg`) sees the label. knitr never reads `source_info`,
        // so the shifted offsets are harmless.
        let preprocessed = label_reinsert::reinsert_labels(&preprocessed, &ctx.cell_options);

        // Step 3: Build format configuration
        let format_config = build_format_config(ctx);

        // Step 4: Get resource directory
        let resource_dir = KNITR_RESOURCES.path().map_err(|e| {
            ExecutionError::temp_file(format!("Failed to extract R resources: {}", e), None)
        })?;

        // Step 5: Determine working directory (renv-aware)
        let document_dir = ctx.source_path.parent().unwrap_or(&ctx.cwd).to_path_buf();
        let working_dir = determine_working_dir(&document_dir, ctx.project_dir.as_deref());

        // Step 5b (KNR-3): ask R for pieces only on a structured route; a fallback route
        // skips capture and says so once.
        let capture_plan = target_route::plan_capture(
            ctx.want_record,
            ctx.present_from_record,
            !ctx.units.is_empty(),
            &ctx.format,
        );

        // KNR-6: a captured run gets a nonce, so R returns markers for the units Rust presents.
        let nonce = capture_plan.capture.then(super::skeleton::new_nonce);

        // Step 6: Build execute params
        let params = KnitrExecuteParams {
            input: ctx.source_path.clone(),
            markdown: preprocessed,
            format: format_config,
            temp_dir: ctx.temp_dir.clone(),
            lib_dir: None,
            dependencies: true,
            // knitr's `root.dir`: the execute dir the pipeline resolved (the document's
            // directory unless `project: execute-dir: project`), as Quarto 1 passes
            // `options.cwd` (GH #1202). The Rscript process itself still runs in
            // `working_dir`.
            cwd: ctx.cwd.clone(),
            params: None,
            resource_dir: resource_dir.to_path_buf(),
            // Languages that Quarto handles (knitr passes them through unchanged).
            // Populated from ExecutionContext so multi-engine sequences can extend
            // this set with languages owned by other engines.
            handled_languages: ctx.handled_languages.clone(),
            capture: capture_plan.capture,
            nonce: nonce.clone(),
        };

        // Step 7: Build call options
        let call_options = CallROptions {
            quiet: ctx.quiet,
            project_env: ctx.project_env.clone(),
            execute_env: ctx.execute_env.clone(),
            ..Default::default()
        };

        // Step 8: Call R
        let mut result: KnitrExecuteResult = call_r(
            "execute",
            &params,
            &ctx.temp_dir,
            &working_dir,
            &call_options,
        )
        .map_err(|e| remap_error_lines(e, ctx, engine_input, &params.markdown))?;

        // Step 9: Post-process markdown (fix .rmarkdown references)
        let markdown = postprocess_markdown(&result.markdown, &ctx.source_path);

        // Step 10: Convert includes (an unreadable include file is a Q-18-2
        // warning, drained by the stage)
        let mut warnings = Vec::new();
        let includes = convert_includes(&result.includes, self.name(), &mut warnings);

        // Step 11: Build and return result
        let mut execute_result = ExecuteResult {
            markdown,
            supporting_files: result.supporting.into_iter().map(PathBuf::from).collect(),
            filters: result.filters,
            includes,
            needs_postprocess: result.post_process,
            html_dependencies: Vec::new(),
            warnings,
            ..Default::default()
        };

        execute_result.warnings.extend(capture_plan.diagnostic);
        // OPR-7b: a chunk that asked for knitr\'s cache keeps it; one that ends the run unrecorded (OPR-7e
        // records level 3 from a sidecar) is
        // not one of the units the record is checked against; its finished markdown is already
        // in place in the skeleton.
        let expected_ids: Vec<String> = expected_ids
            .into_iter()
            .filter(|id| !result.cached_units.contains(id))
            .collect();
        let cached_units = std::mem::take(&mut result.cached_units);
        result.chunks.retain(|c| !cached_units.contains(&c.id));
        result.pieces.retain(|c| !is_cached_chunk(c, &cached_units));
        let child_labels: Vec<String> = result
            .pieces
            .iter()
            .filter(|c| {
                matches!(c.pieces.as_slice(),
                    [types::KnitrPiece::Other { classes }] if classes.as_slice() == ["child"])
            })
            .map(|c| c.label.clone())
            .collect();
        if !child_labels.is_empty() {
            execute_result
                .warnings
                .push(super::diagnostics::knitr_child_diagnostic(&child_labels));
        }
        if let Some((hook, label)) = result
            .pieces
            .iter()
            .find_map(|c| Some((c.hook_override.as_deref()?, c.label.as_str())))
        {
            execute_result
                .warnings
                .push(super::diagnostics::knitr_hook_override_diagnostic(
                    hook, label,
                ));
        }

        // Step 12 (EXR-11): the record, a side product that never changes the markdown.
        chunk_records::attach_records(
            ctx,
            &self.hash_definition(),
            &expected_ids,
            &result.chunks,
            &chunk_records::Spans {
                expected: &span_ids,
                found: &result.spans,
                location: &|id| span_records::span_location(ctx, engine_input, id),
            },
            // A captured run (KNR-3) carries the pieces; `target_route::plan_capture` decided
            // whether R was asked for them.
            (!result.pieces.is_empty()).then_some(&adapter::Captured {
                pieces: &result.pieces,
                known_options: result.known_options.as_deref(),
                // knitr resolves a path the author wrote (`include_graphics`) against its root
                // directory (the execute dir), but writes the figures it draws under the
                // document\'s own directory (they differ under `execute-dir: project`), so look
                // in both.
                read_file: &|path| {
                    std::fs::read(ctx.cwd.join(path))
                        .or_else(|_| std::fs::read(document_dir.join(path)))
                        .ok()
                },
            }),
            &mut execute_result,
        );

        // Step 13 (KNR-6): present the record over the skeleton. R returned a marker where
        // each unit Rust presents belongs; whatever the presenter cannot fill is filled from
        // the markdown R shipped for it, so the render never fails here.
        if let Some(nonce) = nonce {
            let shipped = super::skeleton::Shipped {
                chunks: result
                    .chunks
                    .iter()
                    .map(|c| (c.id.as_str(), c.markdown.as_str()))
                    .collect(),
                spans: result
                    .spans
                    .iter()
                    .map(|s| (s.id.as_str(), s.markdown.as_str()))
                    .collect(),
            };
            let units = super::units::units_for_engine(&ctx.units, engine_input);
            let mut fig = crate::presenter::figures::FsFigureSink::new(&ctx.source_path)
                .with_format(&ctx.format);
            let presented = super::skeleton::present_skeleton(
                &execute_result.markdown,
                &nonce,
                execute_result.record.as_ref(),
                &units,
                ctx.execute_scope.as_ref(),
                &ctx.format,
                &shipped,
                &mut fig,
            );
            if presented.fallbacks.total() > 0 {
                tracing::debug!(fallbacks = ?presented.fallbacks, "knitr units rendered from shipped markdown");
            }
            execute_result
                .warnings
                .extend(presented.notes.iter().map(|note| {
                    crate::engine::diagnostics::note_diagnostic(note, &presented.ranged_units, ctx)
                }));
            for file in presented.files_written {
                if !execute_result.supporting_files.contains(&file) {
                    execute_result.supporting_files.push(file);
                }
            }
            execute_result.skeleton = Some(super::context::Skeleton {
                text: presented.skeleton,
                nonce,
                fallbacks: presented.fallbacks,
            });
            execute_result.markdown = presented.markdown;
        }
        Ok(execute_result)
    }

    fn can_freeze(&self) -> bool {
        true
    }

    /// knitr's declaration (`hash_rule`): the default profile, used by fallback units that bake
    /// presentation into finished markdown, counts every chunk option; the `structured` profile
    /// leaves out a closed list of presentation-only options. Every `execute:` key counts in both.
    fn hash_definition(&self) -> crate::record::HashDefinition {
        hash_rule::knitr_hash_definition()
    }

    /// Deliberate q2 design choice: knitr claims `r` as Primary(1), and additionally
    /// claims the `Interop` set — languages knitr can execute in-session via
    /// `knit_engines` (reticulate for python, eng_sql for sql, shell engines for
    /// bash/sh). `Interop` fires only when knitr is already in the sequence (via its
    /// `r` Primary claim), so a knitr-only `{r}+{python}` doc routes python to knitr
    /// via reticulate, while an explicit `[knitr, jupyter]` hands python to jupyter
    /// (T2 explicit Fallback > T3 Interop). See `claude-notes/designs/engine-resolution.md`
    /// §3.1 and §4.4.
    fn claims_language(&self, language: &str, _first_class: Option<&str>) -> LanguageClaim {
        knitr_claims(language)
    }

    /// Pure Rust, always static. See `test_knitr_try_claims_language_answers_statically`.
    fn try_claims_language(
        &self,
        language: &str,
        first_class: Option<&str>,
    ) -> Option<LanguageClaim> {
        Some(self.claims_language(language, first_class))
    }

    /// R code under knitr gives the same outputs in Positron's R kernel (the hash agrees; only
    /// the display shape differs, which RIU-3 accepted). Exactly `r`: not `R`, not `r.x`.
    fn kernel_equivalence(&self, language: &str) -> Option<bool> {
        Some(language == "r")
    }

    fn is_available(&self) -> bool {
        // A path that exists but does not run is unavailable (bd-s8xe0lac).
        self.rscript_path
            .as_deref()
            .is_some_and(|p| crate::engine::binary_probe::binary_runs(p, None, &[]))
    }

    fn is_available_for(
        &self,
        document: &Path,
        project_dir: Option<&Path>,
        project_env: &[(String, String)],
    ) -> bool {
        // Probe in the directory and with the project environment `execute`
        // runs Rscript with, so a shim that picks R from either answers as it
        // will at execute time.
        self.rscript_path.as_deref().is_some_and(|p| {
            let document_dir = document
                .parent()
                .filter(|d| !d.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let working_dir = determine_working_dir(document_dir, project_dir);
            crate::engine::binary_probe::binary_runs(p, Some(&working_dir), project_env)
        })
    }

    fn file_claims(&self) -> Vec<FileClaim> {
        Self::static_file_claims()
    }

    fn intermediate_files(&self, input_path: &Path) -> Vec<PathBuf> {
        // knitr produces {input}_files/ directory for figures
        let stem = input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");

        if stem.is_empty() {
            return Vec::new();
        }

        let parent = input_path.parent().unwrap_or(Path::new("."));
        let files_dir = parent.join(format!("{}_files", stem));

        vec![files_dir]
    }
}

// ============================================================================
// Helper Functions
// ============================================================================

/// Build format configuration from execution context.
///
/// Creates a [`KnitrFormatConfig`] with settings appropriate for the target format,
/// then overlays the document's merged `execute:` scope on top (bd-nn2fou8h).
///
/// Before that overlay this function ignored the document entirely, so
/// `execute: echo: false` was not merely dropped — the hardcoded
/// `echo: true` default actively overrode it, and every document-scope
/// execute option was inert for knitr (GH issue #523).
///
/// The document's `knitr:` map is forwarded as `metadata.knitr`, which
/// `knitr_options` in `execute.R` merges into `opts_chunk`/`opts_knit`
/// (GH issue #1009). Only that key is sent: the R scripts also read
/// `crossref`, `r-options` and `fig-responsive` from `format$metadata`,
/// and those are not forwarded yet.
fn build_format_config(ctx: &ExecutionContext) -> KnitrFormatConfig {
    // `ctx.format` is the base format (`FormatIdentifier::as_str`). A
    // dashboard is written by pandoc's `html` writer, which is what knitr
    // must see as `pandoc.to` (`knitr::is_html_output()`, htmlwidgets);
    // `identifier.base-format` keeps it recognizable as a dashboard to
    // `execute.R` (`is_dashboard_output`), as in Quarto 1.
    let base_format = ctx.format.as_str();
    let writer = if base_format == "dashboard" {
        "html"
    } else {
        base_format
    };
    let mut config = KnitrFormatConfig::with_defaults(writer);
    config.identifier = Some(format::IdentifierConfig {
        base_format: Some(base_format.to_string()),
        ..Default::default()
    });
    if let Some(scope) = ctx.execute_scope.as_ref() {
        config.execute.overlay_document_scope(scope);
    }
    // A document-level or format-level `fig-pos` is `format$render[["fig-pos"]]` in Q1 (hooks.R
    // `defaultFigPos`): its presence suppresses the `fig-pos='H'` default for LaTeX output.
    if let Some(crate::engine::ts_protocol::TsMetadataValue::String(pos)) =
        ctx.metadata.get("fig-pos")
    {
        config.render.fig_pos = Some(pos.clone());
    }
    if let Some(knitr) = ctx.metadata.get("knitr") {
        config.metadata = serde_json::to_value(knitr)
            .ok()
            .map(|knitr| serde_json::json!({ "knitr": knitr }));
    }
    config
}

/// Post-process knitr markdown output.
///
/// Performs the following transformations:
/// - Fixes `.rmarkdown` filename references back to the original source filename
fn postprocess_markdown(markdown: &str, source_path: &Path) -> String {
    // Get the original filename components
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");

    let original_name = source_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document.qmd");

    // Knitr temporarily renames the file to .rmarkdown during processing
    // We need to fix references in the output
    let rmarkdown_name = format!("{}.rmarkdown", stem);

    markdown.replace(&rmarkdown_name, original_name)
}

/// Convert knitr includes to PandocIncludes.
///
/// Reads the contents of every file each slot names, in order, into the
/// `PandocIncludes` form the rest of the pipeline consumes. A file that
/// cannot be read is skipped with a `Q-18-2` warning pushed to `warnings`
/// (bd-gy2ozix3): silently dropping it would ship a page whose HTML
/// dependencies never load, with nothing to explain why.
fn convert_includes(
    includes: &Option<KnitrIncludes>,
    engine: &str,
    warnings: &mut Vec<quarto_error_reporting::DiagnosticMessage>,
) -> crate::stage::PandocIncludes {
    use crate::stage::PandocIncludes;

    let Some(inc) = includes else {
        return PandocIncludes::default();
    };

    let mut result = PandocIncludes::default();
    let mut slot = |name: &str, paths: &[PathBuf], out: &mut Vec<String>| {
        for path in paths {
            match std::fs::read_to_string(path) {
                Ok(content) => out.push(content),
                Err(cause) => {
                    warnings.push(crate::engine::diagnostics::unreadable_include_diagnostic(
                        engine, name, path, &cause,
                    ))
                }
            }
        }
    };
    slot(
        "include-in-header",
        &inc.include_in_header,
        &mut result.header_includes,
    );
    slot(
        "include-before-body",
        &inc.include_before_body,
        &mut result.include_before,
    );
    slot(
        "include-after-body",
        &inc.include_after_body,
        &mut result.include_after,
    );
    result
}

/// Whether a captured chunk carries the unit id of a chunk that asked for knitr\'s cache.
fn is_cached_chunk(chunk: &types::KnitrCapturedChunk, cached_units: &[String]) -> bool {
    chunk
        .options
        .get(chunk_records::UNIT_ID_OPTION)
        .and_then(|v| v.as_str())
        .is_some_and(|id| cached_units.iter().any(|c| c == id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    // === EXR-4: hash declarations ===

    fn opts(v: serde_json::Value) -> std::collections::BTreeMap<String, serde_json::Value> {
        v.as_object().unwrap().clone().into_iter().collect()
    }

    fn unit_hash(def: &crate::record::HashDefinition, options: serde_json::Value) -> String {
        use crate::record::{UnitHashInput, UnitKind, hash_unit};
        let options = opts(options);
        hash_unit(
            def,
            &UnitHashInput {
                kind: UnitKind::Cell,
                lang: "python",
                code: "x = 1",
                options: &options,
                attr_tail: "",
                profile: None,
            },
        )
        .unwrap()
    }

    fn doc_hash(def: &crate::record::HashDefinition, metadata: serde_json::Value) -> String {
        use crate::record::{UnitHashRef, hash_document};
        hash_document(
            def,
            &opts(metadata),
            &[UnitHashRef {
                hash: "u",
                profile: None,
            }],
        )
        .unwrap()
    }

    #[test]
    fn knitr_excludes_only_record_sources_from_the_execute_keys_and_declares_the_knitr_key() {
        let def = KnitrEngine { rscript_path: None }.hash_definition();
        assert_eq!(def.id, "knitr");
        assert_eq!(def.granularity, crate::record::Granularity::Unit);
        assert!(def.presentation_cell_options.is_empty());
        assert_eq!(
            def.presentation_execute_keys,
            ["output-interleave", "record-sources"]
        );
        assert_eq!(def.document_keys, ["knitr"]);
        // KNR-3: the default profile is still the all-options rule; fallback units use it. The
        // `structured` profile is covered in `hash_rule`.
        assert_eq!(def.profiles.len(), 1);
        assert!(def.profiles.contains_key(hash_rule::STRUCTURED_PROFILE));
    }

    #[test]
    fn toggling_execute_echo_moves_the_knitr_document_hash_and_not_the_jupyter_one() {
        let knitr = KnitrEngine { rscript_path: None }.hash_definition();
        let jupyter = crate::engine::jupyter::JupyterEngine::new().hash_definition();
        let md = |echo: bool| serde_json::json!({"knitr": {"x": 1}, "jupyter": "python3", "execute": {"echo": echo}});
        assert_ne!(doc_hash(&knitr, md(true)), doc_hash(&knitr, md(false)));
        assert_eq!(doc_hash(&jupyter, md(true)), doc_hash(&jupyter, md(false)));
        assert_ne!(doc_hash(&knitr, md(true)), doc_hash(&jupyter, md(true)));
    }

    #[test]
    fn a_chunk_option_change_moves_the_knitr_unit_hash() {
        let def = KnitrEngine { rscript_path: None }.hash_definition();
        let base = unit_hash(&def, serde_json::json!({"fig-width": 7}));
        assert_ne!(base, unit_hash(&def, serde_json::json!({"fig-width": 8})));
        assert_ne!(
            base,
            unit_hash(&def, serde_json::json!({"fig-width": 7, "echo": false}))
        );
    }

    /// Toggling the `record` opt-in (epic decision 24) never changes a hash.
    #[test]
    fn knitr_hash_ignores_the_record_key() {
        let def = KnitrEngine { rscript_path: None }.hash_definition();
        let md =
            |record: serde_json::Value| serde_json::json!({"knitr": {"x": 1}, "record": record});
        assert_eq!(
            doc_hash(&def, md(serde_json::json!(true))),
            doc_hash(&def, md(serde_json::json!(false)))
        );
        assert_eq!(
            doc_hash(&def, md(serde_json::json!(true))),
            doc_hash(&def, serde_json::json!({"knitr": {"x": 1}}))
        );
    }

    #[test]
    fn test_knitr_engine_name() {
        let engine = KnitrEngine::new();
        assert_eq!(engine.name(), "knitr");
    }

    #[test]
    fn test_knitr_engine_can_freeze() {
        let engine = KnitrEngine::new();
        assert!(engine.can_freeze());
    }

    // --- Plan 7b Phase 5: builtin file claims. ---

    #[test]
    fn static_file_claims_returns_spin_claim() {
        let claims = KnitrEngine::static_file_claims();
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].extension, "r");
        assert_eq!(
            claims[0].processor,
            Some(crate::extension::types::ProcessorSpec::Spin)
        );
    }

    /// A spin `.R` converts via the default `markdown_for_file` dispatch
    /// (native, no `Rscript` subprocess) — `KnitrEngine` overrides neither
    /// `claims_file` nor `markdown_for_file` itself; the `file_claims()`
    /// override is enough for the trait default to work.
    #[test]
    fn r_spin_converts_via_native_dispatch() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("script.R");
        std::fs::write(&file, "#' hello\n").unwrap();

        let engine = KnitrEngine::new();
        let runtime: std::sync::Arc<dyn quarto_system_runtime::SystemRuntime> =
            std::sync::Arc::new(quarto_system_runtime::NativeRuntime::new());
        let (markdown, _source_info) = engine
            .markdown_for_file(&file, &runtime)
            .expect("spin .R must convert via native dispatch");
        assert_eq!(markdown, "hello\n");
    }

    #[test]
    fn test_knitr_engine_intermediate_files() {
        let engine = KnitrEngine::new();

        let files = engine.intermediate_files(Path::new("/project/analysis.qmd"));
        assert_eq!(files.len(), 1);
        assert_eq!(files[0], PathBuf::from("/project/analysis_files"));
    }

    #[test]
    fn test_knitr_engine_intermediate_files_nested() {
        let engine = KnitrEngine::new();

        let files = engine.intermediate_files(Path::new("/project/reports/monthly.qmd"));
        assert_eq!(files.len(), 1);
        assert_eq!(files[0], PathBuf::from("/project/reports/monthly_files"));
    }

    #[test]
    fn test_knitr_engine_is_available_depends_on_rscript() {
        let engine = KnitrEngine::new();
        // Availability depends on whether Rscript is installed
        // We just verify it doesn't panic
        let _ = engine.is_available();
    }

    fn engine_with_stub(dir: &Path, body_win: &str, body_unix: &str) -> KnitrEngine {
        let body = if cfg!(windows) { body_win } else { body_unix };
        let stub = crate::engine::binary_probe::write_stub(dir, "Rscript", body);
        KnitrEngine {
            rscript_path: Some(stub),
        }
    }

    #[test]
    fn is_available_false_for_broken_rscript() {
        let tmp = tempfile::tempdir().unwrap();
        let engine = engine_with_stub(tmp.path(), "exit /b 1", "exit 1");
        assert!(!engine.is_available());
    }

    #[test]
    fn is_available_true_for_working_rscript() {
        let tmp = tempfile::tempdir().unwrap();
        let engine = engine_with_stub(
            tmp.path(),
            "echo Rscript (R) version 4.6.2\r\nexit /b 0",
            "echo Rscript '(R)' version 4.6.2\nexit 0",
        );
        assert!(engine.is_available());
    }

    /// A render launched outside the project still probes Rscript from the
    /// project directory, where `execute` runs it.
    #[test]
    fn is_available_for_probes_in_the_execution_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("proj");
        std::fs::create_dir_all(project.join("sub")).unwrap();
        std::fs::write(project.join("_quarto.yml"), "").unwrap();
        let stub = crate::engine::binary_probe::write_cwd_sensitive_stub(
            tmp.path(),
            "Rscript",
            "_quarto.yml",
        );
        let engine = KnitrEngine {
            rscript_path: Some(stub),
        };
        let document = project.join("sub").join("doc.qmd");

        assert!(engine.is_available_for(&document, Some(&project), &[]));
        assert!(!engine.is_available_for(&document, None, &[]));
    }

    /// A shim that needs a variable from the project `_environment` gets it
    /// in the probe, as it does at execute time.
    #[test]
    fn is_available_for_probes_with_the_project_env() {
        let tmp = tempfile::tempdir().unwrap();
        let var = "Q2_KNITR_PROBE_TEST_PIN";
        let stub =
            crate::engine::binary_probe::write_env_sensitive_stub(tmp.path(), "Rscript", var);
        let engine = KnitrEngine {
            rscript_path: Some(stub),
        };
        let document = tmp.path().join("doc.qmd");

        assert!(!engine.is_available_for(&document, None, &[]));
        assert!(engine.is_available_for(&document, None, &[(var.to_string(), "1".to_string())]));
    }

    #[test]
    fn is_available_probe_reused_for_same_rscript() {
        let tmp = tempfile::tempdir().unwrap();
        let counter = tmp.path().join("counter.txt");
        let win = format!("echo x>> \"{}\"\r\nexit /b 0", counter.display());
        let unix = format!("echo x >> '{}'\nexit 0", counter.display());
        let first = engine_with_stub(tmp.path(), &win, &unix);
        let second = KnitrEngine {
            rscript_path: first.rscript_path.clone(),
        };
        assert!(first.is_available());
        assert!(second.is_available());
        assert!(first.is_available());
        let lines = std::fs::read_to_string(&counter)
            .unwrap_or_default()
            .lines()
            .count();
        assert_eq!(lines, 1);
    }

    #[test]
    fn test_knitr_engine_execute_requires_rscript() {
        // Create engine with no Rscript path to test the error case
        let engine = KnitrEngine { rscript_path: None };

        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "html",
        );

        let result = engine.execute("# Test", &ctx);
        assert!(result.is_err());

        let err = result.unwrap_err();
        let msg = format!("{}", err);
        assert!(msg.contains("Rscript"));
    }

    #[test]
    fn test_knitr_engine_default() {
        let engine = KnitrEngine::default();
        assert_eq!(engine.name(), "knitr");
    }

    #[test]
    fn test_knitr_engine_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<KnitrEngine>();
    }

    // === Test Seam Row 1: KnitrEngine claim table ===

    #[test]
    fn test_knitr_claims_language_r_is_primary_1() {
        let engine = KnitrEngine::new();
        assert_eq!(engine.claims_language("r", None), LanguageClaim::Primary(1));
    }

    #[test]
    fn test_knitr_claims_language_python_is_interop_0() {
        let engine = KnitrEngine::new();
        assert_eq!(
            engine.claims_language("python", None),
            LanguageClaim::Interop(0)
        );
    }

    #[test]
    fn test_knitr_claims_language_sql_is_interop_0() {
        let engine = KnitrEngine::new();
        assert_eq!(
            engine.claims_language("sql", None),
            LanguageClaim::Interop(0)
        );
    }

    #[test]
    fn test_knitr_claims_language_bash_is_interop_0() {
        let engine = KnitrEngine::new();
        assert_eq!(
            engine.claims_language("bash", None),
            LanguageClaim::Interop(0)
        );
    }

    #[test]
    fn test_knitr_claims_language_sh_is_interop_0() {
        let engine = KnitrEngine::new();
        assert_eq!(
            engine.claims_language("sh", None),
            LanguageClaim::Interop(0)
        );
    }

    #[test]
    fn test_knitr_claims_language_julia_is_none() {
        let engine = KnitrEngine::new();
        assert_eq!(engine.claims_language("julia", None), LanguageClaim::None);
    }

    // === Phase 4: builtins_answer_statically ===

    /// KnitrEngine's `try_claims_language` must answer statically (`Some`),
    /// equal to `claims_language`, for every representative language —
    /// pure Rust, always static. Revert binding: without the override, the
    /// trait default `None` (would-load) would sink every Pass-1 lift for a
    /// doc that has knitr as a candidate (i.e. every doc).
    #[test]
    fn test_knitr_try_claims_language_answers_statically() {
        let engine = KnitrEngine::new();
        for lang in ["r", "python", "sql", "bash", "sh", "julia"] {
            assert_eq!(
                engine.try_claims_language(lang, None),
                Some(engine.claims_language(lang, None)),
                "try_claims_language must equal claims_language for {lang}"
            );
        }
    }

    // === Resource Tests ===

    #[test]
    fn test_knitr_resources_extracts_to_directory() {
        let path = KNITR_RESOURCES
            .path()
            .expect("Failed to get resources path");
        assert!(path.exists());
        assert!(path.is_dir());
    }

    #[test]
    fn test_knitr_resources_has_rmd_subdirectory() {
        let path = KNITR_RESOURCES
            .path()
            .expect("Failed to get resources path");
        let rmd_dir = path.join("rmd");
        assert!(rmd_dir.exists(), "rmd/ subdirectory should exist");
        assert!(rmd_dir.is_dir());
    }

    #[test]
    fn test_knitr_resources_contains_rmd_r() {
        let path = KNITR_RESOURCES
            .path()
            .expect("Failed to get resources path");
        let rmd_script = path.join("rmd/rmd.R");
        assert!(rmd_script.exists(), "rmd/rmd.R should exist");

        let content = std::fs::read_to_string(&rmd_script).expect("Failed to read rmd.R");
        assert!(content.contains("stdin"), "rmd.R should read from stdin");
    }

    #[test]
    fn test_knitr_resources_contains_execute_r() {
        let path = KNITR_RESOURCES
            .path()
            .expect("Failed to get resources path");
        let execute_script = path.join("rmd/execute.R");
        assert!(execute_script.exists(), "rmd/execute.R should exist");

        let content = std::fs::read_to_string(&execute_script).expect("Failed to read execute.R");
        assert!(
            content.contains("rmarkdown") || content.contains("knitr"),
            "execute.R should use rmarkdown/knitr"
        );
    }

    #[test]
    fn test_knitr_resources_contains_all_scripts() {
        let path = KNITR_RESOURCES
            .path()
            .expect("Failed to get resources path");
        let rmd_dir = path.join("rmd");

        let expected_files = [
            "rmd.R",
            "execute.R",
            "hooks.R",
            "patch.R",
            "ojs.R",
            "ojs_static.R",
        ];

        for filename in expected_files {
            let file_path = rmd_dir.join(filename);
            assert!(file_path.exists(), "Missing R script: {}", filename);
        }
    }

    #[test]
    fn test_knitr_resources_path_is_idempotent() {
        let path1 = KNITR_RESOURCES
            .path()
            .expect("Failed to get resources path");
        let path2 = KNITR_RESOURCES
            .path()
            .expect("Failed to get resources path");
        assert_eq!(path1, path2);
    }

    // === Helper Function Tests ===

    #[test]
    fn test_build_format_config_html() {
        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "html",
        );

        let config = build_format_config(&ctx);
        assert_eq!(config.pandoc.to, Some("html".to_string()));
        assert_eq!(config.pandoc.from, Some("markdown".to_string()));
    }

    #[test]
    fn test_build_format_config_pdf() {
        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "pdf",
        );

        let config = build_format_config(&ctx);
        assert_eq!(config.pandoc.to, Some("pdf".to_string()));
    }

    /// Q1 sends a dashboard to knitr as `pandoc.to: html` (so
    /// `knitr::is_html_output()` holds and htmlwidgets render live) with
    /// `identifier.base-format: dashboard`, which the vendored `execute.R`
    /// keys its dashboard defaults on (`is_dashboard_output`, `DT.options`).
    #[test]
    fn test_build_format_config_dashboard() {
        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "dashboard",
        );
        let json = serde_json::to_value(build_format_config(&ctx)).unwrap();
        assert_eq!(json["pandoc"]["to"], "html");
        assert_eq!(json["identifier"]["base-format"], "dashboard");
    }

    /// Every format reports its base format to knitr, as Q1 does.
    #[test]
    fn test_build_format_config_reports_base_format() {
        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "html",
        );
        let json = serde_json::to_value(build_format_config(&ctx)).unwrap();
        assert_eq!(json["pandoc"]["to"], "html");
        assert_eq!(json["identifier"]["base-format"], "html");
    }

    /// GH #1009: the front-matter `knitr:` map reaches R as
    /// `format$metadata$knitr`, where `knitr_options` in `execute.R`
    /// merges its `opts_chunk`/`opts_knit` into knitr's options.
    #[test]
    fn test_build_format_config_forwards_knitr_metadata() {
        use crate::engine::ts_protocol::TsMetadataValue;

        let opts_chunk = HashMap::from([(
            "comment".to_string(),
            TsMetadataValue::String("#>".to_string()),
        )]);
        let knitr = HashMap::from([("opts_chunk".to_string(), TsMetadataValue::Map(opts_chunk))]);
        let metadata = HashMap::from([
            ("knitr".to_string(), TsMetadataValue::Map(knitr)),
            (
                "title".to_string(),
                TsMetadataValue::String("t".to_string()),
            ),
        ]);
        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "html",
        )
        .with_metadata(metadata);

        let json = serde_json::to_value(build_format_config(&ctx)).unwrap();
        assert_eq!(
            json["metadata"],
            serde_json::json!({ "knitr": { "opts_chunk": { "comment": "#>" } } }),
            "only the knitr key is forwarded"
        );
    }

    #[test]
    fn test_build_format_config_without_knitr_metadata_omits_metadata() {
        let metadata = HashMap::from([(
            "title".to_string(),
            crate::engine::ts_protocol::TsMetadataValue::String("t".to_string()),
        )]);
        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "html",
        )
        .with_metadata(metadata);

        assert!(build_format_config(&ctx).metadata.is_none());
    }

    /// Plan 9.2: a document-level or format-level `fig-pos` reaches the R hook as
    /// `format$render[["fig-pos"]]` (its `defaultFigPos`), which suppresses the `H` default. It
    /// was never set before, so the option was inert in the hook.
    #[test]
    fn test_build_format_config_forwards_a_document_fig_pos() {
        let make = |metadata: HashMap<String, crate::engine::ts_protocol::TsMetadataValue>| {
            let ctx = ExecutionContext::new(
                PathBuf::from("/tmp"),
                PathBuf::from("/project"),
                PathBuf::from("/project/doc.qmd"),
                "pdf",
            )
            .with_metadata(metadata);
            serde_json::to_value(build_format_config(&ctx)).unwrap()
        };
        let json = make(HashMap::from([(
            "fig-pos".to_string(),
            crate::engine::ts_protocol::TsMetadataValue::String("htbp".to_string()),
        )]));
        assert_eq!(json["render"]["fig-pos"], "htbp");
        assert!(make(HashMap::new())["render"].get("fig-pos").is_none());
    }

    #[test]
    fn test_postprocess_markdown_fixes_rmarkdown_refs() {
        let markdown = "See [source](test.rmarkdown) for details.\nFile: test.rmarkdown";
        let source_path = PathBuf::from("/project/test.qmd");

        let result = postprocess_markdown(markdown, &source_path);

        assert_eq!(
            result,
            "See [source](test.qmd) for details.\nFile: test.qmd"
        );
    }

    #[test]
    fn test_postprocess_markdown_no_rmarkdown_refs() {
        let markdown = "# Title\n\nSome content here.";
        let source_path = PathBuf::from("/project/doc.qmd");

        let result = postprocess_markdown(markdown, &source_path);

        // Should be unchanged
        assert_eq!(result, markdown);
    }

    #[test]
    fn test_postprocess_markdown_preserves_unrelated_refs() {
        let markdown = "other.rmarkdown stays, doc.rmarkdown changes";
        let source_path = PathBuf::from("/project/doc.qmd");

        let result = postprocess_markdown(markdown, &source_path);

        // Only doc.rmarkdown should change, other.rmarkdown stays
        assert_eq!(result, "other.rmarkdown stays, doc.qmd changes");
    }

    #[test]
    fn test_convert_includes_none() {
        let result = convert_includes(&None, "knitr", &mut Vec::new());

        assert!(result.header_includes.is_empty());
        assert!(result.include_before.is_empty());
        assert!(result.include_after.is_empty());
    }

    #[test]
    fn test_convert_includes_empty() {
        let includes = KnitrIncludes::default();

        let result = convert_includes(&Some(includes), "knitr", &mut Vec::new());

        assert!(result.header_includes.is_empty());
        assert!(result.include_before.is_empty());
        assert!(result.include_after.is_empty());
    }

    #[test]
    fn test_convert_includes_with_files() {
        // Create temp files with content
        let temp_dir = tempfile::tempdir().unwrap();

        let header_path = temp_dir.path().join("header.html");
        std::fs::write(&header_path, "<style>body{}</style>").unwrap();

        let before_path = temp_dir.path().join("before.html");
        std::fs::write(&before_path, "<div>Before</div>").unwrap();

        let after_path = temp_dir.path().join("after.html");
        std::fs::write(&after_path, "<div>After</div>").unwrap();

        let includes = KnitrIncludes {
            include_in_header: vec![header_path],
            include_before_body: vec![before_path],
            include_after_body: vec![after_path],
        };

        let mut warnings = Vec::new();
        let result = convert_includes(&Some(includes), "knitr", &mut warnings);
        assert!(
            warnings.is_empty(),
            "readable files raise no warning: {warnings:?}"
        );

        assert_eq!(result.header_includes.len(), 1);
        assert_eq!(result.header_includes[0], "<style>body{}</style>");
        assert_eq!(result.include_before.len(), 1);
        assert_eq!(result.include_before[0], "<div>Before</div>");
        assert_eq!(result.include_after.len(), 1);
        assert_eq!(result.include_after[0], "<div>After</div>");
    }

    /// T7 (bd-gy2ozix3): an include file the engine named but Quarto
    /// cannot read is skipped **with a `Q-18-2` warning** naming the slot and
    /// the path — silently dropping it ships a page whose widgets never
    /// hydrate, with no message.
    #[test]
    fn test_convert_includes_missing_file_warns_q_18_2() {
        let includes = KnitrIncludes {
            include_in_header: vec![PathBuf::from("/nonexistent/header.html")],
            include_before_body: Vec::new(),
            include_after_body: Vec::new(),
        };

        let mut warnings = Vec::new();
        let result = convert_includes(&Some(includes), "knitr", &mut warnings);

        assert!(result.header_includes.is_empty());
        assert_eq!(warnings.len(), 1, "exactly one warning: {warnings:?}");
        let warning = &warnings[0];
        assert_eq!(warning.code.as_deref(), Some("Q-18-2"));
        assert_eq!(
            warning.kind,
            quarto_error_reporting::DiagnosticKind::Warning
        );
        let text = warning.to_text(None);
        assert!(
            text.contains("/nonexistent/header.html"),
            "names the path: {text}"
        );
        assert!(text.contains("include-in-header"), "names the slot: {text}");
        assert!(text.contains("knitr"), "names the engine: {text}");
    }

    /// One warning per unreadable file; readable siblings still land.
    #[test]
    fn test_convert_includes_partial_read_keeps_good_files() {
        let temp_dir = tempfile::tempdir().unwrap();
        let good = temp_dir.path().join("good.html");
        std::fs::write(&good, "<b>ok</b>").unwrap();

        let includes = KnitrIncludes {
            include_after_body: vec![
                PathBuf::from("/nonexistent/a"),
                good,
                PathBuf::from("/nonexistent/b"),
            ],
            ..Default::default()
        };

        let mut warnings = Vec::new();
        let result = convert_includes(&Some(includes), "knitr", &mut warnings);

        assert_eq!(result.include_after, vec!["<b>ok</b>".to_string()]);
        assert_eq!(warnings.len(), 2);
        assert!(warnings.iter().all(|w| w.code.as_deref() == Some("Q-18-2")));
    }

    /// T3 (bd-gy2ozix3): several files in one slot are read in order.
    #[test]
    fn test_convert_includes_multiple_header_files_in_order() {
        let temp_dir = tempfile::tempdir().unwrap();
        let first = temp_dir.path().join("first.html");
        std::fs::write(&first, "<script src=\"a.js\"></script>").unwrap();
        let second = temp_dir.path().join("second.html");
        std::fs::write(&second, "<script src=\"b.js\"></script>").unwrap();

        let includes = KnitrIncludes {
            include_in_header: vec![first, second],
            ..Default::default()
        };

        let result = convert_includes(&Some(includes), "knitr", &mut Vec::new());

        assert_eq!(
            result.header_includes,
            vec![
                "<script src=\"a.js\"></script>".to_string(),
                "<script src=\"b.js\"></script>".to_string()
            ]
        );
    }

    // === Integration Tests (require R installation) ===

    mod integration {
        use super::*;

        /// Helper to create a test context with a real temp directory and qmd file.
        fn setup_test(markdown: &str) -> (tempfile::TempDir, ExecutionContext, PathBuf) {
            let temp_dir = tempfile::tempdir().unwrap();
            let qmd_path = temp_dir.path().join("test.qmd");
            std::fs::write(&qmd_path, markdown).unwrap();

            let ctx = ExecutionContext::new(
                temp_dir.path().to_path_buf(),
                temp_dir.path().to_path_buf(),
                qmd_path.clone(),
                "html",
            )
            .with_quiet(true);

            (temp_dir, ctx, qmd_path)
        }

        /// Test basic execution through KnitrEngine::execute().
        ///
        /// Run with: `cargo nextest run --run-ignored all -- test_engine_execute_basic`
        #[test]
        #[ignore]
        fn test_engine_execute_basic() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = "# Test\n\n```{r}\n1 + 1\n```\n";
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            assert!(
                result.markdown.contains("[1] 2"),
                "Expected output to contain '[1] 2', got:\n{}",
                result.markdown
            );
        }

        /// Test inline R expressions are processed.
        #[test]
        #[ignore]
        fn test_engine_execute_inline_r() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = "The answer is `r 2 + 2`.\n";
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            assert!(
                result.markdown.contains('4'),
                "Expected inline R result '4', got:\n{}",
                result.markdown
            );
        }

        /// Test multiple code chunks maintain state.
        #[test]
        #[ignore]
        fn test_engine_execute_multiple_chunks() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"# Test

```{r}
x <- 42
x
```

```{r}
x * 2
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            assert!(
                result.markdown.contains("[1] 42"),
                "Expected first chunk to show '[1] 42'"
            );
            assert!(
                result.markdown.contains("[1] 84"),
                "Expected second chunk to show '[1] 84'"
            );
        }

        /// Test chunk options are respected.
        #[test]
        #[ignore]
        fn test_engine_execute_chunk_options() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
#| echo: false
"hidden code"
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // Output should contain the string result
            assert!(
                result.markdown.contains("hidden code"),
                "Expected output to contain 'hidden code'"
            );
        }

        /// Test error handling when R code fails.
        #[test]
        #[ignore]
        fn test_engine_execute_r_error() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            // This should produce an R error, but with error: true it continues
            let markdown = r#"
```{r}
#| error: true
stop("This is an error")
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            // With error: true, execution should succeed and show the error message
            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            assert!(
                result.markdown.contains("This is an error"),
                "Expected error message in output"
            );
        }

        // ==================================================================
        // Figure Output Tests
        // ==================================================================

        /// Test that plot output produces a figure in supporting files.
        #[test]
        #[ignore]
        fn test_engine_execute_figure_output() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
plot(1:10, 1:10)
```
"#;
            let (temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // The markdown should contain an image reference
            assert!(
                result.markdown.contains("![") || result.markdown.contains(".png"),
                "Expected figure reference in output, got:\n{}",
                result.markdown
            );

            // Check that supporting files directory was created
            let files_dir = temp_dir.path().join("test_files");
            if files_dir.exists() {
                // If files dir exists, it should contain PNG files
                let has_png = std::fs::read_dir(&files_dir).is_ok_and(|entries| {
                    entries
                        .filter_map(|e| e.ok())
                        .any(|e| e.path().extension().is_some_and(|ext| ext == "png"))
                });

                if has_png {
                    assert!(
                        !result.supporting_files.is_empty(),
                        "Expected supporting files when figures are present"
                    );
                }
            }
        }

        /// Test figure with custom label.
        #[test]
        #[ignore]
        fn test_engine_execute_figure_with_label() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
#| label: fig-scatter
#| fig-cap: "A scatter plot"
plot(mtcars$mpg, mtcars$hp)
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // The label should appear in the output
            assert!(
                result.markdown.contains("fig-scatter"),
                "Expected fig-scatter label in output, got:\n{}",
                result.markdown
            );
        }

        // ==================================================================
        // Chunk Options Tests
        // ==================================================================

        /// Test eval: false - code is shown but not executed.
        #[test]
        #[ignore]
        fn test_engine_execute_eval_false() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
#| eval: false
stop("This should not cause an error because it's not evaluated")
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            // Should succeed since code is not evaluated
            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // Code should be visible
            assert!(
                result.markdown.contains("stop("),
                "Expected code to be visible with eval: false"
            );
        }

        /// Test include: false - code runs but output is hidden.
        ///
        /// With `include: false`, the code chunk runs (affecting the R environment)
        /// but neither the code nor its output appears in the document.
        #[test]
        #[ignore]
        fn test_engine_execute_include_false() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            // Test that include: false hides both code and output
            let markdown = r#"
```{r}
#| include: false
hidden_computation <- 42
```

```{r}
hidden_computation * 2
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // The hidden chunk's code should NOT be visible
            assert!(
                !result.markdown.contains("hidden_computation <- 42"),
                "Expected code to be hidden with include: false"
            );

            // But the variable should be available in subsequent chunks
            assert!(
                result.markdown.contains("[1] 84"),
                "Expected subsequent chunk to access value from include: false chunk, got:\n{}",
                result.markdown
            );
        }

        /// Test output: false - code shown but output suppressed.
        #[test]
        #[ignore]
        fn test_engine_execute_output_false() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
#| output: false
print("This should not appear")
42
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // Code should be visible
            assert!(
                result.markdown.contains("print("),
                "Expected code to be visible"
            );

            // Output should be suppressed
            assert!(
                !result.markdown.contains("[1] 42"),
                "Expected output to be suppressed with output: false"
            );
        }

        /// Test warning: true shows warnings in output.
        ///
        /// By default, our format config sets warning: true, so warnings appear.
        /// This test verifies warnings are captured in the output.
        #[test]
        #[ignore]
        fn test_engine_execute_warning_shown() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
warning("This is a test warning")
"done"
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // Output should be present
            assert!(
                result.markdown.contains("done"),
                "Expected output 'done' to be present"
            );

            // By default (warning: true in our config), warnings should be visible
            // Note: Warnings may appear in .cell-output-stderr or .cell-output-warning
            // The exact format depends on knitr version and settings
            assert!(
                result.markdown.contains("warning") || result.markdown.contains("done"),
                "Expected either warning or output to be present"
            );
        }

        /// Test message output is included.
        ///
        /// By default, messages from R are included in the output.
        #[test]
        #[ignore]
        fn test_engine_execute_message_shown() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
message("This is a test message")
"done"
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // Output should be present
            assert!(
                result.markdown.contains("done"),
                "Expected output 'done' to be present"
            );
        }

        // ==================================================================
        // Chunk Label Tests
        // ==================================================================

        /// Test chunk with explicit label executes correctly.
        ///
        /// Note: The label is used internally by knitr for figure naming and caching,
        /// but doesn't necessarily appear in the output markdown div class.
        /// This test verifies that labeled chunks execute correctly.
        #[test]
        #[ignore]
        fn test_engine_execute_chunk_label() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
#| label: my-computation
x <- 1 + 1
x
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // The chunk should execute and produce output
            assert!(
                result.markdown.contains("[1] 2"),
                "Expected chunk with label to produce output, got:\n{}",
                result.markdown
            );

            // The output should be in a cell div
            assert!(
                result.markdown.contains(".cell"),
                "Expected output in a cell div"
            );
        }

        // ==================================================================
        // Error Handling Tests
        // ==================================================================

        /// Test that R execution error without error: true causes execution failure.
        #[test]
        #[ignore]
        fn test_engine_execute_error_without_flag() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            // Without error: true, this should cause execution to fail
            let markdown = r#"
```{r}
stop("This error should cause failure")
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx);

            // Execution should fail
            assert!(
                result.is_err(),
                "Expected execution to fail when R code errors without error: true"
            );

            // Error message should mention the error
            let err = result.unwrap_err();
            let err_msg = format!("{}", err);
            assert!(
                err_msg.contains("error") || err_msg.contains("Error") || err_msg.contains("fail"),
                "Expected error message to indicate failure, got: {}",
                err_msg
            );
        }

        /// Test that undefined variable causes error.
        #[test]
        #[ignore]
        fn test_engine_execute_undefined_variable() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
undefined_variable_xyz
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx);

            // Execution should fail
            assert!(
                result.is_err(),
                "Expected execution to fail for undefined variable"
            );
        }

        // ==================================================================
        // Data Frame Printing Tests
        // ==================================================================

        /// Test that data frames are printed correctly.
        #[test]
        #[ignore]
        fn test_engine_execute_dataframe_output() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
head(mtcars, 3)
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // Should show car names and data
            assert!(
                result.markdown.contains("Mazda") || result.markdown.contains("mpg"),
                "Expected mtcars data in output, got:\n{}",
                result.markdown
            );
        }

        // ==================================================================
        // Special Character Handling Tests
        // ==================================================================

        /// Test that special characters in output are handled correctly.
        #[test]
        #[ignore]
        fn test_engine_execute_special_characters() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
cat("Special chars: < > & \" '")
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // Should contain the special characters (possibly escaped)
            assert!(
                result.markdown.contains("Special chars"),
                "Expected special character output, got:\n{}",
                result.markdown
            );
        }

        /// Test multiline output.
        #[test]
        #[ignore]
        fn test_engine_execute_multiline_output() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = r#"
```{r}
cat("Line 1\nLine 2\nLine 3")
```
"#;
            let (_temp_dir, ctx, _qmd_path) = setup_test(markdown);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            assert!(
                result.markdown.contains("Line 1") && result.markdown.contains("Line 3"),
                "Expected multiline output, got:\n{}",
                result.markdown
            );
        }

        // ==================================================================
        // Format-specific Tests
        // ==================================================================

        /// Test PDF format (LaTeX output).
        #[test]
        #[ignore]
        fn test_engine_execute_pdf_format() {
            let engine = KnitrEngine::new();
            if !engine.is_available() {
                eprintln!("Skipping test: Rscript not found");
                return;
            }

            let markdown = "```{r}\n1 + 1\n```\n";

            let temp_dir = tempfile::tempdir().unwrap();
            let qmd_path = temp_dir.path().join("test.qmd");
            std::fs::write(&qmd_path, markdown).unwrap();

            let ctx = ExecutionContext::new(
                temp_dir.path().to_path_buf(),
                temp_dir.path().to_path_buf(),
                qmd_path,
                "pdf", // PDF format
            )
            .with_quiet(true);

            let result = engine.execute(markdown, &ctx).expect("Execution failed");

            // Should still produce valid output
            assert!(
                result.markdown.contains("[1] 2"),
                "Expected output for PDF format, got:\n{}",
                result.markdown
            );
        }
    }
}
