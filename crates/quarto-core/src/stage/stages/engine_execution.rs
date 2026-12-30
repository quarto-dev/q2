/*
 * stage/stages/engine_execution.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Pipeline stage that executes code cells via the appropriate engine.
 */

//! Engine execution pipeline stage.
//!
//! This stage handles execution of code cells in Quarto documents by:
//!
//! 1. Detecting which engine to use from document metadata
//! 2. Serializing the AST to QMD format
//! 3. Executing the engine on the QMD content
//! 4. Parsing the result back to AST
//! 5. Reconciling source locations between original and executed ASTs
//!
//! For the "markdown" engine (the default), this is a no-op that passes
//! through the AST unchanged.
//!
//! # WASM Behavior
//!
//! In WASM builds, only the markdown engine is available. Requests for
//! other engines (knitr, jupyter) will produce a warning and fall back
//! to markdown.

use async_trait::async_trait;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

use std::time::Duration;

use crate::engine::{
    DEFAULT_EXECUTE_TIMEOUT, EngineRegistry, ExecutionContext, ExecutionEngine,
    resolve_engines_for_document,
};
use crate::format::FormatIdentifier;
use crate::stage::{
    DocumentAst, EventLevel, PipelineData, PipelineDataKind, PipelineError, PipelineStage,
    SourceType, StageContext,
};
use crate::trace_event;

/// Stable [`PipelineObserver::on_auxiliary_data`] kind tag for the
/// engine capture emitted by this stage (bd-45yw).
///
/// `JsonTraceObserver` recognizes this kind and appends the payload to
/// `TraceDocument.engine_captures` (the typed slot — one per engine, in
/// execution order) instead of to the generic pipeline aux channel. The
/// payload's JSON shape matches [`quarto_trace::EngineCapture`].
pub const ENGINE_CAPTURE_KIND: &str = "EngineCapture";

/// Auxiliary-data kind for one engine's **uncoalesced** execution record
/// (EXR-5). Emitted right after that engine's `ENGINE_CAPTURE_KIND` event
/// with the same `run_index`; the payload is `{"engine_name", "record"}`.
/// Only the JSON trace observer stores it (on that engine's
/// `engine_capture.record`); the preview and hub recorders ignore it.
pub const ENGINE_CAPTURE_RECORD_KIND: &str = "EngineCaptureRecord";

/// Auxiliary-data kind for the document's **coalesced** execution record
/// (EXR-5): one event per stage run, after the engine loop, whose payload is
/// the record notebook as JSON. Observers that do not know the kind ignore
/// it.
pub const ENGINE_RECORD_KIND: &str = "EngineRecord";

/// Pipeline stage that executes code cells via the appropriate engine.
///
/// This stage is the bridge between the AST-based pipeline and text-based
/// execution engines (knitr, jupyter). It:
///
/// 1. Detects the engine from document metadata
/// 2. Serializes the AST to QMD for engine execution
/// 3. Executes the engine
/// 4. Parses the result back to AST
/// 5. Reconciles source locations
///
/// For the markdown engine (default), the stage passes through unchanged
/// as an optimization.
///
/// # Example
///
/// ```ignore
/// use quarto_core::stage::{Pipeline, EngineExecutionStage, ParseDocumentStage};
///
/// let stages: Vec<Box<dyn PipelineStage>> = vec![
///     Box::new(ParseDocumentStage::new()),
///     Box::new(EngineExecutionStage::new()),
///     // ... more stages
/// ];
///
/// let pipeline = Pipeline::new(stages)?;
/// ```
pub struct EngineExecutionStage {
    /// Engine names whose post-engine output was already provided to the
    /// pipeline out-of-band — specifically, spliced into the AST by
    /// [`CaptureSpliceStage`](super::CaptureSpliceStage) in the q2-preview
    /// pipeline (bd-sauc9iiq).
    ///
    /// When an engine in this set falls back to markdown (because it is
    /// unregistered in this build — e.g. `knitr` under WASM — or its
    /// runtime is unavailable), the "no execution" fallback warning is
    /// **suppressed**: the user *did* see real execution results (recorded
    /// server-side and spliced in), so the warning would be misleading.
    /// Engines *not* in this set still warn exactly as before, so a
    /// genuinely-unexecuted document is unaffected.
    ///
    /// Empty for every pipeline except q2-preview; see
    /// [`with_spliced_engines`](Self::with_spliced_engines).
    spliced_engines: HashSet<String>,

    /// OPR-7a: build the engines' record in memory so core can present from it, without
    /// serializing it, emitting it to the observer or writing a file unless something asks
    /// for that. Internal control, on by default since OPR-9g (a plain render of a Julia or
    /// knitr document is presented from the record); there is no user-facing opt-out.
    /// [`with_present_from_record`](Self::with_present_from_record)`(false)` exists for tests
    /// that need the pre-record route.
    present_from_record: bool,
}

impl EngineExecutionStage {
    /// Create a new `EngineExecutionStage`.
    ///
    /// The engine registry is **not** stored on the stage — it is read at
    /// runtime from `ctx.registry`, which `run_pipeline` populates from
    /// `project.registry` (or an override supplied via
    /// `RenderContext.engine_registry_override`). See Task 8 of Plan 1c.
    pub fn new() -> Self {
        Self {
            spliced_engines: HashSet::new(),
            present_from_record: true,
        }
    }

    /// Present from the engines' record (OPR-7a). See
    /// [`present_from_record`](Self::present_from_record).
    pub fn with_present_from_record(mut self, present: bool) -> Self {
        self.present_from_record = present;
        self
    }

    /// Mark a set of engines as already executed out-of-band, their output
    /// spliced into the AST upstream (bd-sauc9iiq).
    ///
    /// Used by the q2-preview pipeline builder: the WASM preview registry
    /// has no `knitr`/`jupyter`, so those engines fall back to markdown
    /// here — but [`CaptureSpliceStage`](super::CaptureSpliceStage) has
    /// already spliced their server-recorded output into the AST. Naming
    /// them here suppresses the otherwise-misleading "(no execution)"
    /// fallback warning. See [`spliced_engines`](Self::spliced_engines).
    pub fn with_spliced_engines(mut self, names: impl IntoIterator<Item = String>) -> Self {
        self.spliced_engines = names.into_iter().collect();
        self
    }

    /// Get the engine to use, with fallback behavior.
    ///
    /// Looks up `engine_name` in `registry` (which the caller supplies
    /// from `ctx.registry`). If the requested engine is not available
    /// (e.g., jupyter in WASM), returns the markdown engine and adds a
    /// warning.
    ///
    /// # Errors
    ///
    /// Returns `Err` if the engine is **registered** (resolved as an owning
    /// engine) but its runtime is absent (`is_available() == false`) and its
    /// output has **not** been spliced in out-of-band (i.e. it is not in
    /// `spliced_engines`). This is P2-12: a resolved owning engine with no
    /// available runtime must fail loudly so the user knows the document was
    /// not executed.
    ///
    /// Unregistered engines (the `else` branch) and spliced-but-unavailable
    /// engines still fall back to markdown silently (the latter's output
    /// was already recorded server-side).
    fn get_engine_with_fallback(
        &self,
        engine_name: &str,
        registry: &Arc<EngineRegistry>,
        document: &Path,
        project_dir: Option<&Path>,
        project_env: &[(String, String)],
        warnings: &mut Vec<DiagnosticMessage>,
    ) -> Result<Arc<dyn ExecutionEngine>, PipelineError> {
        if let Some(engine) = registry.get(engine_name) {
            // Engine found - check if it's actually available
            if engine.is_available_for(document, project_dir, project_env) {
                return Ok(engine);
            }

            // Engine exists but its runtime is absent (e.g. R not installed).
            //
            // P2-12: if this engine's output was NOT spliced in out-of-band
            // (q2-preview capture replay), fail loudly so the user learns
            // their document was not executed. A silent markdown fallback
            // would silently produce wrong output.
            if self.spliced_engines.contains(engine_name) {
                // Output was captured server-side; falling back to markdown
                // is safe and expected — suppress the warning.
            } else {
                return Err(PipelineError::stage_error(
                    "engine-execution",
                    format!(
                        "Engine '{engine_name}' is registered but its runtime is not available. \
                         Install the required runtime to render this document, or remove the \
                         engine declaration from the front matter."
                    ),
                ));
            }
        } else if !self.spliced_engines.contains(engine_name) {
            // Engine not registered (e.g., jupyter in WASM). Same
            // suppression rule: if the output was spliced in (q2-preview
            // capture replay), the fallback warning would be misleading,
            // because the user *did* see real execution results.
            warnings.push(DiagnosticMessage::warning(format!(
                "Engine '{}' not available in this build, using markdown (no execution)",
                engine_name
            )));
        }

        Ok(registry.default_engine())
    }
}

impl Default for EngineExecutionStage {
    fn default() -> Self {
        Self::new()
    }
}

/// KNR-6: a replay capture whose engine never executed means the replay ignored its recording
/// (for example a `{r}` chunk nothing claimed rendered as unexecuted code with exit 0).
fn fail_on_unused_replay(
    stage: &str,
    registry: &crate::engine::EngineRegistry,
) -> Result<(), PipelineError> {
    let unused = registry.unused_replay_engines();
    if unused.is_empty() {
        return Ok(());
    }
    Err(PipelineError::stage_error(
        stage,
        format!(
            "replay: the trace holds a capture for {} that never ran, so the document was \
             rendered without it. Check that the trace was recorded from this document and that \
             its cells are claimed by that engine.",
            unused
                .iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ))
}

/// `Q-2-40`: a `.md` document asked for an engine it will never get.
fn md_engine_ignored_diagnostic(
    ignored: &[&str],
    meta: &quarto_pandoc_types::ConfigValue,
) -> DiagnosticMessage {
    let plural = if ignored.len() == 1 { "" } else { "s" };
    let mut builder =
        DiagnosticMessageBuilder::warning("Engine Specification Ignored for Markdown Input")
            .with_code("Q-2-40")
            .problem(
                "`.md` documents never execute engines; the engine specification \
                 has no effect.",
            )
            .add_detail(format!("Requested engine{plural}: {}.", ignored.join(", ")))
            .add_hint("Rename the file to `.qmd` if you need executable code.");
    if let Some(source) = engine_spec_source(meta, ignored) {
        builder = builder.with_location(source);
    }
    builder.build()
}

/// The metadata key to anchor `Q-2-40` at: the explicit `engine:`
/// key if present, else the first engine-specific top-level key
/// (`jupyter:` / `knitr:`) that put an engine in the sequence.
fn engine_spec_source(
    meta: &quarto_pandoc_types::ConfigValue,
    ignored: &[&str],
) -> Option<quarto_source_map::SourceInfo> {
    let entries = meta.as_map_entries()?;
    entries
        .iter()
        .find(|e| e.key == "engine")
        .or_else(|| entries.iter().find(|e| ignored.contains(&e.key.as_str())))
        .map(|e| e.key_source.clone())
}

#[async_trait(?Send)]
impl PipelineStage for EngineExecutionStage {
    fn name(&self) -> &str {
        "engine-execution"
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
        let PipelineData::DocumentAst(doc_ast) = input else {
            return Err(PipelineError::unexpected_input(
                self.name(),
                self.input_kind(),
                input.kind(),
            ));
        };

        // Step 1: Resolve the engine sequence via the pure resolver.
        // `claimed_engine_name` is set by Task 10 when a file is claimed by an
        // extension engine; it short-circuits all tier evaluation and returns
        // exactly that engine. Registry comes from ctx.registry (threaded from
        // project.registry in Task 8; may be overridden via
        // RenderContext.engine_registry_override).
        let resolution = resolve_engines_for_document(
            &doc_ast.ast.meta,
            &doc_ast.ast,
            &ctx.registry,
            ctx.claimed_engine_name.as_deref(),
            Some(crate::engine::DOCUMENT_OWN_FILE_ID),
        );
        ctx.engine_resolution = Some(resolution.clone());

        // Phase 3: drain resolver warnings into ctx.diagnostics. Warning
        // severity; only `NoOjsEngine` carries a `Q-*` code.
        // `DocumentProfileStage` never drains — avoids double-reporting a
        // Pass-1-only doc's notes; they surface here when actually rendered.
        ctx.add_diagnostics(resolution.notes.iter().map(|note| match note {
            crate::engine::ResolutionNote::UnknownOverrideEngine { engine } => {
                DiagnosticMessage::warning(format!(
                    "engine `{engine}` in this document's claim configuration is not a \
                     registered engine; its claims are ignored"
                ))
            }
            crate::engine::ResolutionNote::ConflictingDuplicateEngineConfig { engine } => {
                DiagnosticMessage::warning(format!(
                    "engine `{engine}` is given different configuration in more than one \
                     `engine:` entry; the first entry's configuration wins (with default \
                     merging, the project's) — use `engine: !prefer [...]` in the document \
                     to override"
                ))
            }
            // The one coded note: its text lives with the other engine diagnostics (Q-18-18).
            crate::engine::ResolutionNote::NoOjsEngine => {
                crate::engine::diagnostics::no_ojs_engine_diagnostic()
            }
        }));

        trace_event!(
            ctx,
            EventLevel::Debug,
            "resolved engine sequence: [{}]",
            resolution
                .sequence
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );

        // `.md` inputs never execute engines (bd-6d2wj4zp S5): the qmd
        // dialect is fully supported in `.md`, but execution requires
        // the `.qmd` extension. Any non-trivial engine spec — anything
        // in the **detected** sequence other than the no-op `markdown` —
        // is ignored with `Q-2-40`.
        //
        // Declared, not resolved, and the distinction is load-bearing:
        // `resolve_engines` above derives its sequence from the languages
        // actually present in the document, so a `.md` file whose engine
        // is declared only in a project layer (or is not registered)
        // resolves to an *empty* sequence, and even a document-declared
        // engine with no cells resolves to it only through the own-file
        // rule (JOL-2a). Q-2-40 is about the spec the author wrote being
        // ignored, so it reads the declared engines instead — covering
        // both `engine:` and the top-level shorthand (`jupyter: …`), which
        // this branch resolves against registry names rather than main's
        // hardcoded KNOWN_ENGINES.
        //
        // Placement: after Step 1's *pure* resolver (no I/O, no engine
        // load) but before Step 2 resolves each engine to an
        // implementation. That is the merge-time equivalent of main's
        // "before engine resolution" — Step 2 is where the
        // availability-fallback warnings main wanted to avoid are raised.
        if SourceType::from_path(&ctx.document.input) == Some(SourceType::Markdown) {
            let declared =
                crate::engine::explicitly_declared_engines(&doc_ast.ast.meta, &ctx.registry);
            let ignored: Vec<&str> = declared
                .iter()
                .filter(|e| !e.is_markdown())
                .map(|e| e.name.as_str())
                .collect();
            if !ignored.is_empty() {
                ctx.add_diagnostic(md_engine_ignored_diagnostic(&ignored, &doc_ast.ast.meta));
            }
            trace_event!(
                ctx,
                EventLevel::Debug,
                "`.md` input — engine execution skipped"
            );
            return Ok(PipelineData::DocumentAst(doc_ast));
        }

        // Plan 7c Phase 3: an `.ipynb` input renders its code cells'
        // *stored* outputs by default (Q1 parity — stored outputs are the
        // document). Two placements are forced by what follows:
        //
        // 1. BEFORE the policy gate — replay is not execution (it never
        //    launches a kernel), so static preview shows stored outputs
        //    under any ExecutionPolicy.
        // 2. BEFORE Step 2's availability resolution — an `.ipynb` claim
        //    short-circuits engine resolution to jupyter even for a
        //    zero-code-cell notebook, and a registered-but-unavailable
        //    engine hard-errors there before any engine code could
        //    decide.
        //
        // `execute.enabled: true` in the fully merged metadata (the
        // notebook's front-matter cell, merged by MetadataMergeStage) is
        // the only demand route back to live execution; a demanded
        // document falls through to the unchanged path below.
        let notebook_replay =
            is_notebook_input(&ctx.document.input) && !execute_demanded(&doc_ast.ast.meta);
        if notebook_replay {
            trace_event!(
                ctx,
                EventLevel::Debug,
                "ipynb stored-output replay — no engine availability consulted"
            );
        }

        // bd-sl79jjiq: the render's `ExecutionPolicy` may exclude this
        // document. Decided here, after the *pure* resolver and before
        // Step 2 touches engine implementations, so a skipped document
        // never loads an engine, never warns about a missing runtime,
        // and never executes. Documents that resolve to markdown only
        // have nothing to skip and are not marked.
        if !notebook_replay
            && !ctx.execution_policy.allows(&ctx.document.input)
            && resolution.sequence.iter().any(|e| !e.is_markdown())
        {
            ctx.execution_skipped = true;
            trace_event!(
                ctx,
                EventLevel::Debug,
                "execution policy excludes this document — code cells passed through inert"
            );
            return Ok(PipelineData::DocumentAst(doc_ast));
        }

        // Resolve the execute.timeout tri-state from metadata.
        let execute_timeout = resolve_execute_timeout(&doc_ast.ast.meta);

        // P1.1b: lower the FULL merged document metadata to the wire's flat
        // shape once (it doesn't vary per engine within this stage, same as
        // execute_timeout above), for TS engines' `TsFormatInfo.metadata`.
        // Do NOT re-merge metadata here — `doc_ast.ast.meta` is already the
        // merged map (MetadataMergeStage ran upstream).
        // bd-cymkcyaf: the per-format `execute` defaults are folded in
        // here too, since TS engines read `execute:` from this map.
        let document_metadata = ts_document_metadata(&doc_ast.ast.meta, ctx.format.identifier);

        // One snapshot of the project environment for the availability
        // gate and every engine's execution context, so a runtime is
        // probed with exactly the environment it runs with.
        let project_env = engine_project_env(ctx);

        // Step 2: Resolve each engine in the sequence to an implementation
        // (with fallback), dropping markdown — it's a no-op, so a markdown
        // engine anywhere in the sequence is skipped (this also covers
        // unavailable engines that fall back to markdown). Stored replay
        // (`.ipynb` with no `execute.enabled` demand) skips resolution
        // entirely: the replay engine is selected directly and is
        // deliberately NOT in the registry.
        let mut to_run: Vec<(
            Arc<dyn ExecutionEngine>,
            Option<quarto_pandoc_types::ConfigValue>,
        )> = Vec::new();
        if notebook_replay {
            // The replay engine rides the same per-engine loop below as a
            // live engine (mask → serialize → execute → unmask → capture
            // → reparse), so capture/splice works unchanged.
            //
            // Replay is target-neutral: the engine lives outside the
            // native-only `engine::jupyter` module. Figures go through the
            // render's runtime (the VFS on WASM, the filesystem natively).
            #[cfg(not(target_arch = "wasm32"))]
            let replay = crate::engine::IpynbReplayEngine::new();
            #[cfg(target_arch = "wasm32")]
            let replay = crate::engine::IpynbReplayEngine::with_runtime(ctx.runtime.clone());
            to_run.push((Arc::new(replay) as Arc<dyn ExecutionEngine>, None));
        } else {
            let mut engine_warnings = Vec::new();
            let project_dir = (!ctx.project.is_single_file).then_some(ctx.project.dir.as_path());
            for detected in &resolution.sequence {
                let engine = self.get_engine_with_fallback(
                    &detected.name,
                    &ctx.registry,
                    &doc_ast.path,
                    project_dir,
                    &project_env,
                    &mut engine_warnings,
                )?;
                if engine.name() == "markdown" {
                    trace_event!(
                        ctx,
                        EventLevel::Debug,
                        "engine '{}' resolved to markdown (no-op) — skipping",
                        detected.name
                    );
                    continue;
                }
                to_run.push((engine, detected.config.clone()));
            }
            if !engine_warnings.is_empty() {
                ctx.add_diagnostics(engine_warnings);
            }
        }

        // Step 3: Fast path — nothing to execute (all markdown / no
        // engines). Pass the AST through unchanged, exactly as the single
        // markdown-engine optimization did.
        if to_run.is_empty() {
            trace_event!(
                ctx,
                EventLevel::Debug,
                "no executable engines — passing through unchanged"
            );
            fail_on_unused_replay(self.name(), &ctx.registry)?;
            return Ok(PipelineData::DocumentAst(doc_ast));
        }

        // GH #1131: the execute environment Quarto 1 gives code cells,
        // built once per document and only when code actually runs (the
        // markdown fast path above returned already). Stored replay runs no
        // code, so it gets none.
        #[cfg(not(target_arch = "wasm32"))]
        let (execute_env, fig_options) = if notebook_replay {
            (Vec::new(), None)
        } else {
            prepare_execute_env(
                ctx,
                &doc_ast.ast.meta,
                &doc_ast.source_context,
                &document_metadata,
            )?
        };
        #[cfg(target_arch = "wasm32")]
        let execute_env: Vec<(String, String)> = Vec::new();

        // Thread the AST, the merged (multi-slot) ASTContext, and warnings
        // through the sequence. Slot 0 is the original `.qmd`; each engine
        // appends one intermediate slot. Note `filenames` and
        // `source_context.files` are NOT in lock-step: MetadataMergeStage
        // registers config files into `source_context` only (sparse hash
        // ids), so intermediate FileIds must come from the source context's
        // own `add_file*` return value, never from `filenames.len()`
        // (bd-itj2mjkr).
        let DocumentAst {
            path,
            ast,
            ast_context,
            source_context,
            warnings,
            recorded_includes,
            derived_listing,
            authored_meta,
        } = doc_ast;
        let mut ast = ast;
        let mut merged_context = ast_context;
        let mut warnings = warnings;
        // Source context for engine error attribution. Constant across the
        // sequence: it resolves the original document's FileIds exactly
        // (as in the single-engine path). Offsets into content produced by
        // an *earlier* engine don't resolve here (their FileIds live only
        // in `merged_context`); engine error mapping is best-effort and
        // treats an unresolved offset as "no precise location", so this is
        // adequate. Precise cross-engine attribution is a possible
        // follow-up.
        let source_context_arc = std::sync::Arc::new(source_context.clone());

        // P2-13: multi-engine flag for plan_document (must be captured
        // before `to_run.into_iter()` moves the vec).
        let multi_engine = to_run.len() > 1;

        // EXR-5: whether the engines build an execution record this run. The
        // observer asks for one (the preview recorder, the hub, the trace) or
        // the document does with `execute: {record: true}` (epic decision 24);
        // a plain render asks for nothing and the engines allocate nothing.
        let record_requested = ast
            .meta
            .get("execute")
            .and_then(|e| e.get("record"))
            .and_then(|r| r.as_bool())
            .unwrap_or(false);
        let want_record = record_requested || ctx.observer.wants_execution_record();
        // The author texts of the one scan (built with the units, below) and
        // the per-engine records, coalesced after the loop.
        let mut shared_author_texts: Option<crate::record::AuthorTexts> = None;
        let mut engine_records: Vec<crate::record::EngineRecord> = Vec::new();

        // EXR-2 Phase 4: the one scan. It runs over the text the first engine
        // receives, before any engine runs, and every engine gets the same
        // list. An engine relocates it into its own text
        // (`units::locate_units`), so a later engine keeps the document-wide
        // `index`/`span_index` even after an earlier engine's cells are gone.
        let mut shared_units: Option<Vec<crate::engine::units::Unit>> = None;

        for (run_index, (engine, engine_config)) in to_run.into_iter().enumerate() {
            // nested-cell-masking (spec § Approach): mask executable-fence
            // openers nested inside markdown-displaying blocks before this
            // engine ever sees them, on a clone of `ast` — never `ast`
            // itself, since `reconcile` below needs the unmasked original.
            // Re-run every iteration (T22): `ast` is reconciled and
            // re-serialized each time, and a second engine in the sequence
            // can see a display block a *prior* engine just introduced
            // (e.g. spliced-in preview results), so masking once before the
            // loop would leave it unprotected.
            let mut masked_ast = ast.clone();
            // Also masks spans in front-matter values the document does not
            // own (EXR-2 decision 11): only the document's own front matter
            // is scanned for spans, the project's values stay literal.
            crate::engine::nested_cell_mask::mask_document(&mut masked_ast);

            // EXR-10: the stage serializes the canonical AST (the crossref pass's
            // consumed `label:` options live on wrapper Divs) and records that as
            // the capture's `input_qmd`, so the recorded input means the same for
            // every engine and matches `compute_input_qmd`. The consumed options go
            // to the engine as a map; knitr re-adds the chunk-header lines at its
            // own boundary (bd-2lxj10z0's label-based output naming).
            let cell_options = crate::crossref::label_reinject::collect(
                &masked_ast,
                ctx.ref_type_registry.as_ref(),
            );

            // Serialize the masked AST to QMD for this engine. Every engine
            // goes through this one call, so knitr, q2's jupyter text
            // engine, and TS extensions are all covered with no per-engine
            // work.
            let (qmd, qmd_source_info) = serialize_ast_to_qmd(&masked_ast)?;
            trace_event!(
                ctx,
                EventLevel::Debug,
                "[{}] serialized AST to {} bytes of QMD",
                engine.name(),
                qmd.len()
            );

            // Lazily materialize the pipeline temp dir — engines are the
            // only consumers, so this is where the per-document `mkdir`
            // actually happens now (bd-tky36).
            let temp_dir = ctx.temp_dir()?.to_path_buf();
            // Per-engine leave-alone set: HANDLED_LANGUAGES ∪ languages owned
            // by other engines in the sequence (design doc §5).
            // EXR-5: the one scan also fills every unit's id from the author
            // text (epic decisions 36 and 38). Ids are filled whether or not a
            // record is wanted, since the wire (EXR-7) carries them. It runs
            // here, before the leave-alone set, because EXR-8 B1b adds the
            // languages of spans no engine owns to that set.
            let units_for_engine = shared_units
                .get_or_insert_with(|| {
                    let (units, texts) = scan_and_fill_ids(&qmd, &ctx.sugared_blocks);
                    shared_author_texts = Some(texts);
                    units
                })
                .clone();
            let handled_languages = resolution.with_unowned_span_languages(
                resolution.handled_languages_for(engine.name()),
                &units_for_engine,
            );
            let owned_languages = resolution.owned_languages_for(engine.name());
            let exec_context = ExecutionContext::new(
                temp_dir,
                resolve_execute_dir(
                    &path,
                    &ctx.project.dir,
                    ctx.project.is_single_file,
                    ctx.project.config.metadata.as_ref(),
                ),
                path.clone(),
                ctx.format.identifier.to_string(),
            )
            .with_project_dir(if ctx.project.is_single_file {
                None
            } else {
                Some(ctx.project.dir.clone())
            })
            .with_engine_config(engine_config)
            // The document's merged `execute:` scope — the default every
            // cell option resolves against (bd-nn2fou8h). Read from the
            // AST being serialized *this* iteration, so a second engine
            // in a sequence sees the front matter of the input it is
            // actually given, exactly as the jupyter engine's old
            // front-matter re-parse did. P7 Task 5: the per-format
            // `execute` defaults (pptx's `echo: false`/`warning: false`,
            // both formats' fig sizes) are merged in **under** the
            // document's own scope here — document wins on any key both
            // declare — so `ExecuteConfig::with_defaults()`'s own base
            // values (`format.rs`) are overridden correctly regardless of
            // which engine runs.
            .with_execute_scope(merge_execute_scope(
                ctx.format.identifier,
                ast.meta.get("execute").cloned(),
            ))
            .with_source_info(qmd_source_info, source_context_arc.clone())
            .with_handled_languages(handled_languages)
            .with_owned_languages(owned_languages)
            .with_cell_options(cell_options)
            .with_cancellation(ctx.cancellation.clone())
            .with_execute_timeout(execute_timeout)
            // P2-13: loud "owned-but-unrunnable" gate in plan_document
            // fires only in a multi-engine sequence (|sequence| > 1).
            .with_multi_engine(multi_engine)
            .with_units(units_for_engine)
            .with_author_texts(shared_author_texts.clone().unwrap_or_default())
            .with_want_record(want_record)
            .with_present_from_record(self.present_from_record)
            .with_metadata(document_metadata.clone())
            .with_execute_env(execute_env.clone())
            .with_project_env(project_env.clone());
            // Native-only, like `engine::execute_info`: only the Jupyter
            // engine reads it (GH #1411).
            #[cfg(not(target_arch = "wasm32"))]
            let exec_context = exec_context.with_fig_options(fig_options.clone());

            trace_event!(ctx, EventLevel::Info, "executing engine: {}", engine.name());
            // Engine failures go through the engine-diagnostics seam
            // (`Q-18-*`), never `e.to_string()` (bd-gy2ozix3).
            let mut result = engine.execute(&qmd, &exec_context).map_err(|e| {
                PipelineError::stage_error_with_diagnostics(
                    self.name(),
                    vec![crate::engine::diagnostics::engine_error_diagnostic(&e)],
                )
            })?;
            // nested-cell-masking (spec § "The engine capture — asymmetric,
            // by necessity"): unmask does not need the AST — the marker is
            // self-identifying — so it runs textually over the engine's
            // returned markdown. Restore it before anything downstream
            // (the capture emit's `result_json`, the reparse, reconcile)
            // ever sees it, so a masked marker never reaches the reparsed
            // AST or `q2 preview`'s spliced-in `result.markdown`.
            result.markdown = crate::engine::nested_cell_mask::unmask(&result.markdown);
            trace_event!(
                ctx,
                EventLevel::Debug,
                "[{}] engine produced {} bytes of markdown",
                engine.name(),
                result.markdown.len()
            );

            // bd-45yw / bd-5yff4: emit one engine capture per engine, with
            // `run_index` distinguishing engines within this stage so the
            // trace can carry an ordered capture per engine. Emitted before
            // `result` is drained so the capture reflects the full output.
            // JsonTraceObserver routes ENGINE_CAPTURE_KIND to the trace's
            // engine capture(s); other observers ignore the kind.
            match serde_json::to_value(&result) {
                Ok(result_json) => {
                    // bd-qbhp2cvv: when the observer wants them (the
                    // preview capture recorder does; plain renders
                    // don't), embed the supporting files' *bytes* in
                    // the capture. This is the only moment they are
                    // guaranteed to exist — the hub records captures
                    // in a temp dir that is deleted right after.
                    let capture_files = if ctx.observer.wants_engine_capture_files()
                        && !result.supporting_files.is_empty()
                    {
                        path.parent().map_or_else(Vec::new, |doc_dir| {
                            crate::engine::capture_files::collect_capture_files(
                                ctx.runtime.as_ref(),
                                doc_dir,
                                &result.supporting_files,
                            )
                        })
                    } else {
                        Vec::new()
                    };
                    let mut payload = serde_json::json!({
                        "engine_name": engine.name(),
                        "input_qmd": qmd,
                        "result": result_json,
                    });
                    if !capture_files.is_empty()
                        && let Ok(files_json) = serde_json::to_value(&capture_files)
                    {
                        payload["files"] = files_json;
                    }
                    ctx.observer.on_auxiliary_data(
                        self.name(),
                        run_index,
                        ENGINE_CAPTURE_KIND,
                        &payload,
                    );
                }
                Err(e) => {
                    // Should not happen — ExecuteResult is fully
                    // serializable — but if it ever does we surface it
                    // without breaking the render path: the capture is a
                    // recording-time concern, not a correctness concern.
                    trace_event!(
                        ctx,
                        EventLevel::Warn,
                        "failed to serialize ExecuteResult for trace capture: {}",
                        e
                    );
                }
            }

            // EXR-5: the engine's own record, with the result's side data
            // folded into its entry and sent to the trace as its own event
            // right after the capture, under the same `run_index`. Only the
            // trace observer stores it (`engine_capture.record`); the preview
            // and hub recorders ignore the kind. Taken before the drains
            // below, which move the side data out of `result`.
            if let Some(mut engine_record) = result.record.take() {
                fold_side_data(
                    &mut engine_record.engine,
                    &result,
                    ctx.runtime.as_ref(),
                    want_record,
                );
                emit_engine_record(
                    ctx,
                    self.name(),
                    run_index,
                    &engine_record,
                    shared_units.as_deref().unwrap_or(&[]),
                );
                engine_records.push(engine_record);
            }

            // Drain warnings the engine raised without failing (e.g.
            // knitr's Q-18-2) into the stage diagnostics. After the capture
            // emit above, so a replayed trace re-raises them faithfully.
            ctx.add_diagnostics(std::mem::take(&mut result.warnings));

            // Accumulate engine-produced includes and supporting files
            // (append-only; later engines add to earlier ones). See
            // bd-o8pr for the supporting-files / resource-report contract.
            ctx.includes
                .header_includes
                .extend(result.includes.header_includes);
            // Derived page dependencies (OPR-7i), after `fold_side_data` so they never reach the
            // stored entry, and deduplicated against what is already on the page.
            for derived in std::mem::take(&mut result.derived_header_includes) {
                if !ctx.includes.header_includes.contains(&derived) {
                    ctx.includes.header_includes.push(derived);
                }
            }
            ctx.includes
                .include_before
                .extend(result.includes.include_before);
            ctx.includes
                .include_after
                .extend(result.includes.include_after);
            if !result.supporting_files.is_empty() {
                let runtime = Arc::clone(&ctx.runtime);
                ctx.resource_report.add_engine_files(
                    engine.name(),
                    &path,
                    runtime.as_ref(),
                    std::mem::take(&mut result.supporting_files),
                );
            }

            // Store structured HTML dependencies (the Q2-native channel,
            // disjoint from `includes` above). Name-collision dedup and
            // benign cross-page dedup are both handled inside
            // `store_html_dependencies`; warnings are appended to
            // `ctx_diagnostics` which is drained at end-of-stage.
            if !result.html_dependencies.is_empty() {
                let mut dep_diagnostics = Vec::new();
                crate::dependency::store_html_dependencies(
                    std::mem::take(&mut result.html_dependencies),
                    &mut ctx.artifacts,
                    ctx.runtime.as_ref(),
                    &mut dep_diagnostics,
                );
                if !dep_diagnostics.is_empty() {
                    ctx.add_diagnostics(dep_diagnostics);
                }
            }

            // Parse the executed markdown back to AST against a per-engine
            // intermediate filename (`<stem>.<engine>.rmarkdown`) so
            // engine-produced blocks attribute to a distinct slot. The
            // SourceInfo offsets index into the engine's output buffer; for
            // the current use (filename attribution in the trace) this is
            // adequate.
            let intermediate_name = intermediate_filename(&path, engine.name());
            let (reconciled_ast, parse_warnings, reconciliation_plan) = merge_markdown_into_ast(
                ast,
                &mut merged_context,
                &crate::engine::nested_cell_mask::unmask(&qmd),
                &result.markdown,
                intermediate_name,
            )?;
            ast = reconciled_ast;
            warnings.extend(parse_warnings);

            trace_event!(
                ctx,
                EventLevel::Debug,
                "[{}] reconciliation: {} kept, {} replaced, {} recursed",
                engine.name(),
                reconciliation_plan.stats.blocks_kept,
                reconciliation_plan.stats.blocks_replaced,
                reconciliation_plan.stats.blocks_recursed
            );

            // bd-5yff4: record one AST snapshot per engine so a trace can
            // show the sequence step by step (`engine:<name>`). The
            // observer ignores this unless trace recording is active.
            ctx.observer
                .on_engine_data(engine.name(), run_index, &ast, &merged_context);
        }

        // EXR-5: coalesce the engines' records into the document's record,
        // ordered by the one unit list (epic decision 38), and hand it out as
        // an aux event (the preview recorder and the hub collect it). When the
        // document asked for it, the record is also written beside the
        // project's `.quarto/` (epic decisions 3 and 33).
        if want_record || self.present_from_record {
            let unit_order = shared_units.as_deref().unwrap_or(&[]);
            let mut record = crate::record::coalesce(&engine_records, unit_order).map_err(|e| {
                PipelineError::stage_error(self.name(), format!("execution record: {e}"))
            })?;
            record.metadata.quarto_source = Some(crate::record::project_relative_source(
                &ctx.project.dir,
                &path,
            ));
            // The full JSON copy (a second copy of every inline image) is made only when a
            // record was explicitly asked for (an observer or `record: true`); presenting
            // from the record needs none.
            if want_record {
                match serde_json::to_value(&record) {
                    Ok(value) => {
                        ctx.observer
                            .on_auxiliary_data(self.name(), 0, ENGINE_RECORD_KIND, &value);
                    }
                    Err(e) => trace_event!(
                        ctx,
                        EventLevel::Warn,
                        "failed to serialize the execution record: {}",
                        e
                    ),
                }
            }
            if record_requested {
                // The copy is optional (RIU-1, epic decision 10): a location that
                // cannot be written warns and the render goes on.
                if let Err(e) = write_record_file(ctx, self.name(), &path, &record) {
                    ctx.add_diagnostic(
                        DiagnosticMessageBuilder::warning("Execution record not written")
                            .problem(format!(
                                "the execution record copy requested by `record: true` could \
                                 not be written: {e}"
                            ))
                            .add_hint(
                                "The render is unaffected. Check that `.quarto/execution-records` \
                                 is a directory you can write to.",
                            )
                            .build(),
                    );
                }
            }
        }

        fail_on_unused_replay(self.name(), &ctx.registry)?;
        Ok(PipelineData::DocumentAst(DocumentAst {
            path,
            ast,
            ast_context: merged_context,
            source_context,
            warnings,
            recorded_includes,
            derived_listing,
            authored_meta,
        }))
    }
}

/// Parse engine-produced markdown against its own intermediate file slot and reconcile it
/// into `ast`, so unchanged content keeps its source locations and new content points at the
/// slot. Shared by the engine stage and the record splice (EXR-14), so a spliced record
/// attributes diagnostics exactly as a live engine run does.
///
/// `baseline` is the text the engine received (unmasked). Its metadata is
/// what the round-trip alone makes of `ast.meta`, so comparing it with the
/// output's tells the engine's changes from the round-trip's (bd-8svy3p89,
/// [`quarto_ast_reconcile::reconcile_meta`]).
pub(crate) fn merge_markdown_into_ast(
    ast: quarto_pandoc_types::pandoc::Pandoc,
    merged_context: &mut pampa::pandoc::ASTContext,
    baseline: &str,
    markdown: &str,
    intermediate_name: String,
) -> Result<
    (
        quarto_pandoc_types::pandoc::Pandoc,
        Vec<quarto_error_reporting::DiagnosticMessage>,
        quarto_ast_reconcile::ReconciliationPlan,
    ),
    PipelineError,
> {
    merge_markdown_into_ast_with_slot(ast, merged_context, baseline, markdown, intermediate_name)
        .map(|(ast, warnings, plan, _slot)| (ast, warnings, plan))
}

/// [`merge_markdown_into_ast`], also returning the `FileId` slot the reparsed text was
/// registered under. Nodes the reparse produced and reconcile kept carry that file id; nodes
/// reconcile preserved from the document keep their own. The record splice (RIU-3b) uses the
/// slot to tell its own output from the author's text.
pub(crate) fn merge_markdown_into_ast_with_slot(
    mut ast: quarto_pandoc_types::pandoc::Pandoc,
    merged_context: &mut pampa::pandoc::ASTContext,
    baseline: &str,
    markdown: &str,
    intermediate_name: String,
) -> Result<
    (
        quarto_pandoc_types::pandoc::Pandoc,
        Vec<quarto_error_reporting::DiagnosticMessage>,
        quarto_ast_reconcile::ReconciliationPlan,
        quarto_source_map::FileId,
    ),
    PipelineError,
> {
    let (mut executed_ast, executed_ast_context, parse_warnings) = pampa::readers::qmd::read(
        markdown.as_bytes(),
        false, // loose mode
        &intermediate_name,
        &mut std::io::sink(),
        true, // track source locations
        None, // file_id
    )
    .map_err(|diagnostics| {
        // bd-render-failure-unattributed-yxe0v7th shape 1:
        // these spans index into `result.markdown`, NOT into the
        // original document. Returning a bare `StageError` here
        // drops the only context that gives them meaning, and
        // `run_pipeline`'s generic `StageError -> QuartoError::Parse`
        // conversion then rebinds `FileId(0)` to the *source*
        // document's bytes. Engine output is normally much larger
        // than its source, so the offset lands past EOF and the
        // renderer emits neither an ariadne frame nor its
        // `at <file>:<row>:<col>` fallback — the page dies with no
        // attribution at all. When the source happens to be long
        // enough, the offset instead resolves to arbitrary
        // unrelated text and is reported with full confidence.
        //
        // So bind the spans here, to the buffer they actually
        // index, and hand back a `Structured` error that
        // `run_pipeline` passes through untouched.
        let mut source_context = quarto_source_map::SourceContext::new();
        source_context.add_file(intermediate_name.clone(), Some(markdown.to_string()));
        PipelineError::Structured(crate::error::ParseError::new(diagnostics, source_context))
    })?;

    // Register this engine's intermediate as a new file slot, using
    // the FileId the source context actually assigns. Deriving it
    // from `filenames.len()` is wrong: sparse registrations —
    // MetadataMergeStage's config files, added via
    // `add_file_with_id` — grow `source_context.files` without
    // growing `ast_context.filenames`, so in a project render the
    // two counts diverge and the derived id lands on `_quarto.yml`'s
    // dense slot (bd-itj2mjkr).
    let new_slot = if let Some(intermediate_file) = executed_ast_context
        .source_context
        .get_file(quarto_source_map::FileId(0))
        .cloned()
    {
        if let Some(info) = intermediate_file.file_info {
            merged_context
                .source_context
                .add_file_with_info(intermediate_name.clone(), info)
        } else {
            merged_context
                .source_context
                .add_file(intermediate_name.clone(), None)
        }
    } else {
        merged_context
            .source_context
            .add_file(intermediate_name.clone(), None)
    };
    merged_context.filenames.push(intermediate_name);
    // Carry the executed parse's example-list counter forward; the
    // last engine's value wins so downstream numbering is coherent.
    merged_context
        .example_list_counter
        .set(executed_ast_context.example_list_counter.get());

    // Remap the executed AST's `FileId(0)` to this engine's slot.
    // Kept original blocks keep their FileIds; new blocks reference
    // `new_slot`. The remap is conditional (not additive): the
    // executed AST is a fresh single-file parse, so `FileId(0)` is
    // the only id it can legitimately contain — any other id (e.g. a
    // quarto-yaml hash id that leaked in) must pass through
    // untouched rather than be shifted into garbage.
    quarto_ast_reconcile::remap_file_ids(&mut executed_ast, &|id| {
        if id == quarto_source_map::FileId(0) {
            new_slot
        } else {
            id
        }
    });

    // Reconcile: keep unchanged content's source locations, take
    // new content from the executed AST. The "original" side may
    // already carry FileIds from earlier engines; reconcile decides
    // keep/replace by content, so mixed provenance is fine.
    //
    // Metadata is reconciled three ways instead: the front matter does not
    // survive the writer and reader unchanged (strings come back as
    // markdown, marked paths lose their kind), so the output's metadata
    // is compared with a parse of the text the engine received, and the
    // original value is kept wherever the two agree (bd-8svy3p89).
    executed_ast.meta = reconcile_executed_meta(
        std::mem::take(&mut ast.meta),
        baseline,
        std::mem::take(&mut executed_ast.meta),
    );
    let (reconciled_ast, reconciliation_plan) = quarto_ast_reconcile::reconcile(ast, executed_ast);

    Ok((
        reconciled_ast,
        parse_warnings,
        reconciliation_plan,
        new_slot,
    ))
}

/// [`quarto_ast_reconcile::reconcile_meta`] with the baseline parsed from
/// `baseline` by the same reader as the engine's output. The baseline is
/// our own serialization, so it parses; if it ever does not, the output's
/// metadata is taken, as before bd-8svy3p89.
fn reconcile_executed_meta(
    original: quarto_pandoc_types::ConfigValue,
    baseline: &str,
    executed: quarto_pandoc_types::ConfigValue,
) -> quarto_pandoc_types::ConfigValue {
    match pampa::readers::qmd::read(
        baseline.as_bytes(),
        false,
        "<engine input>",
        &mut std::io::sink(),
        true,
        None,
    ) {
        Ok((baseline_ast, _, _)) => {
            quarto_ast_reconcile::reconcile_meta(original, &baseline_ast.meta, executed)
        }
        Err(_) => {
            tracing::warn!("engine input did not re-parse; taking the engine output's metadata");
            executed
        }
    }
}

/// EXR-5: the one scan, with every unit's id filled from the author text the
/// sugaring stage snapshotted (`StageContext::sugared_blocks`). `author_texts`
/// is total over the units it is built from, so `fill_ids` cannot fail.
pub(crate) fn scan_and_fill_ids(
    qmd: &str,
    snapshot: &[crate::record::SugaredBlock],
) -> (Vec<crate::engine::units::Unit>, crate::record::AuthorTexts) {
    let mut units = crate::engine::units::scan_units(qmd);
    let texts = crate::record::author_texts(&units, snapshot);
    crate::record::fill_ids(&mut units, &texts)
        .expect("author_texts is total over the units it was built from");
    (units, texts)
}

/// EXR-5: fold an engine's side data (everything in its `ExecuteResult` but the
/// markdown and the supporting files) into its record entry, as notebook-level
/// metadata. The stage does this for every engine, so no engine fills these
/// itself.
fn fold_side_data(
    entry: &mut crate::record::EngineEntry,
    result: &crate::engine::ExecuteResult,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
    embed_dependency_files: bool,
) {
    fn json_map(
        map: &std::collections::HashMap<String, crate::engine::ts_protocol::TsMetadataValue>,
    ) -> std::collections::BTreeMap<String, serde_json::Value> {
        map.iter()
            .filter_map(|(k, v)| serde_json::to_value(v).ok().map(|v| (k.clone(), v)))
            .collect()
    }
    let includes = &result.includes;
    entry.includes = if includes.header_includes.is_empty()
        && includes.include_before.is_empty()
        && includes.include_after.is_empty()
    {
        None
    } else {
        serde_json::to_value(includes).ok()
    };
    entry.filters = result.filters.clone();
    entry.preserve = result
        .preserve
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    entry.needs_postprocess = result.needs_postprocess;
    entry.html_dependencies = result
        .html_dependencies
        .iter()
        .filter_map(|d| serde_json::to_value(d).ok())
        .collect();
    if embed_dependency_files {
        embed_dependency_bytes(entry, runtime);
    }
    entry.pandoc = result.pandoc.as_ref().map(json_map);
    entry.metadata = result.metadata.as_ref().map(json_map);
    entry.resource_files = result.resource_files.clone();
    entry.warnings = result
        .warnings
        .iter()
        .filter_map(|w| serde_json::to_value(w).ok())
        .collect();
}

/// Plan 3.1: read the stylesheet and script files the entry's `html_dependencies` name into
/// `html_dependency_files`, keyed by each file's `libs/...` output path (unique across
/// dependencies), so a non-static preview can present them without the engine's files on disk.
/// Resources are not embedded. An unreadable file is logged and left out; it never fails the
/// render. Runs only when a record was requested, so a plain `q2 render` pays no file reads.
fn embed_dependency_bytes(
    entry: &mut crate::record::EngineEntry,
    runtime: &dyn quarto_system_runtime::SystemRuntime,
) {
    use crate::dependency::FileKind;
    let plan = crate::dependency::plan_record_dependencies(&entry.html_dependencies);
    for w in &plan.warnings {
        tracing::warn!("{}", w.title);
    }
    let mut raw_total = 0usize;
    for file in plan
        .files
        .iter()
        .filter(|f| matches!(f.kind, FileKind::Stylesheet | FileKind::Script))
    {
        match runtime.file_read(&file.source) {
            Ok(bytes) => {
                raw_total += bytes.len();
                entry.html_dependency_files.insert(
                    file.rel_path.clone(),
                    crate::record::DependencyBytes::from_bytes(&bytes),
                );
            }
            Err(e) => tracing::warn!(
                "could not embed HTML dependency file {}: {e}",
                file.source.display()
            ),
        }
    }
    if let Some(msg) = crate::engine::capture_files::dependency_bytes_size_warning(raw_total) {
        tracing::warn!("{msg}");
    }
}

/// EXR-5: send one engine's uncoalesced record to the observer as a one-engine
/// record notebook, paired with that engine's capture by `run_index` and name.
fn emit_engine_record(
    ctx: &StageContext,
    stage: &str,
    run_index: usize,
    engine_record: &crate::record::EngineRecord,
    unit_order: &[crate::engine::units::Unit],
) {
    let single = crate::record::coalesce(std::slice::from_ref(engine_record), unit_order);
    match single
        .map_err(|e| e.to_string())
        .and_then(|r| serde_json::to_value(&r).map_err(|e| e.to_string()))
    {
        Ok(record) => ctx.observer.on_auxiliary_data(
            stage,
            run_index,
            ENGINE_CAPTURE_RECORD_KIND,
            &serde_json::json!({
                "engine_name": engine_record.engine.name,
                "record": record,
            }),
        ),
        Err(e) => trace_event!(
            ctx,
            EventLevel::Warn,
            "[{}] failed to serialize the engine's execution record: {}",
            engine_record.engine.name,
            e
        ),
    }
}

/// EXR-5 (epic decisions 3 and 33): write the coalesced record to
/// `.quarto/execution-records/<doc path without extension>.ipynb`,
/// project-relative (a `.quarto/` beside a standalone document), with the
/// deterministic serializer, so two renders of the same inputs write the same
/// bytes.
///
/// The record is written as the stage built it, so under a runtime `-M` overlay (the preview
/// applies the session's `-M` to its engine runs) its hashes describe the overlaid metadata,
/// not the source. A later overlay-free reader (a plain `q2 render`, a viewer's staleness
/// check) then sees the copy as stale, which errs the safe way: it re-executes rather than
/// showing outputs the source might not produce. The preview's own stored run is made
/// overlay-free (`quarto_core::record::overlay_free_run`) before it is published.
fn write_record_file(
    ctx: &StageContext,
    stage: &str,
    path: &std::path::Path,
    record: &crate::record::Record,
) -> Result<(), PipelineError> {
    // The reader (the `q2` record source) derives the path from the same function.
    let target = crate::record::execution_record_path(&ctx.project.dir, path);
    let text = crate::record::write_record(record).map_err(|e| {
        PipelineError::stage_error(stage, format!("serializing the execution record: {e}"))
    })?;
    if let Some(parent) = target.parent() {
        ctx.runtime.dir_create(parent, true).map_err(|e| {
            PipelineError::stage_error(stage, format!("creating {}: {e}", parent.display()))
        })?;
    }
    ctx.runtime
        .file_write(&target, text.as_bytes())
        .map_err(|e| {
            PipelineError::stage_error(
                stage,
                format!("writing the execution record {}: {e}", target.display()),
            )
        })
}

/// Derive the per-engine intermediate filename from the source path.
///
/// `foo.qmd` + engine `knitr` → `foo.knitr.rmarkdown`. Echoes knitr's
/// `.rmarkdown` convention but tags the label with the engine name so a
/// multi-engine sequence (bd-5yff4) gives each engine's produced blocks a
/// distinct provenance slot. Used only as a filename label for source
/// attribution; no file needs to exist on disk.
fn intermediate_filename(source_path: &std::path::Path, engine_name: &str) -> String {
    let stem = source_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let joined = source_path.with_file_name(format!("{stem}.{engine_name}.rmarkdown"));
    quarto_util::to_forward_slashes(&joined)
}

/// Serialize a Pandoc AST to QMD text.
///
/// This produces QMD that can be fed to execution engines.
/// Uses pampa's QMD writer which preserves code cell attributes.
pub(crate) fn serialize_ast_to_qmd(
    ast: &quarto_pandoc_types::pandoc::Pandoc,
) -> Result<(String, quarto_source_map::SourceInfo), PipelineError> {
    let (buffer, source_info) =
        pampa::writers::qmd::write_with_source_info(ast).map_err(|diagnostics| {
            PipelineError::stage_error_with_diagnostics("engine-execution", diagnostics)
        })?;

    let text = String::from_utf8(buffer).map_err(|e| {
        PipelineError::stage_error(
            "engine-execution",
            format!("QMD serialization produced invalid UTF-8: {}", e),
        )
    })?;

    Ok((text, source_info))
}

/// Resolve the `execute.timeout` tri-state from document metadata.
///
/// | Metadata value              | Result                           |
/// |-----------------------------|----------------------------------|
/// | integer `N`                 | `Some(Duration::from_secs(N))`   |
/// | boolean `false`             | `None` (no timeout)              |
/// | boolean `true` / absent     | `Some(DEFAULT_EXECUTE_TIMEOUT)`  |
///
/// This is a **pure helper** — no side effects. Tested by the bound test
/// (plan1a-host's "Tri-state bound test" in plan1a-engine.md Phase 4).
fn resolve_execute_timeout(meta: &quarto_pandoc_types::ConfigValue) -> Option<Duration> {
    let Some(val) = meta.get_path(&["execute", "timeout"]) else {
        return Some(DEFAULT_EXECUTE_TIMEOUT);
    };
    // Integer: explicit number of seconds.
    if let Some(secs) = val.as_int() {
        return Some(Duration::from_secs(secs.max(0) as u64));
    }
    // Boolean: false = no timeout, true = use default.
    if let Some(b) = val.as_bool() {
        return if b {
            Some(DEFAULT_EXECUTE_TIMEOUT)
        } else {
            None
        };
    }
    // Unknown value type: fall back to default.
    Some(DEFAULT_EXECUTE_TIMEOUT)
}

/// Plan 7c Phase 3: `.ipynb` input (case-insensitive) — the stored-replay
/// candidate.
pub(crate) fn is_notebook_input(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ipynb"))
}

/// Plan 7c Phase 3: `execute.enabled: true` in the fully merged metadata
/// demands live execution for a notebook; absent/false renders the
/// notebook's stored outputs (Q1 parity). Only a strict boolean `true`
/// demands — anything else never silently routes the document to a
/// kernel.
fn execute_demanded(meta: &quarto_pandoc_types::ConfigValue) -> bool {
    meta.get_path(&["execute", "enabled"])
        .and_then(|enabled| enabled.as_bool())
        .unwrap_or(false)
}

/// The per-format `execute:` defaults table (P7 Task 5, values from
/// `v1.11.3:src/format/formats.ts:315-331` and `formats-shared.ts:170-186`).
/// `None` means "this format has no opinion" (html/base) — the document's
/// own `execute:` scope, if any, is used unchanged.
///
/// Keyed by [`FormatIdentifier`], not the output-extension string
/// (long-tail Phase 1 wrinkle 1: extension keys collide for the tail —
/// `"xml"` would be both opendocument's and docbook's defaults, and Typst's
/// extension is `"pdf"`, not `"typst"`). The old `"docx" | "odt"` arm's Odt
/// half returns together with the `Odt` variant (long-tail Phase 2).
///
/// `default-image-extension: png` is deliberately **not** here — it is a
/// pandoc default (Task 4's `format_pandoc_defaults`), not an `execute`
/// one.
fn format_execute_defaults(
    base_format: FormatIdentifier,
) -> Option<Vec<(&'static str, yaml_rust2::Yaml)>> {
    match base_format {
        FormatIdentifier::Docx => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Real("5".to_string())),
            ("fig-height", yaml_rust2::Yaml::Real("4".to_string())),
        ]),
        FormatIdentifier::Pptx => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Real("11".to_string())),
            ("fig-height", yaml_rust2::Yaml::Real("5.5".to_string())),
            ("echo", yaml_rust2::Yaml::Boolean(false)),
            ("warning", yaml_rust2::Yaml::Boolean(false)),
        ]),
        // Long-tail Phase 2 (Tier A): the wordprocessor trio (odt /
        // opendocument / rtf via `rtfFormat()`'s wordprocessor base) and
        // fb2 (Q1's `createEbookFormat`) all get fig 5×4 — no echo/warning
        // rows, which remain pptx-only. The `plaintextFormat` variants
        // declare no execute defaults and stay `None`.
        FormatIdentifier::Odt
        | FormatIdentifier::Opendocument
        | FormatIdentifier::Rtf
        | FormatIdentifier::Fb2 => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Real("5".to_string())),
            ("fig-height", yaml_rust2::Yaml::Real("4".to_string())),
        ]),
        // Long-tail Phase 5 (Tier D): the JS slide family (Q1's
        // `createHtmlPresentationFormat`) — pptx-shaped code defaults:
        // fig 9.5×6.5 (inches) with echo/warning off, since a slide deck
        // shows neither source nor warnings.
        // Q1 `createHtmlPresentationFormat("RevealJS", 10, 5)`
        // (`src/format/reveal/format-reveal.ts:142`): echo and warnings
        // off, like the other slide formats (bd-cymkcyaf).
        FormatIdentifier::Revealjs => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Real("10".to_string())),
            ("fig-height", yaml_rust2::Yaml::Real("5".to_string())),
            ("echo", yaml_rust2::Yaml::Boolean(false)),
            ("warning", yaml_rust2::Yaml::Boolean(false)),
        ]),
        // Quarto 1's emiljs format (`src/format/emiljs/format-emiljs.ts` on
        // EmilHvitfeldt/quarto-cli, branch `feature/emiljs-format`): a 10×5
        // figure for the 16:9 canvas, echo and warnings off like the other
        // slide formats.
        FormatIdentifier::Emiljs => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Real("10".to_string())),
            ("fig-height", yaml_rust2::Yaml::Real("5".to_string())),
            ("echo", yaml_rust2::Yaml::Boolean(false)),
            ("warning", yaml_rust2::Yaml::Boolean(false)),
        ]),
        // Q1 `dashboardFormat()` (`src/format/dashboard/format-dashboard.ts:74`):
        // `htmlFormat(8, 5)` plus echo/warnings off, every top-level
        // expression shown, and plotly loading its JS from the page
        // rather than a CDN. Dashboard plan D3.
        FormatIdentifier::Dashboard => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Real("8".to_string())),
            ("fig-height", yaml_rust2::Yaml::Real("5".to_string())),
            ("echo", yaml_rust2::Yaml::Boolean(false)),
            ("warning", yaml_rust2::Yaml::Boolean(false)),
            (
                "ipynb-shell-interactivity",
                yaml_rust2::Yaml::String("all".to_string()),
            ),
            ("plotly-connected", yaml_rust2::Yaml::Boolean(false)),
        ]),
        FormatIdentifier::S5
        | FormatIdentifier::Dzslides
        | FormatIdentifier::Slidy
        | FormatIdentifier::Slideous => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Real("9.5".to_string())),
            ("fig-height", yaml_rust2::Yaml::Real("6.5".to_string())),
            ("echo", yaml_rust2::Yaml::Boolean(false)),
            ("warning", yaml_rust2::Yaml::Boolean(false)),
        ]),
        // TeX family (Q1 `format-pdf.ts`): fig 5.5 x 3.5 inches, PDF figures at 300 dpi. These
        // belong here, not in a write-stage hook, because the engines read them before the write
        // stage runs. `context` has none.
        FormatIdentifier::Latex | FormatIdentifier::Pdf => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Real("5.5".to_string())),
            ("fig-height", yaml_rust2::Yaml::Real("3.5".to_string())),
            ("fig-format", yaml_rust2::Yaml::String("pdf".to_string())),
            ("fig-dpi", yaml_rust2::Yaml::Integer(300)),
        ]),
        // `beamerFormat()` (plan 7.2): slide-sized figures, no echo, no warnings.
        FormatIdentifier::Beamer => Some(vec![
            ("fig-width", yaml_rust2::Yaml::Integer(10)),
            ("fig-height", yaml_rust2::Yaml::Integer(7)),
            ("echo", yaml_rust2::Yaml::Boolean(false)),
            ("warning", yaml_rust2::Yaml::Boolean(false)),
        ]),
        _ => None,
    }
}

/// The project environment pairs an engine adds to its child process: the
/// `_environment` values the real environment does not define, plus
/// `QUARTO_PROFILE`. Execution and the availability gate both use it, so a
/// runtime is probed with the environment it will run with.
fn engine_project_env(ctx: &StageContext) -> Vec<(String, String)> {
    let mut pairs = crate::project::environment::env_for_subprocess(&ctx.project_env);
    // QUARTO_PROFILE is applied unconditionally (it may override an
    // inherited value): engine cells must see the normalized active set,
    // exactly as Q1's env write-back guaranteed (bd-fu16z22k).
    if let Some(value) = crate::project::project_profile::quarto_profile_env_value(
        &ctx.project.config.active_config_profiles,
    ) {
        pairs.retain(|(k, _)| k != crate::project::project_profile::QUARTO_PROFILE_VAR);
        pairs.push((
            crate::project::project_profile::QUARTO_PROFILE_VAR.to_string(),
            value,
        ));
    }
    pairs
}

/// Merge the per-format `execute:` defaults **under** the document's own
/// `execute:` scope — the document wins on any key both sides declare
/// (P7 Task 5's acceptance criterion). Returns `None` only when there are
/// no defaults for this format **and** no document scope, preserving the
/// pre-Task-5 behavior exactly (a bare `ast.meta.get("execute").cloned()`)
/// for every non-docx/pptx format.
/// Build the per-document execute environment (GH #1131, bd-8fmuyh4d) and
/// write the `QUARTO_EXECUTE_INFO` file into the document's temp dir.
///
/// Returns the variables every engine delivers to the code it runs (see
/// [`crate::engine::execute_info`]), and the figure options they report,
/// raw, for engines that configure a plotting library with them. Nothing here touches q2's own process
/// environment. A brand that fails to resolve is left out of the file
/// rather than failing the render: the theme and Typst stages own brand
/// diagnostics, and reporting it here too would duplicate them.
#[cfg(not(target_arch = "wasm32"))]
fn prepare_execute_env(
    ctx: &mut StageContext,
    meta: &quarto_pandoc_types::ConfigValue,
    source_context: &quarto_source_map::SourceContext,
    document_metadata: &std::collections::HashMap<
        String,
        crate::engine::ts_protocol::TsMetadataValue,
    >,
) -> Result<
    (
        Vec<(String, String)>,
        Option<crate::engine::execute_info::FigOptions>,
    ),
    PipelineError,
> {
    use crate::engine::execute_info::{
        BrandModesJson, EXECUTE_INFO_FILE_NAME, ExecuteInfoInput, FigOptions, FormatIdentity,
        build_execute_info, path_env,
    };
    use crate::engine::knitr::format::ExecuteConfig;

    let started = std::time::Instant::now();

    let base_format = ctx.format.identifier.as_str();
    // A dashboard is written by pandoc's `html` writer (as knitr's
    // `format_config` reasons).
    let writer = if base_format == "dashboard" {
        "html"
    } else {
        base_format
    };
    let mut execute = ExecuteConfig::with_defaults_for_format(writer);
    if let Some(scope) = merge_execute_scope(ctx.format.identifier, meta.get("execute").cloned()) {
        execute.overlay_document_scope(&scope);
    }

    let brand = {
        let brand_path_ctx = crate::config_paths::PathCtx::for_document(
            Some(source_context),
            &ctx.project.dir,
            &ctx.document.input,
        );
        let resolve_brand_path = crate::config_paths::brand_path_resolver(meta, brand_path_ctx);
        match quarto_sass::resolve_brand_modes(meta, ctx.runtime.as_ref(), &resolve_brand_path) {
            Ok(modes) => modes.map(|modes| BrandModesJson {
                light: modes.light.as_ref().map(brand_json),
                dark: modes.dark.as_ref().map(brand_json),
            }),
            Err(e) => {
                trace_event!(
                    ctx,
                    EventLevel::Debug,
                    "execute info: brand not resolved ({e}); omitted"
                );
                None
            }
        }
    };

    let document_path =
        std::path::absolute(&ctx.document.input).unwrap_or_else(|_| ctx.document.input.clone());
    let metadata = match serde_json::to_value(document_metadata) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    let identity = FormatIdentity {
        target_format: ctx.format.target_format.clone(),
        base_format: base_format.to_string(),
        display_name: ctx.format.display_name.clone(),
        extension_name: ctx.format.extension_name.clone(),
    };
    let info = build_execute_info(&ExecuteInfoInput {
        document_path: &document_path,
        metadata: &metadata,
        identity: &identity,
        writer,
        execute: &execute,
        brand: brand.as_ref(),
    });
    let bytes = serde_json::to_vec(&info)
        .map_err(|e| PipelineError::other(format!("serialize execute info: {e}")))?;
    let built = started.elapsed();

    let info_path = ctx.temp_dir()?.join(EXECUTE_INFO_FILE_NAME);
    ctx.runtime.file_write(&info_path, &bytes).map_err(|e| {
        PipelineError::other(format!("write execute info {}: {e}", info_path.display()))
    })?;

    if std::env::var_os("QUARTO_PERF_STATS").is_some_and(|v| v == "1") {
        eprintln!(
            "perf.execute-info doc={} bytes={} build_us={} total_us={}",
            document_path.display(),
            bytes.len(),
            built.as_micros(),
            started.elapsed().as_micros()
        );
    }

    let mut env = path_env(&ctx.project.dir, &document_path, &info_path);
    let fig = FigOptions::from_execute(&execute);
    env.extend(fig.env());
    Ok((env, Some(fig)))
}

/// One brand mode in Quarto 1's JSON shape: Q1 serializes its `Brand` class,
/// whose `data` field is the brand as written (the field code cells read).
#[cfg(not(target_arch = "wasm32"))]
fn brand_json(brand: &quarto_brand::ResolvedBrand) -> serde_json::Value {
    serde_json::json!({
        "data": serde_json::to_value(&brand.brand).unwrap_or(serde_json::Value::Null),
        "brandDir": brand.dir.as_ref().map(|d| d.to_string_lossy().into_owned()),
    })
}

/// The metadata map sent to TS engines (`TsFormatInfo.metadata`): the
/// merged document metadata, lowered, with its `execute` entry replaced by
/// the format-merged scope ([`merge_execute_scope`]).
///
/// TS engines (julia, marimo) read `execute:` from this map
/// (`metadataAsFormat` on the Node host), never from
/// `ExecutionContext.execute_scope`, so without the overlay the per-format
/// defaults reach knitr and Jupyter but not them (bd-cymkcyaf). A format
/// with no defaults leaves the map as lowered.
fn ts_document_metadata(
    meta: &quarto_pandoc_types::ConfigValue,
    format: FormatIdentifier,
) -> std::collections::HashMap<String, crate::engine::ts_protocol::TsMetadataValue> {
    use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};

    let mut map = crate::project::document_metadata_to_ts_map(meta);
    if format_execute_defaults(format).is_none() {
        return map;
    }
    if let Some(scope) = merge_execute_scope(format, meta.get("execute").cloned()) {
        let source = quarto_source_map::SourceInfo::generated(quarto_source_map::By::unknown());
        let wrapper = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "execute".to_string(),
                key_source: source.clone(),
                value: scope,
            }],
            source,
        );
        if let Some(lowered) =
            crate::project::document_metadata_to_ts_map(&wrapper).remove("execute")
        {
            map.insert("execute".to_string(), lowered);
        }
    }
    map
}

/// The directory a document's code cells run in (GH #1202).
///
/// Matches Quarto 1 (`render-files.ts`, `command/render/project.ts`): the
/// document's own directory, unless the document is part of a project whose
/// `_quarto.yml` sets `project: execute-dir: project`, which runs it from
/// the project root instead. Only the `project:` key counts, as in Quarto 1.
pub fn resolve_execute_dir(
    source_path: &std::path::Path,
    project_dir: &std::path::Path,
    is_single_file: bool,
    project_metadata: Option<&quarto_pandoc_types::ConfigValue>,
) -> std::path::PathBuf {
    let wants_project = !is_single_file
        && project_metadata
            .and_then(|m| m.get("project"))
            .and_then(|p| p.get("execute-dir"))
            .and_then(|d| d.as_str())
            == Some("project");
    if wants_project {
        return project_dir.to_path_buf();
    }
    match source_path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => project_dir.to_path_buf(),
    }
}

pub fn merge_execute_scope(
    base_format: FormatIdentifier,
    document_scope: Option<quarto_pandoc_types::ConfigValue>,
) -> Option<quarto_pandoc_types::ConfigValue> {
    use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};

    let Some(defaults) = format_execute_defaults(base_format) else {
        return document_scope;
    };

    let synthetic_source =
        quarto_source_map::SourceInfo::generated(quarto_source_map::By::unknown());
    let mut entries: Vec<ConfigMapEntry> = defaults
        .into_iter()
        .map(|(key, yaml)| ConfigMapEntry {
            key: key.to_string(),
            key_source: synthetic_source.clone(),
            value: ConfigValue::new_scalar(yaml, synthetic_source.clone()),
        })
        .collect();

    if let Some(doc_scope) = &document_scope
        && let Some(doc_entries) = doc_scope.as_map_entries()
    {
        for doc_entry in doc_entries {
            if let Some(existing) = entries.iter_mut().find(|e| e.key == doc_entry.key) {
                existing.value = doc_entry.value.clone();
                existing.key_source = doc_entry.key_source.clone();
            } else {
                entries.push(doc_entry.clone());
            }
        }
    }

    Some(ConfigValue::new_map(entries, synthetic_source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::FormatIdentifier;
    use crate::stage::LoadedSource;
    use std::path::PathBuf;

    // Helper to create a mock runtime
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
            kind: Option<quarto_system_runtime::PathKind>,
        ) -> quarto_system_runtime::RuntimeResult<bool> {
            // This mock models a filesystem with no real directories
            // (tests assert on plain-file supporting paths like
            // "fig1.png" / "data/table.csv" — none of them are
            // directories). Discriminating on `kind` matters now that
            // `DocumentResourceReport::add_engine_files` calls
            // `runtime.is_dir(..)` (bd-677297ca) to decide whether to
            // expand a supporting entry; a blanket `Ok(true)` made
            // every reported path look like an existing directory,
            // which `dir_list` then "expanded" into nothing.
            Ok(kind != Some(quarto_system_runtime::PathKind::Directory))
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
            Ok(quarto_system_runtime::TempDir::new(PathBuf::from(
                "/nonexistent/q2-mock-temp-dir",
            )))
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

    fn make_test_context_for(input: &str) -> StageContext {
        use crate::format::Format;
        use crate::project::{DocumentInfo, ProjectContext};
        use std::sync::Arc;

        let runtime = Arc::new(MockRuntime);
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path(input);
        let format = Format::html();

        StageContext::new(runtime, format, project, doc).unwrap()
    }

    /// A runtime that serves files from a map and counts reads (plan 3.1). `MockRuntime` and
    /// `RecordingRuntime` return empty reads, so neither can show that a file was read.
    struct ReadCountingRuntime {
        files: std::collections::HashMap<PathBuf, Vec<u8>>,
        reads: std::sync::Mutex<Vec<PathBuf>>,
    }

    impl ReadCountingRuntime {
        fn new(files: &[(&str, &[u8])]) -> Self {
            Self {
                files: files
                    .iter()
                    .map(|(p, b)| (PathBuf::from(p), b.to_vec()))
                    .collect(),
                reads: Default::default(),
            }
        }
        fn read_count(&self) -> usize {
            self.reads.lock().unwrap().len()
        }
    }

    #[async_trait::async_trait]
    impl quarto_system_runtime::SystemRuntime for ReadCountingRuntime {
        fn file_read(
            &self,
            path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            self.reads.lock().unwrap().push(path.to_path_buf());
            self.files.get(path).cloned().ok_or_else(|| {
                quarto_system_runtime::RuntimeError::Io(std::io::Error::from(
                    std::io::ErrorKind::NotFound,
                ))
            })
        }
        fn file_write(
            &self,
            _: &std::path::Path,
            _: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<()> {
            unimplemented!()
        }
        fn path_exists(
            &self,
            _: &std::path::Path,
            _: Option<quarto_system_runtime::PathKind>,
        ) -> quarto_system_runtime::RuntimeResult<bool> {
            unimplemented!()
        }
        fn canonicalize(
            &self,
            _: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            unimplemented!()
        }
        fn path_metadata(
            &self,
            _: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata> {
            unimplemented!()
        }
        fn file_copy(
            &self,
            _: &std::path::Path,
            _: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            unimplemented!()
        }
        fn path_rename(
            &self,
            _: &std::path::Path,
            _: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            unimplemented!()
        }
        fn file_remove(&self, _: &std::path::Path) -> quarto_system_runtime::RuntimeResult<()> {
            unimplemented!()
        }
        fn dir_create(
            &self,
            _: &std::path::Path,
            _: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            unimplemented!()
        }
        fn dir_remove(
            &self,
            _: &std::path::Path,
            _: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            unimplemented!()
        }
        fn dir_list(
            &self,
            _: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
            unimplemented!()
        }
        fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            unimplemented!()
        }
        fn temp_dir(
            &self,
            _: &str,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::TempDir> {
            unimplemented!()
        }
        fn exec_pipe(
            &self,
            _: &str,
            _: &[&str],
            _: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            unimplemented!()
        }
        fn exec_command(
            &self,
            _: &str,
            _: &[&str],
            _: Option<&[u8]>,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput> {
            unimplemented!()
        }
        fn env_get(&self, _: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
            unimplemented!()
        }
        fn env_all(
            &self,
        ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>>
        {
            unimplemented!()
        }
        async fn fetch_url(
            &self,
            _: &str,
        ) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
            unimplemented!()
        }
        fn os_name(&self) -> &'static str {
            "test"
        }
        fn arch(&self) -> &'static str {
            "test"
        }
        fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
            Ok(0)
        }
        fn xdg_dir(
            &self,
            _: quarto_system_runtime::XdgDirKind,
            _: Option<&std::path::Path>,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            unimplemented!()
        }
        fn stdout_write(&self, _: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn stderr_write(&self, _: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
    }

    fn blank_entry() -> crate::record::EngineEntry {
        use crate::record::{AuthorTexts, EngineEntryInput, HashDefinition, RecordBuilder};
        let def = HashDefinition::conservative("ojs");
        RecordBuilder::new("ojs", &def, &[], &AuthorTexts::default())
            .unwrap()
            .finish(EngineEntryInput::default())
            .unwrap()
            .engine
    }

    fn result_with_dependency(files: &[(&str, &str)]) -> crate::engine::ExecuteResult {
        // files: (kind, path) with kind css | js | res
        let pick = |k: &str| -> Vec<&str> {
            files
                .iter()
                .filter(|(kk, _)| *kk == k)
                .map(|(_, p)| *p)
                .collect()
        };
        let dep = serde_json::json!({
            "name": "ojs-runtime",
            "version": "1.0",
            "stylesheets": pick("css"),
            "scripts": pick("js"),
            "resources": pick("res"),
        });
        crate::engine::ExecuteResult {
            html_dependencies: vec![serde_json::from_value(dep).unwrap()],
            ..Default::default()
        }
    }

    #[test]
    fn fold_embeds_stylesheet_and_script_bytes_when_a_record_was_requested() {
        let rt = ReadCountingRuntime::new(&[
            ("/ext/a.css", b"body{}"),
            ("/ext/b.js", b"let x=1;"),
            ("/ext/c.woff2", b"font"),
        ]);
        let result = result_with_dependency(&[
            ("css", "/ext/a.css"),
            ("js", "/ext/b.js"),
            ("res", "/ext/c.woff2"),
        ]);
        let mut entry = blank_entry();
        fold_side_data(&mut entry, &result, &rt, true);
        let keys: Vec<_> = entry.html_dependency_files.keys().cloned().collect();
        assert_eq!(
            keys,
            vec!["libs/ojs-runtime/1.0/a.css", "libs/ojs-runtime/1.0/b.js"],
            "resources are not embedded"
        );
        assert_eq!(
            entry.html_dependency_files["libs/ojs-runtime/1.0/a.css"].data,
            "body{}"
        );
        assert_eq!(rt.read_count(), 2);
    }

    #[test]
    fn fold_reads_no_dependency_file_without_a_requested_record() {
        let rt = ReadCountingRuntime::new(&[("/ext/a.css", b"body{}"), ("/ext/b.js", b"x")]);
        let result = result_with_dependency(&[("css", "/ext/a.css"), ("js", "/ext/b.js")]);
        let mut entry = blank_entry();
        fold_side_data(&mut entry, &result, &rt, false);
        assert!(entry.html_dependency_files.is_empty());
        assert_eq!(rt.read_count(), 0);
        // The dependencies themselves are still recorded.
        assert_eq!(entry.html_dependencies.len(), 1);
    }

    #[test]
    fn fold_encodes_text_as_utf8_and_binary_as_base64() {
        let rt =
            ReadCountingRuntime::new(&[("/ext/a.css", b"a{}\r\n"), ("/ext/b.js", &[0xff, 0xfe])]);
        let result = result_with_dependency(&[("css", "/ext/a.css"), ("js", "/ext/b.js")]);
        let mut entry = blank_entry();
        fold_side_data(&mut entry, &result, &rt, true);
        use crate::record::DependencyEncoding::{Base64, Utf8};
        assert_eq!(
            entry.html_dependency_files["libs/ojs-runtime/1.0/a.css"].encoding,
            Utf8
        );
        assert_eq!(
            entry.html_dependency_files["libs/ojs-runtime/1.0/b.js"].encoding,
            Base64
        );
    }

    #[test]
    fn fold_skips_an_unreadable_file_without_failing() {
        let rt = ReadCountingRuntime::new(&[("/ext/b.js", b"x")]);
        let result = result_with_dependency(&[("css", "/ext/missing.css"), ("js", "/ext/b.js")]);
        let mut entry = blank_entry();
        fold_side_data(&mut entry, &result, &rt, true);
        let keys: Vec<_> = entry.html_dependency_files.keys().cloned().collect();
        assert_eq!(keys, vec!["libs/ojs-runtime/1.0/b.js"]);
    }

    #[test]
    fn dependency_size_warning_fires_only_past_the_threshold() {
        use crate::engine::capture_files::{
            DEPENDENCY_BYTES_WARN_BYTES, dependency_bytes_size_warning,
        };
        assert!(dependency_bytes_size_warning(DEPENDENCY_BYTES_WARN_BYTES).is_none());
        assert!(dependency_bytes_size_warning(DEPENDENCY_BYTES_WARN_BYTES + 1).is_some());
    }

    fn make_test_context() -> StageContext {
        make_test_context_for("/project/test.qmd")
    }

    fn parse_qmd_to_ast(content: &[u8], path: &str) -> DocumentAst {
        use quarto_source_map::SourceContext;

        let mut source_context = SourceContext::new();
        let content_str = String::from_utf8_lossy(content);
        source_context.add_file(path.to_string(), Some(content_str.into_owned()));

        let (ast, ast_context, warnings) =
            pampa::readers::qmd::read(content, false, path, &mut std::io::sink(), true, None)
                .expect("Failed to parse test QMD");

        DocumentAst {
            path: PathBuf::from(path),
            ast,
            ast_context,
            source_context,
            warnings,
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        }
    }

    /// bd-render-failure-unattributed-yxe0v7th, shape 1.
    ///
    /// An engine whose *output* fails to parse. The parse runs against
    /// `result.markdown` (the engine's executed markdown), so the resulting
    /// diagnostic spans index into that buffer — NOT into the original
    /// `.qmd`. The stage must therefore hand back an error that carries the
    /// engine output as its `SourceContext`.
    ///
    /// Revert binding: change the `map_err` on the `read` of
    /// `result.markdown` back to `PipelineError::stage_error_with_diagnostics`
    /// and this test reds — the error becomes a bare `StageError` with no
    /// context, and `run_pipeline`'s generic conversion then rebinds the
    /// spans to the original document's bytes (past EOF → no frame at all;
    /// inside EOF → a confident frame at an arbitrary wrong location).
    struct FaultyOutputEngine;

    impl ExecutionEngine for FaultyOutputEngine {
        fn name(&self) -> &str {
            "faulty"
        }
        fn execute(
            &self,
            _input: &str,
            _ctx: &ExecutionContext,
        ) -> Result<crate::engine::ExecuteResult, crate::engine::ExecutionError> {
            // Deliberately longer than the source document, so a span into
            // this buffer lands past the end of the `.qmd` — the shape the
            // strand reports.
            let mut markdown = String::from("---\ntitle: Test\n---\n\n");
            for _ in 0..40 {
                markdown.push_str("Engine-produced filler paragraph.\n\n");
            }
            markdown.push_str("{{< fa envelope size=1x >}}\n");
            Ok(crate::engine::ExecuteResult::new(markdown))
        }
        fn is_available(&self) -> bool {
            true
        }
        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            if language == "faulty" {
                crate::engine::LanguageClaim::Primary(1)
            } else {
                crate::engine::LanguageClaim::None
            }
        }
    }

    fn faulty_engine_context(input: &str) -> StageContext {
        use crate::format::Format;
        use crate::project::{DocumentInfo, ProjectContext};

        let mut reg = EngineRegistry::new();
        reg.register(Arc::new(FaultyOutputEngine));

        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            registry: Arc::new(reg),
            is_single_file: true,
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        };
        StageContext::new(
            Arc::new(MockRuntime),
            Format::html(),
            project,
            DocumentInfo::from_path(input),
        )
        .unwrap()
    }

    /// The failure must arrive as `PipelineError::Structured`, carrying a
    /// `SourceContext` in which the diagnostic's span resolves.
    #[tokio::test]
    async fn engine_output_parse_error_carries_its_own_source_context() {
        let stage = EngineExecutionStage::new();
        let mut ctx = faulty_engine_context("/project/test.qmd");

        let content = b"---\ntitle: Test\n---\n\n```{faulty}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let err = stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect_err("engine output has an unparseable shortcode");

        let PipelineError::Structured(parse_error) = err else {
            panic!("expected PipelineError::Structured, got {:?}", err);
        };

        let diagnostic = parse_error
            .diagnostics
            .first()
            .expect("a parse diagnostic should be present");
        let location = diagnostic
            .location
            .as_ref()
            .expect("the parse diagnostic should carry a span");

        // The span must resolve to a real file in the attached context.
        // `map_offset` takes an offset *relative* to the SourceInfo, so 0 is
        // the start of the span — this is the same call the ariadne renderer
        // makes to decide whether it can draw a frame at all.
        let mapped = location
            .map_offset(0, &parse_error.source_context)
            .expect("span must resolve in the attached source context");
        let file = parse_error
            .source_context
            .get_file(mapped.file_id)
            .expect("resolved file id must exist in the attached context");

        assert_eq!(
            file.path, "/project/test.faulty.rmarkdown",
            "the span belongs to the engine intermediate, so that is what \
             must be named"
        );
    }

    /// The registered content must be the *engine output*, and the span must
    /// fall inside it. This is the assertion that fails loudly for the
    /// wrong-frame face of the bug: binding these offsets to the original
    /// `.qmd` puts them past its end (or, for a long document, over
    /// unrelated text).
    #[tokio::test]
    async fn engine_output_parse_error_span_is_in_range_for_engine_output() {
        let stage = EngineExecutionStage::new();
        let mut ctx = faulty_engine_context("/project/test.qmd");

        let content = b"---\ntitle: Test\n---\n\n```{faulty}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let err = stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect_err("engine output has an unparseable shortcode");

        let PipelineError::Structured(parse_error) = err else {
            panic!("expected PipelineError::Structured, got {:?}", err);
        };

        let diagnostic = &parse_error.diagnostics[0];
        let location = diagnostic.location.as_ref().unwrap();
        let mapped = location.map_offset(0, &parse_error.source_context).unwrap();
        let file = parse_error.source_context.get_file(mapped.file_id).unwrap();
        let registered = file
            .content
            .as_ref()
            .expect("the intermediate must be registered WITH its content");

        assert!(
            registered.contains("Engine-produced filler paragraph."),
            "registered content must be the engine output, not the source \
             document"
        );
        assert!(
            location.start_offset() < registered.len(),
            "span offset {} must fall inside the {}-byte engine output",
            location.start_offset(),
            registered.len()
        );
        assert!(
            location.start_offset() >= content.len(),
            "sanity: this span is past the end of the {}-byte source \
             document, which is exactly why binding it there loses the frame",
            content.len()
        );
    }

    #[test]
    fn test_stage_metadata() {
        let stage = EngineExecutionStage::new();
        assert_eq!(stage.name(), "engine-execution");
        assert_eq!(stage.input_kind(), PipelineDataKind::DocumentAst);
        assert_eq!(stage.output_kind(), PipelineDataKind::DocumentAst);
    }

    #[tokio::test]
    async fn test_markdown_engine_passthrough() {
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();

        let content = b"---\ntitle: Test\n---\n\n# Hello\n\nWorld";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        // Get the original block count
        let original_block_count = doc_ast.ast.blocks.len();

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();

        let result = output.into_document_ast().expect("Should be DocumentAst");

        // Markdown engine should pass through unchanged
        assert_eq!(result.ast.blocks.len(), original_block_count);
        assert!(ctx.diagnostics.is_empty());
    }

    #[tokio::test]
    async fn test_explicit_markdown_engine() {
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();

        // Explicit engine: markdown
        let content = b"---\ntitle: Test\nengine: markdown\n---\n\n# Hello\n\nWorld";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();

        let result = output.into_document_ast().expect("Should be DocumentAst");

        // Should pass through unchanged
        assert!(!result.ast.blocks.is_empty());
        assert!(ctx.diagnostics.is_empty());
    }

    #[tokio::test]
    async fn test_unknown_engine_falls_back() {
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();

        // Unknown engine should fall back to markdown with warning
        let content = b"---\ntitle: Test\nengine: unknown-engine\n---\n\n# Hello";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();

        let result = output.into_document_ast().expect("Should be DocumentAst");

        // With resolution-driven execution (Task 9): no code cells in the
        // document → resolve_engines returns an empty sequence → no engine
        // runs, no diagnostic emitted. The document still passes through.
        assert!(!result.ast.blocks.is_empty());
    }

    /// Plan 6 Phase 3: a `ResolutionNote` (here, an `engine:`-entry naming an
    /// unregistered engine — "ghost" — while carrying a claim table) must be
    /// drained into `ctx.diagnostics` as a warning-severity `DiagnosticMessage`
    /// — NOT merely land in `resolution.notes` (the resolver unit tests in
    /// `engine::resolution` stop there; this test covers the STAGE-level drain).
    ///
    /// Revert binding: delete the `ctx.add_diagnostics(resolution.notes...)`
    /// line added after the `ctx.engine_resolution` stash — the note stays in
    /// `resolution.notes`, never reaches `ctx.diagnostics` → this test reds.
    #[tokio::test]
    async fn resolution_note_drains_to_diagnostics() {
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();

        // "ghost" is not a registered engine; its `engine:`-entry claim table
        // is skipped with a `ResolutionNote::UnknownOverrideEngine`. A
        // non-empty language scan is required — an empty scan short-circuits
        // resolution (P2) before the table-building code ever runs — but the
        // cell's language must be one NO real built-in engine (markdown /
        // knitr / jupyter, all live in `ctx.registry` here) would claim,
        // otherwise a real engine attempts real execution and fails on
        // missing runtimes in this test environment. `engine:` being
        // explicit also keeps T4 (jupyter's universal fallback) gated off.
        let content = b"---\ntitle: Test\nengine:\n  - ghost:\n      claims: [faketest]\n---\n\n```{faketest}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let _output = stage.run(input, &mut ctx).await.unwrap();

        assert!(
            ctx.diagnostics.iter().any(|d| {
                d.kind == quarto_error_reporting::DiagnosticKind::Warning
                    && d.title.contains("ghost")
                    && d.title.contains("not a registered engine")
            }),
            "expected a warning-severity diagnostic naming the unknown \
             override engine 'ghost'; got: {:?}",
            ctx.diagnostics
        );
    }

    // ── `.md` inputs never execute engines (bd-6d2wj4zp S5) ──────
    //
    // An engine specification on a `.md` document is ignored with
    // warning `Q-2-40`; execution is skipped entirely (no fallback
    // warnings, no engine runs). A `.md` without engine metadata —
    // or with the explicit no-op `engine: markdown` — stays silent.

    #[tokio::test]
    async fn md_with_engine_key_warns_and_skips_execution() {
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context_for("/project/notes.md");

        let content = b"---\ntitle: Test\nengine: jupyter\n---\n\n# Hello\n\nWorld";
        let doc_ast = parse_qmd_to_ast(content, "/project/notes.md");
        let original_block_count = doc_ast.ast.blocks.len();

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().expect("Should be DocumentAst");

        assert_eq!(
            result.ast.blocks.len(),
            original_block_count,
            "AST passes through unexecuted"
        );
        assert_eq!(ctx.diagnostics.len(), 1, "{:?}", ctx.diagnostics);
        assert_eq!(ctx.diagnostics[0].code.as_deref(), Some("Q-2-40"));
        let text = format!("{:?}", ctx.diagnostics[0]);
        assert!(text.contains("jupyter"), "names the ignored engine: {text}");
    }

    #[tokio::test]
    async fn md_with_engine_toplevel_key_warns() {
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context_for("/project/notes.md");

        let content = b"---\ntitle: Test\njupyter:\n  kernel: python3\n---\n\n# Hello";
        let doc_ast = parse_qmd_to_ast(content, "/project/notes.md");

        let input = PipelineData::DocumentAst(doc_ast);
        stage.run(input, &mut ctx).await.unwrap();

        assert_eq!(ctx.diagnostics.len(), 1, "{:?}", ctx.diagnostics);
        assert_eq!(ctx.diagnostics[0].code.as_deref(), Some("Q-2-40"));
    }

    #[tokio::test]
    async fn md_without_engine_metadata_is_silent() {
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context_for("/project/notes.md");

        let content = b"---\ntitle: Test\n---\n\n# Hello\n\nWorld";
        let doc_ast = parse_qmd_to_ast(content, "/project/notes.md");

        let input = PipelineData::DocumentAst(doc_ast);
        stage.run(input, &mut ctx).await.unwrap();
        assert!(ctx.diagnostics.is_empty(), "{:?}", ctx.diagnostics);
    }

    #[tokio::test]
    async fn md_with_explicit_markdown_engine_is_silent() {
        // `engine: markdown` asks for exactly what `.md` does anyway;
        // warning would be noise.
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context_for("/project/notes.md");

        let content = b"---\ntitle: Test\nengine: markdown\n---\n\n# Hello";
        let doc_ast = parse_qmd_to_ast(content, "/project/notes.md");

        let input = PipelineData::DocumentAst(doc_ast);
        stage.run(input, &mut ctx).await.unwrap();
        assert!(ctx.diagnostics.is_empty(), "{:?}", ctx.diagnostics);
    }

    #[tokio::test]
    async fn md_with_unknown_engine_gets_q_2_40_not_fallback_warning() {
        // The `.md` skip happens before engine resolution, so the
        // "not available in this build" fallback warning must not
        // also fire.
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context_for("/project/notes.md");

        let content = b"---\ntitle: Test\nengine: unknown-engine\n---\n\n# Hello";
        let doc_ast = parse_qmd_to_ast(content, "/project/notes.md");

        let input = PipelineData::DocumentAst(doc_ast);
        stage.run(input, &mut ctx).await.unwrap();
        assert_eq!(ctx.diagnostics.len(), 1, "{:?}", ctx.diagnostics);
        assert_eq!(ctx.diagnostics[0].code.as_deref(), Some("Q-2-40"));
    }

    // bd-itj2mjkr: engine-produced blocks must attribute to the engine
    // intermediate's slot even when `MetadataMergeStage` has already
    // registered config files into the SourceContext. Those hash-id
    // registrations grow `source_context.files` without growing
    // `ast_context.filenames`, so deriving the intermediate's FileId from
    // `filenames.len()` points the remapped executed AST at whatever file
    // occupies that dense slot (in a project render: `_quarto.yml`).
    #[tokio::test]
    async fn engine_blocks_attribute_to_intermediate_after_config_registration() {
        use crate::engine::{EngineRegistry, ExecuteResult, ExecutionContext, ExecutionEngine};
        use std::sync::Arc;

        struct StubEngine;
        impl ExecutionEngine for StubEngine {
            fn name(&self) -> &str {
                "stub"
            }
            fn execute(
                &self,
                input: &str,
                _ctx: &ExecutionContext,
            ) -> std::result::Result<ExecuteResult, crate::engine::ExecutionError> {
                // Append a paragraph so reconcile yields engine-attributed
                // blocks alongside kept originals.
                Ok(ExecuteResult::new(format!(
                    "{input}\n\nEngineProducedParagraph\n"
                )))
            }
            fn claims_language(
                &self,
                language: &str,
                _first_class: Option<&str>,
            ) -> crate::engine::LanguageClaim {
                if language == "stub" {
                    crate::engine::LanguageClaim::Primary(1)
                } else {
                    crate::engine::LanguageClaim::None
                }
            }
            fn is_available(&self) -> bool {
                true
            }
        }

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(StubEngine));
        // The stage is stateless on this branch: it reads the registry from
        // `ctx.registry` rather than owning one, so main's
        // `EngineExecutionStage::with_registry(...)` becomes `new()` plus an
        // injected context registry.
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        // The document needs a real code cell. On this branch a document with
        // no computational languages short-circuits to a markdown passthrough
        // with an *empty* engine sequence (`prepare_resolution`'s empty-scan
        // return), so an `engine:` key alone no longer causes execution the
        // way it did on main. The cell is incidental to what this test pins —
        // the FileId attribution of engine-produced blocks — but without it
        // the engine never runs and there is nothing to attribute.
        // A `{stub}` cell is required: on this branch a document with no
        // computational languages short-circuits to a markdown passthrough
        // with an empty engine sequence (`prepare_resolution`'s empty-scan
        // return), so an `engine:` key alone no longer causes execution the
        // way it did on main. Same shape as
        // `test_engine_execution_remaps_new_blocks_to_intermediate`: the cell
        // language matches the engine name, which `claims_language` claims.
        // The cell is incidental to what this test pins — FileId attribution
        // of engine-produced blocks after a config registration — but without
        // it the engine never runs and there is nothing to attribute.
        let content =
            b"---\ntitle: Test\nengine: stub\n---\n\n# Hello\n\n```{stub}\nx\n```\n\nWorld";
        let mut doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        // Simulate MetadataMergeStage's project-config registration: a
        // quarto-yaml hash FileId bound via add_file_with_id. This is the
        // state every project render is in when the engine stage runs.
        let config_path = "/project/_quarto.yml";
        let config_id = quarto_yaml::file_id_for_filename(config_path);
        doc_ast.ast_context.source_context.add_file_with_id(
            config_id,
            config_path.to_string(),
            Some("project:\n  type: default\n".to_string()),
        );

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().expect("Should be DocumentAst");

        let engine_block = result
            .ast
            .blocks
            .iter()
            .find(|b| format!("{b:?}").contains("EngineProducedParagraph"))
            .expect("engine-produced paragraph must be present");
        let fid = engine_block
            .source_info()
            .root_file_id()
            .expect("engine block must carry a resolvable FileId");
        let file = result
            .ast_context
            .source_context
            .get_file(fid)
            .expect("engine block FileId must resolve in the source context");
        assert!(
            file.path.contains(".stub.rmarkdown"),
            "engine-produced block must attribute to the engine intermediate, \
             not `{}`",
            file.path
        );

        // Control: a kept original block still attributes to the document.
        let kept_block = result
            .ast
            .blocks
            .iter()
            .find(|b| format!("{b:?}").contains("Hello"))
            .expect("original heading must be kept");
        let kept_fid = kept_block.source_info().root_file_id().unwrap();
        let kept_file = result
            .ast_context
            .source_context
            .get_file(kept_fid)
            .unwrap();
        assert_eq!(
            kept_file.path, "/project/test.qmd",
            "kept original block must still attribute to the document"
        );
    }

    /// bd-8svy3p89: an engine for the metadata round-trip tests. It claims
    /// `{stub}` cells and returns its input passed through `transform`.
    struct TransformEngine(fn(&str) -> String);
    impl crate::engine::ExecutionEngine for TransformEngine {
        fn name(&self) -> &str {
            "stub"
        }
        fn execute(
            &self,
            input: &str,
            _ctx: &crate::engine::ExecutionContext,
        ) -> std::result::Result<crate::engine::ExecuteResult, crate::engine::ExecutionError>
        {
            Ok(crate::engine::ExecuteResult::new((self.0)(input)))
        }
        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            if language == "stub" {
                crate::engine::LanguageClaim::Primary(1)
            } else {
                crate::engine::LanguageClaim::None
            }
        }
        fn is_available(&self) -> bool {
            true
        }
    }

    /// Run a one-cell document whose merged metadata also holds `probe:`
    /// (the values a project or extension would contribute) through the
    /// engine stage with `TransformEngine(transform)`.
    async fn run_with_probe_meta(
        transform: fn(&str) -> String,
        probe: &[(&str, quarto_pandoc_types::ConfigValue)],
    ) -> DocumentAst {
        let mut registry = crate::engine::EngineRegistry::new();
        registry.register(std::sync::Arc::new(TransformEngine(transform)));
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = std::sync::Arc::new(registry);

        let content = b"---\ntitle: Before\nengine: stub\n---\n\n```{stub}\nx\n```\n";
        let mut doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");
        for (key, value) in probe {
            doc_ast.ast.meta.insert_path(&["probe", key], value.clone());
        }
        let output = stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();
        output.into_document_ast().expect("Should be DocumentAst")
    }

    /// One value of each kind the round-trip used to mangle (the
    /// investigation's probe matrix,
    /// `claude-notes/plans/engine-metadata-round-trip-investigation/`).
    fn probe_values() -> Vec<(&'static str, quarto_pandoc_types::ConfigValue)> {
        use quarto_pandoc_types::ConfigValue;
        use yaml_rust2::Yaml;
        // A real (non-sentinel) span, as a project file would give.
        let si = || quarto_source_map::SourceInfo::original(quarto_source_map::FileId(77), 3, 9);
        let s = |v: &str| ConfigValue::new_scalar(Yaml::String(v.into()), si());
        vec![
            // GH #1152: an extension's rebased theme path.
            (
                "path-underscores",
                ConfigValue::new_path("_extensions/a/_b.scss".into(), si()),
            ),
            (
                "path-plain",
                ConfigValue::new_path("styles/main.css".into(), si()),
            ),
            (
                "glob",
                ConfigValue::new_glob("posts/*_draft_*.qmd".into(), si()),
            ),
            ("expr", ConfigValue::new_expr("params$x".into(), si())),
            ("url", s("https://example.com/a_b_/c")),
            ("markdown-chars", s("a [b](c) `d`")),
            ("html", s("<b>x</b>")),
            ("cite", s("@ref")),
            ("math", s("$x$")),
            ("multiline", s("line1\nline2")),
            ("empty", s("")),
            ("bool", ConfigValue::new_scalar(Yaml::Boolean(true), si())),
        ]
    }

    // bd-8svy3p89 (and GH #1152): the round-trip re-reads the merged
    // metadata as document markdown. Values the engine did not change
    // come back exactly as they went in: kind, text and span.
    #[tokio::test]
    async fn engine_round_trip_keeps_untouched_metadata() {
        let probe = probe_values();
        let result = run_with_probe_meta(|input| input.to_string(), &probe).await;
        for (key, before) in &probe {
            let after = result
                .ast
                .meta
                .get_path(&["probe", key])
                .unwrap_or_else(|| panic!("probe.{key} survives"));
            assert_eq!(after, before, "probe.{key} changed across the engine run");
        }
    }

    // bd-8svy3p89: a value the engine does change (as front-matter span
    // evaluation does) is taken from the engine's output, and its
    // untouched siblings are not.
    #[tokio::test]
    async fn engine_change_to_metadata_is_taken() {
        let probe = probe_values();
        let result = run_with_probe_meta(
            |input| input.replacen("title: Before", "title: After", 1),
            &probe,
        )
        .await;
        let title = result.ast.meta.get("title").expect("title");
        assert_eq!(title.as_plain_text().as_deref(), Some("After"));
        let (_, path_before) = &probe[0];
        assert_eq!(
            result.ast.meta.get_path(&["probe", "path-underscores"]),
            Some(path_before)
        );
    }

    #[tokio::test]
    async fn test_wrong_input_type() {
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();

        // Feed wrong input type
        let source = LoadedSource::new(PathBuf::from("/project/test.qmd"), vec![]);
        let input = PipelineData::LoadedSource(source);

        let result = stage.run(input, &mut ctx).await;
        assert!(result.is_err());

        let err = result.unwrap_err();
        assert!(matches!(err, PipelineError::UnexpectedInput { .. }));
    }

    // ──────────────────────────────────────────────────────────────────────────
    // P2-12: registered OWNING engine whose runtime is absent must LOUD-ERROR,
    // not silently fall back to markdown.
    //
    // Binding test: end-to-end through `run()` with a registered-but-unavailable
    // engine. Currently (before P2-12) the stage warns + falls back to markdown
    // (Ok). After P2-12 it must Err loudly.
    //
    // Vacuity revert: remove the after-resolution availability gate (always
    // fall back to markdown) ⇒ this test goes RED (result is Ok, not Err).
    // ──────────────────────────────────────────────────────────────────────────

    /// Helper: an engine that is registered in the registry (so resolution
    /// puts it in the sequence) but whose runtime is absent (`is_available =
    /// false`). Used by P2-12 tests.
    struct RegisteredUnavailableEngine;

    impl crate::engine::ExecutionEngine for RegisteredUnavailableEngine {
        fn name(&self) -> &str {
            "registered-unavailable"
        }
        fn execute(
            &self,
            _input: &str,
            _ctx: &crate::engine::ExecutionContext,
        ) -> std::result::Result<crate::engine::ExecuteResult, crate::engine::ExecutionError>
        {
            unreachable!("registered-unavailable is never invoked")
        }
        fn is_available(&self) -> bool {
            false
        }
        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            if language == "registered-unavailable" {
                crate::engine::LanguageClaim::Primary(1)
            } else {
                crate::engine::LanguageClaim::None
            }
        }
    }

    /// P2-12: a registered engine with `is_available()=false` and no spliced
    /// capture must cause `run()` to return a loud `PipelineError`, not Ok.
    #[tokio::test]
    async fn test_p2_12_owning_engine_unavailable_fails_loudly() {
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(RegisteredUnavailableEngine));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        // Document declares the engine + has a cell so resolution puts it in
        // the sequence (resolution-driven execution, Task 9).
        let content =
            b"---\nengine: registered-unavailable\n---\n\n```{registered-unavailable}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let result = stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await;

        // P2-12: must be a loud error, NOT a silent markdown fallback (Ok +
        // warning). The render must halt with an actionable message.
        assert!(
            result.is_err(),
            "P2-12: registered but unavailable owning engine must loud-error through pipeline; \
             got Ok (old silent-fallback behaviour)"
        );
        let err_msg = format!("{}", result.unwrap_err());
        assert!(
            err_msg.contains("registered-unavailable"),
            "P2-12: error message must name the engine; got: {err_msg}"
        );
        // No "not available" warning diagnostic (the hard error IS the signal).
        assert!(
            !ctx.diagnostics
                .iter()
                .any(|d| d.title.contains("not available")),
            "P2-12: error path must not also emit a warning; got: {:?}",
            ctx.diagnostics
                .iter()
                .map(|d| d.title.clone())
                .collect::<Vec<_>>()
        );
    }

    /// P2-12 guard: a registered unavailable engine that IS in `spliced_engines`
    /// must still fall back silently (the output was recorded server-side).
    #[tokio::test]
    async fn test_p2_12_spliced_unavailable_engine_still_silent() {
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(RegisteredUnavailableEngine));

        // Mark as spliced — preview pipeline with a server-recorded capture.
        let stage = EngineExecutionStage::new()
            .with_spliced_engines(["registered-unavailable".to_string()]);
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        let content =
            b"---\nengine: registered-unavailable\n---\n\n```{registered-unavailable}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        // Must NOT fail — spliced capture means the output is already present.
        let result = stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await;
        assert!(
            result.is_ok(),
            "spliced + unavailable must still fall back silently, not loud-error; \
             got: {:?}",
            result.unwrap_err()
        );
        // No warning about availability either.
        assert!(
            !ctx.diagnostics
                .iter()
                .any(|d| d.title.contains("not available")),
            "spliced engine must suppress the availability warning; got: {:?}",
            ctx.diagnostics
                .iter()
                .map(|d| d.title.clone())
                .collect::<Vec<_>>()
        );
    }

    // ── Cell-less pages with a declared engine (JOL-2a) ─────────────────
    //
    // Q1 reads the engine from the document's own front matter. A page with
    // no cells that declares one therefore reaches the engine stage; a
    // declaration that lives only in a project layer does not.

    /// Stub engine: claims nothing, counts how often it executes, and
    /// returns its input unchanged.
    struct CountingEngine {
        name: &'static str,
        available: bool,
        runs: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl CountingEngine {
        fn arc(
            name: &'static str,
            available: bool,
        ) -> (Arc<Self>, Arc<std::sync::atomic::AtomicUsize>) {
            let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let engine = Arc::new(Self {
                name,
                available,
                runs: runs.clone(),
            });
            (engine, runs)
        }
    }

    impl crate::engine::ExecutionEngine for CountingEngine {
        fn name(&self) -> &str {
            self.name
        }
        fn execute(
            &self,
            input: &str,
            _ctx: &crate::engine::ExecutionContext,
        ) -> std::result::Result<crate::engine::ExecuteResult, crate::engine::ExecutionError>
        {
            self.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(crate::engine::ExecuteResult::new(input))
        }
        fn is_available(&self) -> bool {
            self.available
        }
        fn claims_language(
            &self,
            _language: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            crate::engine::LanguageClaim::None
        }
    }

    fn context_with_engines(engines: Vec<Arc<dyn crate::engine::ExecutionEngine>>) -> StageContext {
        let mut registry = EngineRegistry::empty();
        registry.register(Arc::new(crate::engine::MarkdownEngine::new()));
        for e in engines {
            registry.register(e);
        }
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        ctx
    }

    /// Case 1: the document's own front matter declares an engine whose
    /// runtime is missing (R absent for `engine: knitr`) and the page has no
    /// cells. Hard error, as in Q1.
    #[tokio::test]
    async fn cell_less_declared_engine_with_missing_runtime_is_a_hard_error() {
        let (engine, runs) = CountingEngine::arc("knitr", false);
        let mut ctx = context_with_engines(vec![engine]);
        let doc_ast = parse_qmd_to_ast(
            b"---\nengine: knitr\n---\n\nNo cells here.\n",
            "/project/test.qmd",
        );

        let err = EngineExecutionStage::new()
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect_err("a declared engine with no runtime must fail the render");
        let msg = format!("{err}");
        assert!(
            msg.contains("knitr") && msg.contains("not available"),
            "unexpected error: {msg}"
        );
        assert_eq!(runs.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// Case 2: the declared engine is not registered at all (Jupyter in a
    /// WASM build). The plan expected the "not available in this build"
    /// warning, but `explicitly_declared_engines` drops engines the registry
    /// lacks, so the engine never reaches the stage's fallback and the page
    /// renders silently, as it did before JOL-2a. Pinned as found; whether
    /// the hub should warn is Gordon's call.
    #[tokio::test]
    async fn cell_less_declared_engine_not_in_build_is_silent() {
        let mut ctx = context_with_engines(vec![]);
        let doc_ast = parse_qmd_to_ast(
            b"---\njupyter: python3\n---\n\nNo cells here.\n",
            "/project/test.qmd",
        );

        EngineExecutionStage::new()
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect("an engine missing from the build does not fail the render");
        assert!(ctx.diagnostics.is_empty(), "{:?}", ctx.diagnostics);
    }

    /// Case 3: a plain page in a project whose `_quarto.yml` declares an
    /// engine runs none (Q1 ignores a project-level declaration).
    #[tokio::test]
    async fn cell_less_page_with_project_declared_engine_runs_none() {
        use quarto_pandoc_types::config_value::ConfigMapEntry;
        use quarto_source_map::{FileId, SourceInfo};

        let (engine, runs) = CountingEngine::arc("knitr", false);
        let mut ctx = context_with_engines(vec![engine]);
        let mut doc_ast = parse_qmd_to_ast(
            b"---\ntitle: Test\n---\n\nNo cells here.\n",
            "/project/test.qmd",
        );
        // The declaration arrives from a project layer: its source roots at
        // a hash-based file id, not the document's own `FileId(0)`.
        let foreign = SourceInfo::original(FileId(0x1234_5678), 0, 1);
        let mut entries = doc_ast.ast.meta.as_map_entries().unwrap().to_vec();
        entries.push(ConfigMapEntry {
            key: "engine".to_string(),
            key_source: foreign.clone(),
            value: quarto_pandoc_types::ConfigValue::new_string("knitr", foreign.clone()),
        });
        doc_ast.ast.meta = quarto_pandoc_types::ConfigValue::new_map(entries, foreign);

        EngineExecutionStage::new()
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect("a project-level declaration must not start an engine");
        assert_eq!(runs.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(ctx.diagnostics.is_empty(), "{:?}", ctx.diagnostics);
    }

    /// Case 4, pinning an accepted quirk (Gordon, 2026-10-31): project
    /// `engine: [knitr]` merged with document `engine: [jupyter]` yields one
    /// array rooted at the document's file id, so the own-file rule fires
    /// and the project's engine starts on a cell-less page. With R missing
    /// the render fails on knitr. A later change must be deliberate.
    #[tokio::test]
    async fn cell_less_page_with_merged_project_and_document_engines_runs_both() {
        let (knitr, knitr_runs) = CountingEngine::arc("knitr", false);
        let (jupyter, _) = CountingEngine::arc("jupyter", true);
        let mut ctx = context_with_engines(vec![knitr, jupyter]);
        // The merged array, as the pipeline hands it to the stage.
        let doc_ast = parse_qmd_to_ast(
            b"---\nengine: [knitr, jupyter]\n---\n\nNo cells here.\n",
            "/project/test.qmd",
        );

        let err = EngineExecutionStage::new()
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect_err("the project's knitr starts and fails without R");
        assert!(format!("{err}").contains("knitr"), "{err}");
        assert_eq!(knitr_runs.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// With the runtime present, a declared engine on a cell-less page runs
    /// exactly once (the page still goes through the engine), without
    /// diagnostics.
    #[tokio::test]
    async fn cell_less_declared_engine_with_runtime_runs_once() {
        let (engine, runs) = CountingEngine::arc("jupyter", true);
        let mut ctx = context_with_engines(vec![engine]);
        let doc_ast = parse_qmd_to_ast(
            b"---\njupyter: python3\n---\n\nNo cells here.\n",
            "/project/test.qmd",
        );

        EngineExecutionStage::new()
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect("render succeeds");
        assert_eq!(runs.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(ctx.diagnostics.is_empty(), "{:?}", ctx.diagnostics);
    }

    #[test]
    fn test_engine_fallback_with_unavailable_engine() {
        let stage = EngineExecutionStage::new();
        let registry = Arc::new(EngineRegistry::new());
        let mut warnings = Vec::new();

        // Request an engine that doesn't exist (UNREGISTERED — different from
        // P2-12 which targets REGISTERED-but-unavailable engines).
        // Unregistered engines still warn + fall back to markdown (unchanged).
        let engine = stage
            .get_engine_with_fallback(
                "nonexistent-engine",
                &registry,
                Path::new("doc.qmd"),
                None,
                &[],
                &mut warnings,
            )
            .expect("unregistered engine falls back to markdown (not a loud error)");

        // Should fall back to markdown
        assert_eq!(engine.name(), "markdown");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].title.contains("not available"));
    }

    // bd-sauc9iiq: when an engine's output was already spliced into the AST
    // out-of-band (q2-preview capture replay), the fallback-to-markdown
    // warning is misleading — the user *did* see execution results. Naming
    // the engine via `with_spliced_engines` suppresses that warning.
    #[test]
    fn test_spliced_engine_suppresses_fallback_warning() {
        let stage =
            EngineExecutionStage::new().with_spliced_engines(["nonexistent-engine".to_string()]);
        let registry = Arc::new(EngineRegistry::new());
        let mut warnings = Vec::new();

        let engine = stage
            .get_engine_with_fallback(
                "nonexistent-engine",
                &registry,
                Path::new("doc.qmd"),
                None,
                &[],
                &mut warnings,
            )
            .expect("unregistered spliced engine falls back to markdown (not a loud error)");

        // Still falls back to markdown (the engine isn't registered)...
        assert_eq!(engine.name(), "markdown");
        // ...but the misleading "(no execution)" warning is suppressed,
        // because the output was provided via a spliced capture.
        assert!(
            warnings.is_empty(),
            "expected no fallback warning for a spliced engine, got: {:?}",
            warnings.iter().map(|w| w.title.clone()).collect::<Vec<_>>()
        );
    }

    // Guard against over-suppression: an engine that was *not* spliced must
    // still warn, even when a sibling engine was spliced. Keyed per-engine.
    #[test]
    fn test_unspliced_engine_still_warns_when_sibling_spliced() {
        let stage =
            EngineExecutionStage::new().with_spliced_engines(["spliced-engine".to_string()]);
        let registry = Arc::new(EngineRegistry::new());
        let mut warnings = Vec::new();

        // The spliced one is silent.
        let e1 = stage
            .get_engine_with_fallback(
                "spliced-engine",
                &registry,
                Path::new("doc.qmd"),
                None,
                &[],
                &mut warnings,
            )
            .expect("spliced unregistered engine falls back silently (not a loud error)");
        assert_eq!(e1.name(), "markdown");
        assert!(warnings.is_empty());

        // A different, un-spliced engine still warns as before.
        let e2 = stage
            .get_engine_with_fallback(
                "other-engine",
                &registry,
                Path::new("doc.qmd"),
                None,
                &[],
                &mut warnings,
            )
            .expect("unregistered unspliced engine falls back with warning (not a loud error)");
        assert_eq!(e2.name(), "markdown");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].title.contains("not available"));
        assert!(warnings[0].title.contains("other-engine"));
    }

    // End-to-end through `run`: a doc declaring an unregistered engine whose
    // name is marked spliced produces no engine-fallback diagnostic.
    #[tokio::test]
    async fn test_spliced_engine_no_diagnostic_through_run() {
        let stage =
            EngineExecutionStage::new().with_spliced_engines(["unknown-engine".to_string()]);
        let mut ctx = make_test_context();

        let content = b"---\ntitle: Test\nengine: unknown-engine\n---\n\n# Hello";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();

        let result = output.into_document_ast().expect("Should be DocumentAst");
        assert!(!result.ast.blocks.is_empty());
        // No "not available" diagnostic should have been emitted.
        assert!(
            !ctx.diagnostics
                .iter()
                .any(|d| d.title.contains("not available")),
            "expected no engine-fallback diagnostic, got: {:?}",
            ctx.diagnostics
                .iter()
                .map(|d| d.title.clone())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_serialize_ast_to_qmd() {
        let content = b"---\ntitle: Test\n---\n\n# Hello\n\nWorld";
        let doc_ast = parse_qmd_to_ast(content, "test.qmd");

        let (qmd, source_info) = serialize_ast_to_qmd(&doc_ast.ast).unwrap();

        // Should contain the title
        assert!(qmd.contains("title"));
        // Should contain the heading
        assert!(qmd.contains("Hello"));
        // Should have source provenance
        assert!(
            matches!(source_info, quarto_source_map::SourceInfo::Concat { .. }),
            "Expected Concat SourceInfo from serialization"
        );
        // Should contain the paragraph
        assert!(qmd.contains("World"));
    }

    #[test]
    fn test_stage_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<EngineExecutionStage>();
    }

    /// Mock engine that returns includes to test the knitr gap fix.
    ///
    /// Declares `claims_language` Primary(1) for "mock-includes" so the
    /// resolver includes it in the sequence when a `{mock-includes}` cell
    /// is present (resolution-driven execution, Task 9).
    struct MockIncludesEngine;

    impl crate::engine::ExecutionEngine for MockIncludesEngine {
        fn name(&self) -> &str {
            "mock-includes"
        }

        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            if language == "mock-includes" {
                crate::engine::LanguageClaim::Primary(1)
            } else {
                crate::engine::LanguageClaim::None
            }
        }

        fn execute(
            &self,
            input: &str,
            _ctx: &crate::engine::ExecutionContext,
        ) -> std::result::Result<crate::engine::ExecuteResult, crate::engine::ExecutionError>
        {
            use crate::stage::PandocIncludes;
            Ok(crate::engine::ExecuteResult {
                markdown: input.to_string(),
                includes: PandocIncludes {
                    header_includes: vec!["<style>h1 { color: red; }</style>".to_string()],
                    include_before: vec!["<div>before</div>".to_string()],
                    include_after: vec!["<div>after</div>".to_string()],
                },
                ..Default::default()
            })
        }

        fn is_available(&self) -> bool {
            true
        }
    }

    /// An engine whose runtime is available only when the project
    /// environment carries `ENV_GATED_VAR=1`, like a shim pinned through
    /// `_environment`.
    struct EnvGatedEngine;

    const ENV_GATED_VAR: &str = "Q2_ENV_GATED_ENGINE_TEST_PIN";

    impl crate::engine::ExecutionEngine for EnvGatedEngine {
        fn name(&self) -> &str {
            "env-gated"
        }

        fn execute(
            &self,
            input: &str,
            _ctx: &crate::engine::ExecutionContext,
        ) -> std::result::Result<crate::engine::ExecuteResult, crate::engine::ExecutionError>
        {
            Ok(crate::engine::ExecuteResult {
                markdown: input.to_string(),
                ..Default::default()
            })
        }

        fn is_available(&self) -> bool {
            false
        }

        fn is_available_for(
            &self,
            _document: &Path,
            _project_dir: Option<&Path>,
            project_env: &[(String, String)],
        ) -> bool {
            project_env
                .iter()
                .any(|(k, v)| k == ENV_GATED_VAR && v == "1")
        }
    }

    /// The availability gate sees the project `_environment` that execution
    /// will pass to the engine's child process.
    #[tokio::test]
    async fn availability_gate_receives_the_project_env() {
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(EnvGatedEngine));
        let content = b"---\nengine: env-gated\n---\n\n# Hello\n";

        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        ctx.project_env
            .insert(ENV_GATED_VAR.to_string(), "1".to_string());
        EngineExecutionStage::new()
            .run(
                PipelineData::DocumentAst(parse_qmd_to_ast(content, "/project/test.qmd")),
                &mut ctx,
            )
            .await
            .expect("engine pinned through the project env passes the gate");

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(EnvGatedEngine));
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        let err = EngineExecutionStage::new()
            .run(
                PipelineData::DocumentAst(parse_qmd_to_ast(content, "/project/test.qmd")),
                &mut ctx,
            )
            .await
            .expect_err("without the project env the runtime is unavailable");
        assert!(
            err.to_string().contains("runtime is not available"),
            "got: {err}"
        );
    }

    /// OPR-7i: an engine whose result carries derived page dependencies as well as an include of
    /// its own that is identical to one of them.
    struct MockDerivedEngine;

    impl crate::engine::ExecutionEngine for MockDerivedEngine {
        fn name(&self) -> &str {
            "mock-derived"
        }

        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            if language == "mock-derived" {
                crate::engine::LanguageClaim::Primary(1)
            } else {
                crate::engine::LanguageClaim::None
            }
        }

        fn execute(
            &self,
            input: &str,
            _ctx: &crate::engine::ExecutionContext,
        ) -> std::result::Result<crate::engine::ExecuteResult, crate::engine::ExecutionError>
        {
            Ok(crate::engine::ExecuteResult {
                markdown: input.to_string(),
                includes: crate::stage::PandocIncludes {
                    header_includes: vec!["<A/>".to_string()],
                    ..Default::default()
                },
                derived_header_includes: vec!["<A/>".to_string(), "<B/>".to_string()],
                ..Default::default()
            })
        }

        fn is_available(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn derived_page_dependencies_reach_the_head_once_and_skip_one_already_there() {
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(MockDerivedEngine));
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        let content = b"---\nengine: mock-derived\n---\n\n```{mock-derived}\nx\n```\n";
        EngineExecutionStage::new()
            .run(
                PipelineData::DocumentAst(parse_qmd_to_ast(content, "/project/test.qmd")),
                &mut ctx,
            )
            .await
            .unwrap();
        // The engine's own include stays as it is; the derived text is added once, skipping the
        // block that is already on the page.
        assert_eq!(ctx.includes.header_includes, vec!["<A/>", "<B/>"]);
    }

    /// An engine that, like knitr under a LaTeX target, reports the `animate` package through
    /// the includes channel (R moves it from `knit_meta` to `in_header`, `execute.R`).
    struct MockLatexIncludeEngine;

    impl crate::engine::ExecutionEngine for MockLatexIncludeEngine {
        fn name(&self) -> &str {
            "mock-latex-include"
        }

        fn claims_language(
            &self,
            lang: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            if lang == "mock-latex-include" {
                crate::engine::LanguageClaim::Primary(1)
            } else {
                crate::engine::LanguageClaim::None
            }
        }

        fn execute(
            &self,
            input: &str,
            _ctx: &crate::engine::ExecutionContext,
        ) -> std::result::Result<crate::engine::ExecuteResult, crate::engine::ExecutionError>
        {
            Ok(crate::engine::ExecuteResult {
                markdown: input.to_string(),
                includes: crate::stage::PandocIncludes {
                    header_includes: vec!["\\usepackage{animate}".to_string()],
                    ..Default::default()
                },
                ..Default::default()
            })
        }

        fn is_available(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn a_latex_package_from_the_engine_lands_in_the_header_includes() {
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(MockLatexIncludeEngine));
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        let content = b"---\nengine: mock-latex-include\n---\n\n```{mock-latex-include}\nx\n```\n";
        EngineExecutionStage::new()
            .run(
                PipelineData::DocumentAst(parse_qmd_to_ast(content, "/project/test.qmd")),
                &mut ctx,
            )
            .await
            .unwrap();
        assert_eq!(ctx.includes.header_includes, vec!["\\usepackage{animate}"]);
    }

    #[test]
    fn derived_page_dependencies_stay_out_of_the_trace_capture() {
        let result = crate::engine::ExecuteResult {
            derived_header_includes: vec!["<B/>".to_string()],
            ..Default::default()
        };
        let v = serde_json::to_value(&result).unwrap();
        assert!(v.get("derived_header_includes").is_none(), "{v}");
        assert!(!v.to_string().contains("<B/>"), "{v}");
    }

    /// Mock engine that appends a fresh paragraph to the input — lets us
    /// verify that blocks added by the engine get the intermediate FileId
    /// while original blocks keep their `.qmd` FileId.
    ///
    /// Declares `claims_language` Primary(1) for "mock-appending" so the
    /// resolver includes it in the sequence when a `{mock-appending}` cell
    /// is present (resolution-driven execution, Task 9).
    struct MockAppendingEngine;

    impl crate::engine::ExecutionEngine for MockAppendingEngine {
        fn name(&self) -> &str {
            "mock-appending"
        }

        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            if language == "mock-appending" {
                crate::engine::LanguageClaim::Primary(1)
            } else {
                crate::engine::LanguageClaim::None
            }
        }

        fn execute(
            &self,
            input: &str,
            _ctx: &crate::engine::ExecutionContext,
        ) -> std::result::Result<crate::engine::ExecuteResult, crate::engine::ExecutionError>
        {
            let appended = format!("{}\n\nEngine appended this line.\n", input);
            Ok(crate::engine::ExecuteResult {
                markdown: appended,
                ..Default::default()
            })
        }

        fn is_available(&self) -> bool {
            true
        }
    }

    /// Walk every `SourceInfo::Original` reachable from the AST's blocks
    /// and collect the FileIds used. Test helper.
    fn collect_file_ids(
        pandoc: &quarto_pandoc_types::pandoc::Pandoc,
    ) -> std::collections::HashSet<quarto_source_map::FileId> {
        use quarto_pandoc_types::{Block, Inline};
        use quarto_source_map::FileId;

        fn walk_inline(i: &Inline, out: &mut std::collections::HashSet<FileId>) {
            match i {
                Inline::Str(x) => x.source_info.collect_file_ids(out),
                Inline::Emph(x) => {
                    for c in &x.content {
                        walk_inline(c, out);
                    }
                    x.source_info.collect_file_ids(out);
                }
                Inline::Strong(x) => {
                    for c in &x.content {
                        walk_inline(c, out);
                    }
                    x.source_info.collect_file_ids(out);
                }
                Inline::Space(x) => x.source_info.collect_file_ids(out),
                Inline::SoftBreak(x) => x.source_info.collect_file_ids(out),
                _ => {
                    // Other variants not needed for this test. Add as needed.
                }
            }
        }
        fn walk_block(b: &Block, out: &mut std::collections::HashSet<FileId>) {
            match b {
                Block::Paragraph(p) => {
                    for i in &p.content {
                        walk_inline(i, out);
                    }
                    p.source_info.collect_file_ids(out);
                }
                Block::Header(h) => {
                    for i in &h.content {
                        walk_inline(i, out);
                    }
                    h.source_info.collect_file_ids(out);
                }
                Block::Div(d) => {
                    for b in &d.content {
                        walk_block(b, out);
                    }
                    d.source_info.collect_file_ids(out);
                }
                _ => {
                    // Other block types not needed for this test.
                }
            }
        }

        let mut ids = std::collections::HashSet::new();
        for b in &pandoc.blocks {
            walk_block(b, &mut ids);
        }
        ids
    }

    /// After engine execution appends new content, kept blocks must keep
    /// the original `.qmd` FileId while appended blocks get the
    /// intermediate `.rmarkdown` FileId. Regression test for bd-b0f2
    /// Phase 2.
    #[tokio::test]
    async fn test_engine_execution_remaps_new_blocks_to_intermediate() {
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(MockAppendingEngine));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        // A {mock-appending} cell is required so resolution-driven execution
        // (Task 9) includes the engine in the sequence.
        let content = b"---\nengine: mock-appending\n---\n\n# Hello\n\nOriginal paragraph.\n\n```{mock-appending}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().expect("Should be DocumentAst");

        // Filenames are the two-slot merged context (per-engine label).
        assert_eq!(
            result.ast_context.filenames,
            vec![
                "/project/test.qmd".to_string(),
                "/project/test.mock-appending.rmarkdown".to_string(),
            ]
        );

        // Both FileId(0) (.qmd, kept blocks) and FileId(1) (.rmarkdown,
        // appended block) should appear in the reconciled AST.
        let ids = collect_file_ids(&result.ast);
        assert!(
            ids.contains(&quarto_source_map::FileId(0)),
            "expected FileId(0) for kept blocks, got {:?}",
            ids
        );
        assert!(
            ids.contains(&quarto_source_map::FileId(1)),
            "expected FileId(1) for appended block, got {:?}",
            ids
        );
        // No stray FileIds.
        for id in &ids {
            assert!(
                id.0 < 2,
                "unexpected FileId {:?} in reconciled AST (merged context has 2 slots)",
                id
            );
        }
    }

    // ──────────────────────────────────────────────────────────────
    // bd-5yff4 Phase 1: sequential multi-engine execution
    // ──────────────────────────────────────────────────────────────

    /// Two engines run in declared order, and the first engine's output
    /// feeds the second: `fixture-a` fills its cell with a `{fixture-b}`
    /// cell, which `fixture-b` (next in the sequence) then fills. The
    /// final AST must contain only the second engine's output, with both
    /// engines' source cells consumed.
    #[tokio::test]
    async fn test_two_engines_run_in_sequence_with_handoff() {
        use crate::engine::FixtureEngine;

        let mut registry = EngineRegistry::new();
        // Under resolution-driven execution (Task 9), the engine sequence is
        // determined from the ORIGINAL AST — so both {fixture-a} and {fixture-b}
        // cells must be present from the start for both engines to run.
        // fixture-a processes its own cell; fixture-b processes the pre-existing
        // {fixture-b} cell (not a handoff generated by fixture-a at runtime).
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-a",
            vec!["from A".to_string()],
        )));
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-b",
            vec!["Final output from B.".to_string()],
        )));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        let content = b"---\nengine: [fixture-a, fixture-b]\n---\n\n```{fixture-a}\nseed\n```\n\n```{fixture-b}\nseed-b\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().expect("DocumentAst");

        let qmd = serialize_ast_to_qmd(&result.ast).unwrap().0;
        assert!(
            qmd.contains("Final output from B."),
            "second engine's output should be present; got:\n{qmd}"
        );
        assert!(
            !qmd.contains("{fixture-a}"),
            "fixture-a cell should be consumed; got:\n{qmd}"
        );
        assert!(
            !qmd.contains("{fixture-b}"),
            "fixture-b cell should be consumed; got:\n{qmd}"
        );
    }

    /// T22 (hunk H8): mask must be applied **inside** the per-engine loop,
    /// once per iteration, not once before the loop starts. `fixture-a`'s
    /// spliced-in result introduces a *brand-new* display block (a
    /// `markdown`-classed block containing a nested `{r}` opener) that did
    /// not exist in the original AST handed to the stage — only a
    /// per-iteration mask (re-run against the reconciled `ast` before each
    /// `serialize_ast_to_qmd` call) catches it before `fixture-b` runs.
    /// Hoisting the mask out of the loop (reverting H8) would mask once
    /// against the *original* AST, before fixture-a's block exists, leaving
    /// fixture-b's input unmasked — this test goes RED under that revert.
    /// It is RED today too: nothing masks anything yet, so fixture-b
    /// receives the raw `{r}` opener unchanged.
    ///
    /// `FixtureEngine` is extended with a test-only `received_inputs()`
    /// handle (see `engine/fixture.rs`) so this test can inspect what the
    /// second engine actually received — `ExecuteResult` alone only carries
    /// what an engine *produced*, not what it was *given*.
    #[tokio::test]
    async fn test_second_engine_in_sequence_receives_masked_nested_fence() {
        use crate::engine::FixtureEngine;

        let fixture_a = FixtureEngine::with_results(
            "fixture-a",
            vec!["````markdown\n```{r}\n1 + 1\n```\n````".to_string()],
        );
        let fixture_b =
            FixtureEngine::with_results("fixture-b", vec!["Final output from B.".to_string()]);
        let received_by_b = fixture_b.received_inputs();

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(fixture_a));
        registry.register(Arc::new(fixture_b));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        let content = b"---\nengine: [fixture-a, fixture-b]\n---\n\n```{fixture-a}\nseed\n```\n\n```{fixture-b}\nseed-b\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let _output = stage.run(input, &mut ctx).await.unwrap();

        let received = received_by_b
            .lock()
            .expect("received_inputs mutex poisoned");
        assert_eq!(
            received.len(),
            1,
            "fixture-b should run exactly once; got {received:?}"
        );
        let second_input = &received[0];

        assert!(
            second_input.contains("q2-nested-executable"),
            "the display block fixture-a introduced must be masked before \
             fixture-b runs — mask must be reapplied every loop iteration, \
             not hoisted out of it; fixture-b received:\n{second_input}"
        );
        assert!(
            !second_input.contains("```{r}"),
            "the raw `{{r}}` opener must not survive unmasked into \
             fixture-b's input; fixture-b received:\n{second_input}"
        );
    }

    /// EXR-2 decision 11: a span in a front-matter value whose provenance is
    /// not the document's own (here a value stamped with another file's id,
    /// standing in for `_quarto.yml`) reaches the engine masked, and is
    /// restored in the output; the document's own span is not masked.
    #[tokio::test]
    async fn exr2_p2_engine_input_masks_only_foreign_front_matter_spans() {
        use crate::engine::FixtureEngine;

        let fixture = FixtureEngine::with_results("fixture-a", vec!["done".to_string()]);
        let received = fixture.received_inputs();
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(fixture));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        let content = b"---\nengine: fixture-a\ntitle: \"own `{python} 1`\"\nsubtitle: \"proj `{python} 2`\"\n---\n\n```{fixture-a}\nseed\n```\n";
        let mut doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");
        doc_ast
            .ast
            .meta
            .get_mut("subtitle")
            .expect("subtitle")
            .source_info =
            quarto_source_map::SourceInfo::original(quarto_source_map::FileId(777), 0, 1);

        stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();

        let received = received.lock().unwrap();
        let input = &received[0];
        assert!(
            input.contains("own `{python} 1`"),
            "own span must stay unmasked:\n{input}"
        );
        assert!(
            input.contains("proj `q2-nested-executable {python} 2`"),
            "foreign span must be masked:\n{input}"
        );
    }

    /// EXR-2 Phase 4: the stage scans once, before any engine runs, and gives
    /// every engine the same shared list. The second engine's located list
    /// keeps the document-wide cell index (the first engine's fence is gone
    /// from its text; nothing is renumbered), and a unit's offsets are valid
    /// in the text it received.
    #[tokio::test]
    async fn exr2_p4_stage_scans_once_and_second_engine_keeps_document_wide_indices() {
        use crate::engine::FixtureEngine;
        use crate::engine::units::{Unit, line_at};

        let a = FixtureEngine::with_results("fixture-a", vec!["A OUTPUT".to_string()]);
        let b = FixtureEngine::with_results("fixture-b", vec!["B OUTPUT".to_string()]);
        let (a_units, b_units, b_inputs) =
            (a.received_units(), b.received_units(), b.received_inputs());
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(a));
        registry.register(Arc::new(b));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        let content = b"---\nengine: [fixture-a, fixture-b]\n---\n\nSpan `{python} 1` here.\n\n```{fixture-a}\nseed\n```\n\nMiddle.\n\n```{fixture-b}\nseed-b\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");
        stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();

        let a_calls = a_units.lock().unwrap();
        let b_calls = b_units.lock().unwrap();
        let b_input = b_inputs.lock().unwrap()[0].clone();
        assert_eq!((a_calls.len(), b_calls.len()), (1, 1));

        // One scan, shared: both engines were handed the identical list, and
        // it is the document-wide scan of the first engine's text.
        assert_eq!(a_calls[0].0, b_calls[0].0, "same shared list");
        let cell_indices = |units: &[Unit]| -> Vec<(String, usize)> {
            units
                .iter()
                .filter_map(|u| match u {
                    Unit::Cell(c) => Some((c.lang.clone(), c.index)),
                    Unit::Inline(_) => None,
                })
                .collect()
        };
        assert_eq!(
            cell_indices(&a_calls[0].0),
            [("fixture-a".to_string(), 0), ("fixture-b".to_string(), 1)]
        );

        // The second engine's located list: a's cell is gone, b keeps index 1,
        // and the span keeps span_index 0.
        assert_eq!(
            cell_indices(&b_calls[0].1),
            [("fixture-b".to_string(), 1)],
            "b's list in the text it received: {:?}",
            b_calls[0].1
        );
        let b_cell = b_calls[0]
            .1
            .iter()
            .find_map(|u| match u {
                Unit::Cell(c) => Some(c),
                Unit::Inline(_) => None,
            })
            .unwrap();
        assert_eq!(
            &b_input[b_cell.start..b_cell.start + 3],
            "```",
            "offsets are valid in the text b received:\n{b_input}"
        );
        assert_eq!(
            b_input.lines().nth(line_at(&b_input, b_cell.start) - 1),
            Some("```{fixture-b}")
        );
        assert!(
            b_calls[0]
                .1
                .iter()
                .any(|u| matches!(u, Unit::Inline(i) if i.span_index == 0 && i.lang == "python"))
        );
    }

    /// FileId coherence across a two-engine sequence: kept original blocks
    /// keep `FileId(0)` (the `.qmd`), blocks produced by the first engine
    /// get `FileId(1)` (its intermediate), and blocks produced by the
    /// second get `FileId(2)` (its intermediate). No stray FileIds.
    #[tokio::test]
    async fn test_two_engines_assign_distinct_file_ids() {
        use crate::engine::FixtureEngine;

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-a",
            vec!["Para from A.".to_string()],
        )));
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-b",
            vec!["Para from B.".to_string()],
        )));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        // One kept prose block + one cell per engine (both present from
        // the start; fixture-a leaves fixture-b's cell untouched).
        let content = b"---\nengine: [fixture-a, fixture-b]\n---\n\nOriginal prose.\n\n```{fixture-a}\na\n```\n\n```{fixture-b}\nb\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().expect("DocumentAst");

        // Three slots: .qmd, fixture-a intermediate, fixture-b intermediate.
        assert_eq!(
            result.ast_context.filenames,
            vec![
                "/project/test.qmd".to_string(),
                "/project/test.fixture-a.rmarkdown".to_string(),
                "/project/test.fixture-b.rmarkdown".to_string(),
            ],
            "expected three file slots (original + one per engine)"
        );

        let ids = collect_file_ids(&result.ast);
        assert!(
            ids.contains(&quarto_source_map::FileId(0)),
            "FileId(0): {ids:?}"
        );
        assert!(
            ids.contains(&quarto_source_map::FileId(1)),
            "FileId(1): {ids:?}"
        );
        assert!(
            ids.contains(&quarto_source_map::FileId(2)),
            "FileId(2): {ids:?}"
        );
        for id in &ids {
            assert!(id.0 < 3, "unexpected FileId {id:?} (3 slots): {ids:?}");
        }
    }

    /// A duplicate engine in the sequence is de-duplicated (run once) and
    /// produces a "Duplicate engine" diagnostic.
    #[tokio::test]
    async fn test_duplicate_engine_dedups_and_warns() {
        use crate::engine::FixtureEngine;

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-a",
            vec!["spliced once".to_string()],
        )));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        // engine declared twice; one fixture-a cell. If dedup failed,
        // fixture-a would run twice and the second run's count check
        // (0 cells vs 1 result) would error.
        let content = b"---\nengine: [fixture-a, fixture-a]\n---\n\n```{fixture-a}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().expect("DocumentAst");

        let qmd = serialize_ast_to_qmd(&result.ast).unwrap().0;
        assert!(qmd.contains("spliced once"), "got:\n{qmd}");
        // Only one intermediate slot — the engine ran exactly once.
        // With resolution-driven execution (Task 9), dedup is silent: the
        // duplicate engine name is collapsed in `candidate_engines`, so no
        // "Duplicate engine" diagnostic is emitted. The observable behavior
        // (one run, one intermediate slot) is the same as before.
        assert_eq!(result.ast_context.filenames.len(), 2);
    }

    /// A markdown engine anywhere in the sequence is skipped (no-op),
    /// while the other engines still run.
    #[tokio::test]
    async fn test_markdown_in_sequence_is_skipped() {
        use crate::engine::FixtureEngine;

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-a",
            vec!["from A".to_string()],
        )));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        let content = b"---\nengine: [markdown, fixture-a]\n---\n\n```{fixture-a}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().expect("DocumentAst");

        let qmd = serialize_ast_to_qmd(&result.ast).unwrap().0;
        assert!(qmd.contains("from A"), "got:\n{qmd}");
        // Only fixture-a added a slot; markdown was skipped.
        assert_eq!(
            result.ast_context.filenames,
            vec![
                "/project/test.qmd".to_string(),
                "/project/test.fixture-a.rmarkdown".to_string(),
            ]
        );
    }

    /// bd-5yff4 Phase 3: a multi-engine run records one `EngineCapture`
    /// per engine (in order) AND one `engine:<name>` AST snapshot per
    /// engine in the trace pipeline. Round-trips through a real gzipped
    /// trace on disk.
    #[tokio::test]
    async fn test_multi_engine_trace_records_per_engine_snapshots_and_captures() {
        use crate::engine::FixtureEngine;
        use crate::stage::JsonTraceObserver;
        use quarto_trace::RenderInfo;

        let dir = std::env::temp_dir().join(format!(
            "quarto-trace-multi-engine-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let trace_path = dir.join("latest.json.gz");

        let observer = Arc::new(JsonTraceObserver::new(
            trace_path.clone(),
            RenderInfo {
                input_path: Some("/project/test.qmd".into()),
                format_target: Some("html".into()),
                ..Default::default()
            },
        ));

        let mut registry = EngineRegistry::new();
        // Under resolution-driven execution (Task 9), both cells must be present
        // in the original AST so both engines appear in the sequence.
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-a",
            vec!["from A".to_string()],
        )));
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-b",
            vec!["Final B".to_string()],
        )));
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        ctx.observer = observer.clone();

        let content =
            b"---\nengine: [fixture-a, fixture-b]\n---\n\n```{fixture-a}\nseed\n```\n\n```{fixture-b}\nseed-b\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");
        stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();

        observer.write_trace().unwrap();
        let read_back = quarto_trace::read::read_trace(&trace_path).unwrap();

        // One capture per engine, in execution order.
        assert_eq!(
            read_back
                .engine_captures
                .iter()
                .map(|c| c.engine_name.as_str())
                .collect::<Vec<_>>(),
            vec!["fixture-a", "fixture-b"]
        );

        // One AST snapshot per engine, in order.
        let engine_entries: Vec<_> = read_back
            .pipeline
            .iter()
            .filter(|e| e.stage.starts_with("engine:"))
            .map(|e| e.stage.as_str())
            .collect();
        assert_eq!(engine_entries, vec!["engine:fixture-a", "engine:fixture-b"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// bd-5yff4 Phase 3: record the captures from a two-engine run, then
    /// replay them via `with_replay_many` against the same document. The
    /// replay must be byte-clean — engine N+1's input is engine N's
    /// reconciled-then-reserialized output, so this is the determinism
    /// invariant the sequence relies on — and produce identical output.
    #[tokio::test]
    async fn test_multi_engine_record_then_replay_is_byte_clean() {
        use crate::engine::{EngineRegistry, FixtureEngine, ReplayEngine};
        use crate::stage::JsonTraceObserver;
        use quarto_trace::RenderInfo;

        // Under resolution-driven execution (Task 9), both cells must be present
        // in the original AST so both engines appear in the sequence.
        let content = b"---\nengine: [fixture-a, fixture-b]\n---\n\n```{fixture-a}\nseed\n```\n\n```{fixture-b}\nseed-b\n```\n";

        // --- Record pass: real fixture engines + trace observer. ---
        let dir = std::env::temp_dir().join(format!(
            "quarto-replay-multi-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let trace_path = dir.join("latest.json.gz");
        let observer = Arc::new(JsonTraceObserver::new(
            trace_path.clone(),
            RenderInfo::default(),
        ));

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-a",
            vec!["from A".to_string()],
        )));
        registry.register(Arc::new(FixtureEngine::with_results(
            "fixture-b",
            vec!["Final B".to_string()],
        )));
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        ctx.observer = observer.clone();

        let output_recorded = stage
            .run(
                PipelineData::DocumentAst(parse_qmd_to_ast(content, "/project/test.qmd")),
                &mut ctx,
            )
            .await
            .unwrap()
            .into_document_ast()
            .unwrap();
        let recorded_qmd = serialize_ast_to_qmd(&output_recorded.ast).unwrap().0;

        observer.write_trace().unwrap();
        let captures = quarto_trace::read::read_trace(&trace_path)
            .unwrap()
            .engine_captures;
        assert_eq!(captures.len(), 2);

        // --- Replay pass: substitute a ReplayEngine per recorded engine. ---
        let mut replay_registry = EngineRegistry::new();
        for capture in captures {
            replay_registry.register(Arc::new(ReplayEngine::new(capture)));
        }
        let replay_stage = EngineExecutionStage::new();
        let mut replay_ctx = make_test_context();
        replay_ctx.registry = Arc::new(replay_registry);

        let output_replayed = replay_stage
            .run(
                PipelineData::DocumentAst(parse_qmd_to_ast(content, "/project/test.qmd")),
                &mut replay_ctx,
            )
            .await
            .expect("replay of a recorded two-engine sequence must succeed byte-clean")
            .into_document_ast()
            .unwrap();
        let replayed_qmd = serialize_ast_to_qmd(&output_replayed.ast).unwrap().0;

        assert_eq!(
            replayed_qmd, recorded_qmd,
            "replay output must match the recorded run exactly"
        );
        assert!(replayed_qmd.contains("Final B"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// After engine execution, the merged `ASTContext` must carry BOTH the
    /// original `.qmd` filename and the intermediate `<stem>.rmarkdown`
    /// filename the engine saw. Regression test for bd-b0f2 Phase 2.
    #[tokio::test]
    async fn test_engine_execution_merges_original_and_intermediate_filenames() {
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(MockIncludesEngine));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        // Force engine: mock-includes via metadata. A {mock-includes} cell is
        // required so resolution-driven execution (Task 9) includes the engine
        // in the sequence (MockIncludesEngine claims Primary(1) for its name).
        let content =
            b"---\ntitle: Test\nengine: mock-includes\n---\n\n# Hello\n\nWorld\n\n```{mock-includes}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage.run(input, &mut ctx).await.unwrap();
        let result = output.into_document_ast().expect("Should be DocumentAst");

        let filenames = &result.ast_context.filenames;
        assert_eq!(
            filenames.len(),
            2,
            "expected exactly two filenames (original + intermediate), got: {:?}",
            filenames
        );
        assert_eq!(filenames[0], "/project/test.qmd");
        assert_eq!(filenames[1], "/project/test.mock-includes.rmarkdown");
    }

    #[tokio::test]
    async fn test_engine_execution_preserves_includes() {
        // Build a custom registry with our mock engine
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(MockIncludesEngine));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        // Force engine: mock-includes via metadata. A {mock-includes} cell is
        // required so resolution-driven execution (Task 9) includes the engine
        // in the sequence (MockIncludesEngine claims Primary(1) for its name).
        let content = b"---\ntitle: Test\nengine: mock-includes\n---\n\n# Hello\n\nWorld\n\n```{mock-includes}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        let _output = stage.run(input, &mut ctx).await.unwrap();

        // Verify includes were preserved onto StageContext
        assert_eq!(ctx.includes.header_includes.len(), 1);
        assert_eq!(
            ctx.includes.header_includes[0],
            "<style>h1 { color: red; }</style>"
        );
        assert_eq!(ctx.includes.include_before.len(), 1);
        assert_eq!(ctx.includes.include_before[0], "<div>before</div>");
        assert_eq!(ctx.includes.include_after.len(), 1);
        assert_eq!(ctx.includes.include_after[0], "<div>after</div>");
    }

    // === execute dir (GH #1202) ===

    fn project_meta(execute_dir: &str) -> quarto_pandoc_types::ConfigValue {
        use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
        let si = quarto_source_map::SourceInfo::generated(quarto_source_map::By::unknown());
        let entry = |key: &str, value: ConfigValue| ConfigMapEntry {
            key: key.to_string(),
            key_source: si.clone(),
            value,
        };
        ConfigValue::new_map(
            vec![entry(
                "project",
                ConfigValue::new_map(
                    vec![entry(
                        "execute-dir",
                        ConfigValue::new_string(execute_dir, si.clone()),
                    )],
                    si.clone(),
                ),
            )],
            si,
        )
    }

    #[test]
    fn execute_dir_defaults_to_the_documents_directory() {
        let project = PathBuf::from("/proj");
        let doc = project.join("sub").join("page.qmd");
        assert_eq!(
            resolve_execute_dir(&doc, &project, false, None),
            project.join("sub")
        );
        assert_eq!(
            resolve_execute_dir(&doc, &project, false, Some(&project_meta("file"))),
            project.join("sub")
        );
    }

    #[test]
    fn execute_dir_project_runs_from_the_project_root() {
        let project = PathBuf::from("/proj");
        let doc = project.join("sub").join("page.qmd");
        assert_eq!(
            resolve_execute_dir(&doc, &project, false, Some(&project_meta("project"))),
            project
        );
    }

    #[test]
    fn execute_dir_project_is_ignored_outside_a_project() {
        let dir = PathBuf::from("/single");
        let doc = dir.join("doc.qmd");
        assert_eq!(
            resolve_execute_dir(&doc, &dir, true, Some(&project_meta("project"))),
            dir
        );
    }

    // === Phase 0C: SourceInfo in ExecutionContext tests ===

    #[test]
    fn test_execution_context_has_source_info() {
        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "html",
        );
        // ExecutionContext::new stamps the "no source location known
        // yet" sentinel; `with_source_info` overwrites it with the
        // real qmd serialization range before any consumer reads it.
        assert_eq!(
            ctx.source_info,
            quarto_source_map::SourceInfo::generated(quarto_source_map::By::unknown()),
        );
    }

    #[test]
    fn test_execution_context_with_source_info() {
        let si = quarto_source_map::SourceInfo::original(quarto_source_map::FileId(0), 0, 100);
        let mut sc = quarto_source_map::SourceContext::new();
        sc.add_file("test.qmd".to_string(), Some("content".to_string()));
        let sc = std::sync::Arc::new(sc);

        let ctx = ExecutionContext::new(
            PathBuf::from("/tmp"),
            PathBuf::from("/project"),
            PathBuf::from("/project/doc.qmd"),
            "html",
        )
        .with_source_info(si.clone(), sc.clone());

        assert_eq!(ctx.source_info, si);
        assert!(
            ctx.source_context
                .get_file(quarto_source_map::FileId(0))
                .is_some()
        );
    }

    #[test]
    fn test_serialize_ast_to_qmd_produces_source_info() {
        let content = b"# Title\n\nSome body text\n\n```python\nprint('hello')\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "test.qmd");

        let (qmd, source_info) = serialize_ast_to_qmd(&doc_ast.ast).unwrap();

        // SourceInfo should be Concat
        let pieces = match &source_info {
            quarto_source_map::SourceInfo::Concat { pieces } => pieces,
            other => panic!("Expected Concat, got {:?}", other),
        };

        // Piece lengths should sum to qmd length
        let total: usize = pieces.iter().map(|p| p.length).sum();
        assert_eq!(total, qmd.len());

        // Should have pieces for the blocks
        assert!(
            pieces.len() >= 2,
            "Expected at least 2 pieces (heading + body)"
        );
    }

    #[test]
    fn test_source_info_map_offset_single_file() {
        let input = b"# Title\n\nBody text here\n";
        let doc_ast = parse_qmd_to_ast(input, "test.qmd");

        let (qmd, source_info) = serialize_ast_to_qmd(&doc_ast.ast).unwrap();

        // Build a SourceContext from the doc_ast's ast_context
        let source_context = &doc_ast.ast_context.source_context;

        // Find "Body" in the serialized output
        let body_pos = qmd.find("Body").expect("should find Body in output");
        let mapped = source_info.map_offset(body_pos, source_context);
        assert!(
            mapped.is_some(),
            "map_offset should resolve for a body text offset"
        );
        let mapped = mapped.unwrap();
        assert_eq!(
            mapped.file_id,
            quarto_source_map::FileId(0),
            "Should map to the main file"
        );
    }

    #[test]
    fn test_source_info_map_offset_start_and_end() {
        let input = b"# Title\n\nBody";
        let doc_ast = parse_qmd_to_ast(input, "test.qmd");

        let (qmd, source_info) = serialize_ast_to_qmd(&doc_ast.ast).unwrap();
        let source_context = &doc_ast.ast_context.source_context;

        // Start of output
        let mapped_start = source_info.map_offset(0, source_context);
        assert!(mapped_start.is_some(), "Start of output should resolve");

        // End of output (last valid byte)
        if !qmd.is_empty() {
            let mapped_end = source_info.map_offset(qmd.len() - 1, source_context);
            assert!(mapped_end.is_some(), "End of output should resolve");
        }
    }

    /// bd-45yw: replay engine integration through `EngineExecutionStage`.
    ///
    /// Builds a registry with `ReplayEngine` substituted under
    /// `mock-replay-engine`, runs the stage against a `DocumentAst`
    /// whose declared engine matches the replay engine's name, and
    /// asserts:
    ///
    /// 1. The stage flows the recorded `supporting_files` into
    ///    `ctx.resource_report` tagged `ResourceOrigin::Engine` —
    ///    closes the bd-o8pr Phase 2 engine-channel test gap.
    /// 2. The recorded `includes` reach `ctx.includes`.
    /// 3. The replayed markdown reaches the downstream AST.
    #[tokio::test]
    async fn test_replay_engine_drives_resource_report_through_stage() {
        use crate::engine::{EngineRegistry, ReplayEngine};
        use crate::project_resources::ResourceOrigin;
        use quarto_trace::EngineCapture;

        // Document declares the replay engine's name verbatim. The
        // stage will serialize this AST to QMD and hand it to the
        // engine, so we record the serialized form as input_qmd.
        // A {mock-replay-engine} cell is required so resolution-driven
        // execution (Task 9) includes the engine in the sequence.
        let content =
            b"---\nengine: mock-replay-engine\n---\n\n# Hello\n\nWorld\n\n```{mock-replay-engine}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");
        let (serialized_qmd, _) = serialize_ast_to_qmd(&doc_ast.ast).unwrap();

        let capture = EngineCapture {
            engine_name: "mock-replay-engine".into(),
            input_qmd: serialized_qmd,
            result: serde_json::json!({
                "markdown": "# Hello\n\nReplayed body.\n",
                "supporting_files": ["fig1.png", "data/table.csv"],
                "filters": [],
                "includes": {
                    "header_includes": ["<style>.replay{}</style>"],
                    "include_before": [],
                    "include_after": [],
                },
                "needs_postprocess": false,
            }),
            record: None,
            files: Vec::new(),
        };

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(ReplayEngine::new(capture)));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        let input = PipelineData::DocumentAst(doc_ast);
        let _output = stage.run(input, &mut ctx).await.unwrap();

        // 1. Resource report received the recorded supporting files,
        //    tagged Engine with the replay engine's surfaced name.
        assert_eq!(
            ctx.resource_report.entries.len(),
            2,
            "expected two engine-tagged resource entries, got {:?}",
            ctx.resource_report.entries
        );
        for entry in &ctx.resource_report.entries {
            match &entry.origin {
                ResourceOrigin::Engine { engine, source } => {
                    assert_eq!(engine, "mock-replay-engine");
                    assert_eq!(source, &PathBuf::from("/project/test.qmd"));
                }
                other => panic!("expected ResourceOrigin::Engine, got {:?}", other),
            }
        }
        let raw_paths: Vec<_> = ctx
            .resource_report
            .entries
            .iter()
            .map(|e| e.raw_path.clone())
            .collect();
        assert!(raw_paths.contains(&PathBuf::from("fig1.png")));
        assert!(raw_paths.contains(&PathBuf::from("data/table.csv")));

        // 2. Recorded includes reached ctx.includes.
        assert_eq!(
            ctx.includes.header_includes,
            vec!["<style>.replay{}</style>"]
        );
        assert!(ctx.includes.include_before.is_empty());
        assert!(ctx.includes.include_after.is_empty());
    }

    /// bd-45yw: after a successful engine run,
    /// `EngineExecutionStage` must emit an `on_auxiliary_data` event
    /// with kind `"EngineCapture"` carrying the recorded engine name,
    /// the verbatim QMD input, and the `ExecuteResult` JSON. This is
    /// the recording side of the replay loop — without this event,
    /// `JsonTraceObserver` has nothing to put on
    /// `TraceDocument.engine_capture`.
    #[tokio::test]
    async fn test_engine_execution_emits_capture_aux_event() {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CapturingObserver {
            aux_calls: AtomicUsize,
            captures: Mutex<Vec<(String, String, serde_json::Value)>>,
        }

        impl crate::stage::PipelineObserver for CapturingObserver {
            fn on_auxiliary_data(
                &self,
                stage: &str,
                _index: usize,
                kind: &str,
                data: &serde_json::Value,
            ) {
                if kind == ENGINE_CAPTURE_KIND {
                    self.aux_calls.fetch_add(1, Ordering::SeqCst);
                    self.captures.lock().unwrap().push((
                        stage.to_string(),
                        kind.to_string(),
                        data.clone(),
                    ));
                }
            }
        }

        let observer = Arc::new(CapturingObserver {
            aux_calls: AtomicUsize::new(0),
            captures: Mutex::new(Vec::new()),
        });

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(MockIncludesEngine));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        ctx.observer = observer.clone();

        // A {mock-includes} cell is required so resolution-driven execution
        // (Task 9) includes the engine in the sequence and the capture is emitted.
        let content =
            b"---\nengine: mock-includes\n---\n\n# Hello\n\nWorld\n\n```{mock-includes}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        stage.run(input, &mut ctx).await.unwrap();

        assert_eq!(
            observer.aux_calls.load(Ordering::SeqCst),
            1,
            "expected exactly one EngineCapture aux event"
        );
        let captures = observer.captures.lock().unwrap();
        let (stage_name, kind, data) = &captures[0];
        assert_eq!(stage_name, "engine-execution");
        assert_eq!(kind, ENGINE_CAPTURE_KIND);

        // The capture must carry the recorded engine name and a
        // non-empty input QMD that was actually handed to execute().
        assert_eq!(data["engine_name"], "mock-includes");
        let recorded_input = data["input_qmd"]
            .as_str()
            .expect("input_qmd must be a string");
        assert!(
            !recorded_input.is_empty(),
            "input_qmd should be the serialized QMD passed to execute()"
        );

        // The result JSON must round-trip back into ExecuteResult and
        // preserve the recorded includes — important because the
        // stage drains those into ctx.includes during the rest of the
        // run, but the *capture* must reflect the pre-drain state.
        let result_json = &data["result"];
        let parsed: crate::engine::ExecuteResult =
            serde_json::from_value(result_json.clone()).expect("result must round-trip");
        assert_eq!(
            parsed.includes.header_includes,
            vec!["<style>h1 { color: red; }</style>".to_string()]
        );
        assert_eq!(
            parsed.includes.include_before,
            vec!["<div>before</div>".to_string()]
        );
    }

    /// bd-45yw end-to-end: drive `EngineExecutionStage` through a
    /// real `JsonTraceObserver`, write the trace to disk, read it
    /// back via `quarto_trace::read::read_trace`, and verify
    /// `engine_capture` is populated and replay-usable.
    ///
    /// Closes the producer↔observer wiring loop: this is what
    /// `q2 render` with `trace: true` will produce.
    #[tokio::test]
    async fn test_engine_execution_records_trace_round_trip_to_disk() {
        use crate::stage::JsonTraceObserver;
        use quarto_trace::RenderInfo;

        let dir = std::env::temp_dir().join("quarto-trace-engine-capture-e2e");
        let _ = std::fs::remove_dir_all(&dir);
        let trace_path = dir.join("trace.json");

        let observer = Arc::new(JsonTraceObserver::new(
            trace_path.clone(),
            RenderInfo {
                input_path: Some("/project/test.qmd".into()),
                format_target: Some("html".into()),
                ..Default::default()
            },
        ));

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(MockIncludesEngine));
        let stage = EngineExecutionStage::new();

        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        ctx.observer = observer.clone();

        // A {mock-includes} cell is required so resolution-driven execution
        // (Task 9) includes the engine in the sequence and the capture is emitted.
        let content =
            b"---\nengine: mock-includes\n---\n\n# Hello\n\nWorld\n\n```{mock-includes}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        let input = PipelineData::DocumentAst(doc_ast);
        stage.run(input, &mut ctx).await.unwrap();

        // Persist the trace and read it back through the public reader.
        observer.write_trace().unwrap();
        let read_back = quarto_trace::read::read_trace(&trace_path).unwrap();

        assert_eq!(
            read_back.engine_captures.len(),
            1,
            "exactly one engine capture must be recorded"
        );
        let capture = &read_back.engine_captures[0];
        assert_eq!(capture.engine_name, "mock-includes");
        assert!(
            !capture.input_qmd.is_empty(),
            "input_qmd must hold the QMD that was handed to execute()"
        );
        let parsed: crate::engine::ExecuteResult = serde_json::from_value(capture.result.clone())
            .expect("result must round-trip back to ExecuteResult");
        assert_eq!(
            parsed.includes.header_includes,
            vec!["<style>h1 { color: red; }</style>".to_string()]
        );
        assert_eq!(
            parsed.includes.include_before,
            vec!["<div>before</div>".to_string()]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// bd-5qnj Phase 3 (unified artifact): a single `latest.json.gz`
    /// must carry both bd-5qnj's deduped AST snapshots and bd-45yw's
    /// replay capture. After merging the two branches, this is the
    /// load-bearing assertion: one trace file plays both roles.
    ///
    /// We exercise the same `EngineExecutionStage` recording loop as
    /// bd-45yw's `test_engine_execution_records_trace_round_trip_to_disk`,
    /// but pre-populate the trace's pipeline with several DocumentAst
    /// entries (the situation Phase 2's dedup pass collapses) and
    /// write to a gzipped path. We then assert the on-disk wire
    /// format has both `asts` and `engine_capture` fields, and that
    /// `read_trace` rehydrates a v1-shaped doc with both intact.
    #[tokio::test]
    async fn test_unified_artifact_carries_dedup_and_engine_capture() {
        use crate::stage::JsonTraceObserver;
        use quarto_trace::RenderInfo;

        let dir = std::env::temp_dir().join(format!(
            "quarto-trace-unified-e2e-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&dir);
        // Phase-1 on-disk format: gzipped.
        let trace_path = dir.join("latest.json.gz");

        let observer = Arc::new(JsonTraceObserver::new(
            trace_path.clone(),
            RenderInfo {
                input_path: Some("/project/test.qmd".into()),
                format_target: Some("html".into()),
                ..Default::default()
            },
        ));

        // Drive a few DocumentAst stage events so the dedup pass has
        // something to collapse — three identical snapshots become one
        // entry in the `asts` map. We go through the public observer
        // API (`on_stage_data`) to mirror exactly what real stages do.
        // A {mock-includes} cell is required so resolution-driven execution
        // (Task 9) includes the engine in the sequence and the capture fires.
        let content =
            b"---\nengine: mock-includes\n---\n\n# Hello\n\nWorld\n\n```{mock-includes}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");
        let pipeline_data = PipelineData::DocumentAst(doc_ast.clone());
        for (i, stage_name) in ["metadata-merge", "include-expansion", "unwrap-profile"]
            .iter()
            .enumerate()
        {
            crate::stage::PipelineObserver::on_stage_data(
                observer.as_ref(),
                stage_name,
                i,
                &pipeline_data,
            );
        }

        // Drive an engine that emits an EngineCapture aux event —
        // exactly bd-45yw's recording loop. After the run, the
        // observer should hold both pipeline AST snapshots and a
        // populated engine_capture.
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(MockIncludesEngine));
        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        ctx.observer = observer.clone();

        stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .unwrap();

        observer.write_trace().unwrap();

        // 1. On-disk wire format: both fields must appear in the
        //    gzipped JSON, and the `asts` map must hold exactly one
        //    entry (the three identical snapshots collapse).
        let raw_bytes = std::fs::read(&trace_path).unwrap();
        assert!(
            raw_bytes.len() >= 2 && raw_bytes[0] == 0x1f && raw_bytes[1] == 0x8b,
            "on-disk format must be gzipped (post-Phase-1)"
        );
        let inflated = {
            use std::io::Read;
            let mut s = String::new();
            flate2::read::GzDecoder::new(&raw_bytes[..])
                .read_to_string(&mut s)
                .unwrap();
            s
        };
        let raw_json: serde_json::Value = serde_json::from_str(&inflated).unwrap();
        assert_eq!(raw_json["schema_version"], 2);
        let asts = raw_json["asts"]
            .as_object()
            .expect("v2 unified artifact must have an `asts` map");
        // The three identical pre-populated DocumentAst snapshots collapse
        // to one stored entry; the per-engine `on_engine_data` snapshot
        // (bd-5yff4) is a distinct post-reconcile AST, so two are stored.
        // The key invariant is that dedup happened — without it the three
        // identical snapshots alone would store three entries.
        assert_eq!(
            asts.len(),
            2,
            "3 identical snapshots collapse to 1; the per-engine snapshot adds 1"
        );
        let captures = raw_json["engine_captures"].as_array().expect(
            "v2 unified artifact must have an `engine_captures` array for non-markdown engines",
        );
        assert_eq!(captures.len(), 1, "one engine ran → one capture");
        assert_eq!(captures[0]["engine_name"], "mock-includes");

        // 2. read_trace round-trip: rehydrated doc has both deduped
        //    ASTs (folded back inline; `asts` empty) and the engine
        //    capture intact.
        let read_back = quarto_trace::read::read_trace(&trace_path).unwrap();
        assert!(
            read_back.asts.is_empty(),
            "reader must clear `asts` after rehydration"
        );
        assert_eq!(
            read_back.engine_captures.len(),
            1,
            "engine capture must round-trip through gzipped trace"
        );
        let capture = &read_back.engine_captures[0];
        assert_eq!(capture.engine_name, "mock-includes");
        let parsed: crate::engine::ExecuteResult = serde_json::from_value(capture.result.clone())
            .expect("result must round-trip back to ExecuteResult");
        assert_eq!(
            parsed.includes.header_includes,
            vec!["<style>h1 { color: red; }</style>".to_string()],
            "engine_capture content survives the round-trip alongside the dedup pass"
        );
        // The pre-populated DocumentAst entries must rehydrate to
        // their inline form (no `$ref` visible to consumers).
        for entry in &read_back.pipeline {
            if entry.data_kind.as_deref() != Some("DocumentAst") {
                continue;
            }
            let Some(data) = &entry.data else { continue };
            if let Some(ast) = data.get("ast") {
                assert!(
                    ast.get("$ref").is_none(),
                    "rehydrated entry {:?} still has $ref: {:?}",
                    entry.stage,
                    ast
                );
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// bd-45yw: replay miss through the pipeline must surface as a
    /// stage error (not as a silent passthrough).
    #[tokio::test]
    async fn test_replay_engine_miss_surfaces_as_stage_error() {
        use crate::engine::{EngineRegistry, ReplayEngine};
        use quarto_trace::EngineCapture;

        // A {mock-replay-engine} cell is required so resolution-driven execution
        // (Task 9) includes the engine in the sequence. The capture's input_qmd
        // is deliberately different — that's what causes the miss.
        let content =
            b"---\nengine: mock-replay-engine\n---\n\n# Real\n\n```{mock-replay-engine}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        // Capture deliberately recorded against different input.
        let capture = EngineCapture {
            engine_name: "mock-replay-engine".into(),
            input_qmd: "completely different recorded content\n".into(),
            result: serde_json::json!({
                "markdown": "x\n",
                "supporting_files": [],
                "filters": [],
                "includes": {
                    "header_includes": [],
                    "include_before": [],
                    "include_after": [],
                },
                "needs_postprocess": false,
            }),
            record: None,
            files: Vec::new(),
        };

        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(ReplayEngine::new(capture)));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);

        let input = PipelineData::DocumentAst(doc_ast);
        let err = stage
            .run(input, &mut ctx)
            .await
            .expect_err("replay miss must produce a stage error");
        let msg = format!("{}", err);
        assert!(
            msg.contains("replay miss"),
            "expected 'replay miss' diagnostic in stage error, got: {msg}"
        );
    }

    /// KNR-6: a replay capture whose engine never runs is an error, not a silent no-op. A
    /// `{r}` chunk nothing claims once rendered as unexecuted code with exit 0 (interlude I2).
    #[tokio::test]
    async fn test_replay_capture_that_never_runs_fails_the_stage() {
        use crate::engine::{EngineRegistry, ReplayEngine};
        use quarto_trace::EngineCapture;

        // The document has no cell for the recorded engine, so it is never in the sequence.
        let content = b"---\ntitle: T\n---\n\nJust prose.\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");
        let capture = EngineCapture {
            engine_name: "mock-replay-engine".into(),
            input_qmd: String::from_utf8_lossy(content).into_owned(),
            result: serde_json::json!({
                "markdown": "x\n",
                "supporting_files": [],
                "filters": [],
                "includes": {"header_includes": [], "include_before": [], "include_after": []},
                "needs_postprocess": false,
            }),
            record: None,
            files: Vec::new(),
        };
        let mut registry = EngineRegistry::new();
        registry.register(Arc::new(ReplayEngine::new(capture)));

        let stage = EngineExecutionStage::new();
        let mut ctx = make_test_context();
        ctx.registry = Arc::new(registry);
        let err = stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect_err("an unused replay capture must fail the render");
        let msg = format!("{err}");
        assert!(
            msg.contains("mock-replay-engine") && msg.contains("never ran"),
            "the error names the engine and says it never ran: {msg}"
        );
    }

    // ── execute.timeout tri-state bound tests (plan1a-engine.md Phase 4) ──────
    //
    // Named revert: delete the `get_path`/`as_bool`/`as_int` branch (hardcode
    // `Some(300s)`) → the `5s` and `None` cases go RED, confirming the three
    // windows are distinct (vacuity guard: not all mapping to the default).

    /// Helper: build a ConfigValue map from a YAML-ish string path → value.
    fn timeout_meta(
        timeout_value: quarto_pandoc_types::ConfigValue,
    ) -> quarto_pandoc_types::ConfigValue {
        use quarto_pandoc_types::config_value::ConfigMapEntry;
        use quarto_source_map::SourceInfo;

        let execute_map = quarto_pandoc_types::ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "timeout".to_string(),
                key_source: SourceInfo::for_test(),
                value: timeout_value,
            }],
            SourceInfo::for_test(),
        );
        quarto_pandoc_types::ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "execute".to_string(),
                key_source: SourceInfo::for_test(),
                value: execute_map,
            }],
            SourceInfo::for_test(),
        )
    }

    /// `execute: {timeout: 5}` → `Some(5s)`.
    #[test]
    fn test_resolve_execute_timeout_integer() {
        use quarto_source_map::SourceInfo;
        let meta = timeout_meta(quarto_pandoc_types::ConfigValue::new_scalar(
            yaml_rust2::Yaml::Integer(5),
            SourceInfo::for_test(),
        ));
        assert_eq!(
            resolve_execute_timeout(&meta),
            Some(Duration::from_secs(5)),
            "integer timeout 5 must resolve to Some(5s)"
        );
    }

    /// `execute: {timeout: false}` → `None` (no timeout).
    #[test]
    fn test_resolve_execute_timeout_false() {
        use quarto_source_map::SourceInfo;
        let meta = timeout_meta(quarto_pandoc_types::ConfigValue::new_bool(
            false,
            SourceInfo::for_test(),
        ));
        assert_eq!(
            resolve_execute_timeout(&meta),
            None,
            "boolean false must resolve to None (no timeout)"
        );
    }

    /// Absent `execute.timeout` → `Some(DEFAULT_EXECUTE_TIMEOUT)` (300 s).
    #[test]
    fn test_resolve_execute_timeout_absent() {
        use quarto_source_map::SourceInfo;
        let meta = quarto_pandoc_types::ConfigValue::new_map(vec![], SourceInfo::for_test());
        assert_eq!(
            resolve_execute_timeout(&meta),
            Some(DEFAULT_EXECUTE_TIMEOUT),
            "absent execute.timeout must resolve to Some(DEFAULT_EXECUTE_TIMEOUT)"
        );
        // Vacuity: DEFAULT_EXECUTE_TIMEOUT must be 300 s so this is distinct
        // from the 5 s case.
        assert_eq!(
            DEFAULT_EXECUTE_TIMEOUT.as_secs(),
            300,
            "DEFAULT_EXECUTE_TIMEOUT must be 300 s"
        );
    }

    // === P7 Task 5: per-format `execute` defaults ===

    /// T5.1: the per-format defaults table, keyed by
    /// [`FormatIdentifier`] (Phase 1 long-tail wrinkle 1: extension-string
    /// keys collide for the tail — `xml` would be both opendocument's
    /// wordprocessor defaults and docbook's plaintext defaults).
    #[test]
    fn test_format_execute_defaults_table() {
        let docx = format_execute_defaults(FormatIdentifier::Docx).expect("docx has defaults");
        assert_eq!(
            docx,
            vec![
                ("fig-width", yaml_rust2::Yaml::Real("5".to_string())),
                ("fig-height", yaml_rust2::Yaml::Real("4".to_string())),
            ]
        );

        let pptx = format_execute_defaults(FormatIdentifier::Pptx).expect("pptx has defaults");
        assert_eq!(
            pptx,
            vec![
                ("fig-width", yaml_rust2::Yaml::Real("11".to_string())),
                ("fig-height", yaml_rust2::Yaml::Real("5.5".to_string())),
                ("echo", yaml_rust2::Yaml::Boolean(false)),
                ("warning", yaml_rust2::Yaml::Boolean(false)),
            ]
        );

        assert_eq!(
            format_execute_defaults(FormatIdentifier::Html),
            None,
            "html must have no format-level execute defaults"
        );
        assert_eq!(
            format_execute_defaults(FormatIdentifier::Typst),
            None,
            "typst must have no format-level execute defaults"
        );
    }

    /// The HTML presentation family and dashboards (Q1
    /// `createHtmlPresentationFormat` and `dashboardFormat`): echo and
    /// warnings off, with each format's figure size. bd-cymkcyaf /
    /// dashboard plan D3.
    #[test]
    fn test_html_family_execute_defaults() {
        assert_eq!(
            format_execute_defaults(FormatIdentifier::Revealjs),
            Some(vec![
                ("fig-width", yaml_rust2::Yaml::Real("10".to_string())),
                ("fig-height", yaml_rust2::Yaml::Real("5".to_string())),
                ("echo", yaml_rust2::Yaml::Boolean(false)),
                ("warning", yaml_rust2::Yaml::Boolean(false)),
            ])
        );
        assert_eq!(
            format_execute_defaults(FormatIdentifier::Dashboard),
            Some(vec![
                ("fig-width", yaml_rust2::Yaml::Real("8".to_string())),
                ("fig-height", yaml_rust2::Yaml::Real("5".to_string())),
                ("echo", yaml_rust2::Yaml::Boolean(false)),
                ("warning", yaml_rust2::Yaml::Boolean(false)),
                (
                    "ipynb-shell-interactivity",
                    yaml_rust2::Yaml::String("all".to_string())
                ),
                ("plotly-connected", yaml_rust2::Yaml::Boolean(false)),
            ])
        );
    }

    /// emil.js decks take the slide formats' defaults (bd-hl0wpunb).
    #[test]
    fn test_emiljs_execute_defaults() {
        assert_eq!(
            format_execute_defaults(FormatIdentifier::Emiljs),
            format_execute_defaults(FormatIdentifier::Revealjs),
        );
    }

    fn meta_from_yaml(yaml: &str) -> quarto_pandoc_types::ConfigValue {
        let parsed = quarto_yaml::parse(yaml).unwrap();
        let mut diagnostics = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
        pampa::pandoc::yaml_to_config_value(
            parsed,
            quarto_config::InterpretationContext::DocumentMetadata,
            &mut diagnostics,
        )
    }

    fn ts_execute(
        map: &std::collections::HashMap<String, crate::engine::ts_protocol::TsMetadataValue>,
    ) -> std::collections::HashMap<String, crate::engine::ts_protocol::TsMetadataValue> {
        match map.get("execute") {
            Some(crate::engine::ts_protocol::TsMetadataValue::Map(m)) => m.clone(),
            other => panic!("expected an execute map, got {other:?}"),
        }
    }

    /// bd-cymkcyaf: TS engines (julia, marimo) read `execute:` from the
    /// metadata map, not from `ExecutionContext.execute_scope`, so the
    /// per-format defaults must be folded into that map too.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn test_ts_document_metadata_carries_format_execute_defaults() {
        use crate::engine::ts_protocol::TsMetadataValue;
        let meta = meta_from_yaml("title: T\n");
        let map = ts_document_metadata(&meta, FormatIdentifier::Dashboard);
        let execute = ts_execute(&map);
        assert_eq!(execute.get("echo"), Some(&TsMetadataValue::Bool(false)));
        assert_eq!(execute.get("warning"), Some(&TsMetadataValue::Bool(false)));
        assert_eq!(
            execute.get("ipynb-shell-interactivity"),
            Some(&TsMetadataValue::String("all".to_string()))
        );
        assert_eq!(
            map.get("title"),
            Some(&TsMetadataValue::String("T".to_string()))
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn test_ts_document_metadata_document_execute_wins() {
        use crate::engine::ts_protocol::TsMetadataValue;
        let meta = meta_from_yaml("execute:\n  echo: true\n");
        let execute = ts_execute(&ts_document_metadata(&meta, FormatIdentifier::Revealjs));
        assert_eq!(execute.get("echo"), Some(&TsMetadataValue::Bool(true)));
        assert_eq!(execute.get("warning"), Some(&TsMetadataValue::Bool(false)));
    }

    /// A format with no defaults leaves the map exactly as lowered: no
    /// synthetic `execute` key appears.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn test_ts_document_metadata_html_unchanged() {
        let meta = meta_from_yaml("title: T\n");
        let map = ts_document_metadata(&meta, FormatIdentifier::Html);
        assert!(!map.contains_key("execute"), "{map:?}");
        assert_eq!(map, crate::project::document_metadata_to_ts_map(&meta));
    }

    /// Plan 3.3: the TeX family's execute defaults (Quarto 1's `format-pdf.ts`): `fig-width: 5.5`,
    /// `fig-height: 3.5`, `fig-format: pdf`, `fig-dpi: 300`, for `latex` and `pdf`. `beamer` has
    /// its own (plan 7.2) and `context` none.
    #[test]
    fn test_tex_identifiers_execute_defaults() {
        let expect = |id| -> Vec<(String, String)> {
            format_execute_defaults(id)
                .unwrap_or_else(|| panic!("{id} must have execute defaults"))
                .into_iter()
                .map(|(k, v)| {
                    let v = match v {
                        yaml_rust2::Yaml::Real(r) => r,
                        yaml_rust2::Yaml::Integer(i) => i.to_string(),
                        yaml_rust2::Yaml::String(s) => s,
                        yaml_rust2::Yaml::Boolean(b) => b.to_string(),
                        other => panic!("unexpected {other:?}"),
                    };
                    (k.to_string(), v)
                })
                .collect()
        };
        for id in [FormatIdentifier::Latex, FormatIdentifier::Pdf] {
            assert_eq!(
                expect(id),
                [
                    ("fig-width".to_string(), "5.5".to_string()),
                    ("fig-height".to_string(), "3.5".to_string()),
                    ("fig-format".to_string(), "pdf".to_string()),
                    ("fig-dpi".to_string(), "300".to_string()),
                ],
                "{id}"
            );
        }
        // Plan 7.2: beamer's own defaults (`beamerFormat()`): a slide-sized figure, no echo.
        assert_eq!(
            expect(FormatIdentifier::Beamer),
            [
                ("fig-width".to_string(), "10".to_string()),
                ("fig-height".to_string(), "7".to_string()),
                ("echo".to_string(), "false".to_string()),
                ("warning".to_string(), "false".to_string()),
            ]
        );
        assert_eq!(format_execute_defaults(FormatIdentifier::Context), None);
    }

    /// Long-tail Phase 2: the Tier A family matrix. The wordprocessor trio
    /// and fb2 (Q1's `createWordprocessorFormat`/`createEbookFormat`) get
    /// exactly fig 5×4 — no echo/warning rows, which remain pptx-only. The
    /// 21 `plaintextFormat` variants stay `None` (Q1's plaintext helper
    /// declares no `execute:` defaults).
    #[test]
    fn test_tier_a_execute_defaults_family_matrix() {
        const WORDPROCESSOR_AND_EBOOK: &[&str] = &["odt", "opendocument", "rtf", "fb2"];
        for name in WORDPROCESSOR_AND_EBOOK {
            let id = FormatIdentifier::try_from(*name)
                .unwrap_or_else(|e| panic!("{name} must parse: {e}"));
            assert_eq!(
                format_execute_defaults(id),
                Some(vec![
                    ("fig-width", yaml_rust2::Yaml::Real("5".to_string())),
                    ("fig-height", yaml_rust2::Yaml::Real("4".to_string())),
                ]),
                "execute defaults for {name}"
            );
        }

        const PLAINTEXT: &[&str] = &[
            "plain",
            "rst",
            "org",
            "muse",
            "ms",
            "man",
            "texinfo",
            "tei",
            "zimwiki",
            "dokuwiki",
            "haddock",
            "json",
            "native",
            "icml",
            "jira",
            "mediawiki",
            "xwiki",
            "textile",
            "docbook",
            "docbook4",
            "docbook5",
        ];
        for name in PLAINTEXT {
            let id = FormatIdentifier::try_from(*name)
                .unwrap_or_else(|e| panic!("{name} must parse: {e}"));
            assert_eq!(
                format_execute_defaults(id),
                None,
                "{name} (plaintext family) must have no format-level execute defaults"
            );
        }
    }

    /// `merge_execute_scope`'s "no defaults, no document scope" case must
    /// return `None` exactly — the pre-Task-5 behavior for every
    /// non-docx/pptx format.
    #[test]
    fn test_merge_execute_scope_html_no_document_scope_is_none() {
        assert_eq!(merge_execute_scope(FormatIdentifier::Html, None), None);
    }

    /// A pptx merge with no document scope surfaces the format defaults
    /// verbatim.
    #[test]
    fn test_merge_execute_scope_pptx_defaults_only() {
        let merged =
            merge_execute_scope(FormatIdentifier::Pptx, None).expect("pptx must produce a scope");
        assert_eq!(merged.get("echo").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(merged.get("warning").and_then(|v| v.as_bool()), Some(false));
    }

    /// The document's own `execute: {echo: true}` must win over pptx's
    /// `echo: false` default — the row that fails if a future edit
    /// "fixes" the merge by making the format authoritative.
    #[test]
    fn test_merge_execute_scope_document_wins_over_format_default() {
        use quarto_pandoc_types::ConfigMapEntry;
        use quarto_source_map::SourceInfo;

        let document_scope = quarto_pandoc_types::ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "echo".to_string(),
                key_source: SourceInfo::for_test(),
                value: quarto_pandoc_types::ConfigValue::new_bool(true, SourceInfo::for_test()),
            }],
            SourceInfo::for_test(),
        );

        let merged = merge_execute_scope(FormatIdentifier::Pptx, Some(document_scope))
            .expect("pptx + document scope must produce a scope");
        assert_eq!(
            merged.get("echo").and_then(|v| v.as_bool()),
            Some(true),
            "document's execute:{{echo: true}} must win over pptx's echo:false default"
        );
        // The default that the document scope did NOT mention must survive.
        assert_eq!(merged.get("warning").and_then(|v| v.as_bool()), Some(false));
    }

    // ──────────────────────────────────────────────────────────────
    // nested-cell-masking plan, T19 (hunk H5)
    // ──────────────────────────────────────────────────────────────

    /// Return `true` when `Rscript` is on PATH. Copied from
    /// `tests/integration/marimo_engine_e2e.rs:76-82` per the task brief —
    /// T19 must run *in-crate* (Controller ruling R7: `reconciliation_plan`
    /// is a stage-local, not observable through a render, so this test
    /// drives `EngineExecutionStage` directly rather than living in
    /// `tests/integration/`), and the integration file's helper isn't
    /// reachable from here.
    fn rscript_available() -> bool {
        std::process::Command::new("Rscript")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// Return `true` when the R `knitr` package is installed. Copied from
    /// `tests/integration/marimo_engine_e2e.rs:84-94` — gating on
    /// `KnitrEngine::is_available()` alone is insufficient, since it only
    /// checks for the `Rscript` binary, not the package.
    fn knitr_r_package_available() -> bool {
        std::process::Command::new("Rscript")
            .args([
                "-e",
                "if (!requireNamespace(\"knitr\", quietly = TRUE)) quit(status = 1)",
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// T19 (hunk H5): the display block must survive `reconcile` unchanged
    /// — i.e. keep the original `.qmd`'s FileId — after a real knitr run
    /// over a document with both a live `{r}` cell and a displayed one.
    ///
    /// **Controller ruling (R7), superseding the plan's tier for this row.**
    /// The plan lists T19 as a render-tier test asserting "the block lands
    /// in `blocks_kept`" — not observable from a render, since
    /// `reconciliation_plan` is a local inside this stage's `run` (never on
    /// its output). So this test runs `EngineExecutionStage` directly and
    /// inspects the reconciled AST's `SourceInfo`, following
    /// `test_engine_execution_remaps_new_blocks_to_intermediate`'s idiom: a
    /// *kept* block resolves to FileId(0) (the original `.qmd`); a
    /// *replaced* one inherits the engine's `.rmarkdown` intermediate's
    /// FileId instead.
    ///
    /// **Why this matters (spec, "Reconcile — why byte-exactness is
    /// load-bearing"):** if `unmask` drifts by a single byte restoring the
    /// masked opener, reconcile treats the display block as *changed* and
    /// **replaces** it — silently attributing the author's own example to a
    /// temp file. Revert **H5** (byte-exact whitespace/backtick-width
    /// replay in `unmask`) and this goes RED. It is RED today too: nothing
    /// masks or unmasks anything yet, so the live `{r}` cell dispatches
    /// knitr *over the raw, unmasked nested `{r}` opener* — knitr's own
    /// chunk-begin pattern (`^[\t >]*```{r}`) matches it and executes it as
    /// a second cell, which both defeats the "display, don't execute"
    /// contract this plan exists to fix and (separately) changes the
    /// reconciled AST's block count/shape enough that this test's
    /// find-the-display-block step legitimately fails to find an
    /// *unexecuted* display block at all.
    ///
    /// Gated on Rscript **and** the R `knitr` package, following the idiom
    /// of `tests/integration/marimo_engine_e2e.rs:989`: skip *loudly* on a
    /// machine that lacks them. No workflow in this repo installs R (see the
    /// plan's Documentation section), so this row is exercised on developer
    /// machines and not in CI — the printed `SKIP:` line is the signal that
    /// the row went unproven, which is why it names the row and says so.
    #[tokio::test]
    async fn test_display_block_survives_reconcile_unchanged() {
        if !rscript_available() {
            eprintln!(
                "SKIP: Rscript not on PATH — T19 \
                 test_display_block_survives_reconcile_unchanged (a skip here is a \
                 signal that the row went unproven, not a pass)"
            );
            return;
        }
        if !knitr_r_package_available() {
            eprintln!(
                "SKIP: R package 'knitr' not installed — T19 \
                 test_display_block_survives_reconcile_unchanged (a skip here is a \
                 signal that the row went unproven, not a pass)"
            );
            return;
        }

        use crate::format::Format;
        use crate::project::{DocumentInfo, ProjectContext};
        use quarto_pandoc_types::Block;
        use quarto_source_map::FileId;
        use quarto_system_runtime::{NativeRuntime, SystemRuntime};

        let dir = tempfile::tempdir().expect("create tempdir");
        let qmd_path = dir.path().join("doc.qmd");
        // A live cell (so knitr enters the sequence at all — AST-based
        // resolution declines to start an engine for a doc whose only
        // `{r}` fence is displayed) plus a displayed one, marked with a
        // string ("nested-marker") that can only appear in the *source*,
        // never in knitr's output, so finding the block by its text proves
        // it was never executed.
        let content = "---\ntitle: T19\n---\n\n\
             ```{r}\n1 + 1\n```\n\n\
             ````markdown\n```{r}\ncat(\"nested-marker\")\n```\n````\n";
        std::fs::write(&qmd_path, content).expect("write fixture");

        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        let project = ProjectContext::discover(&qmd_path, runtime.as_ref())
            .expect("discover single-file project");
        let document = DocumentInfo::from_path(&qmd_path);
        let format = Format::html();
        let mut ctx =
            StageContext::new(runtime, format, project, document).expect("StageContext::new");

        let path_str = qmd_path.to_string_lossy().into_owned();
        let doc_ast = parse_qmd_to_ast(content.as_bytes(), &path_str);

        let stage = EngineExecutionStage::new();
        let input = PipelineData::DocumentAst(doc_ast);
        let output = stage
            .run(input, &mut ctx)
            .await
            .expect("EngineExecutionStage::run over a real knitr document");
        let result = output.into_document_ast().expect("DocumentAst");

        // The intermediate (.rmarkdown) slot: any filename in the merged
        // context other than the original .qmd's.
        let intermediate_id = result
            .ast_context
            .filenames
            .iter()
            .position(|f| f != &path_str)
            .map(FileId)
            .expect("expected a knitr .rmarkdown intermediate file slot");

        let display_block_source_info = result
            .ast
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::CodeBlock(cb) if cb.text.contains("nested-marker") => {
                    Some(cb.source_info.clone())
                }
                _ => None,
            })
            .expect(
                "expected the display block (containing the never-executed \
                 nested-marker source line) to survive in the reconciled AST",
            );

        let mut ids = std::collections::HashSet::new();
        display_block_source_info.collect_file_ids(&mut ids);

        assert!(
            ids.contains(&FileId(0)),
            "display block must resolve to the original .qmd's FileId(0) \
             (i.e. reconcile kept it, not replaced it); got {ids:?}"
        );
        assert!(
            !ids.contains(&intermediate_id),
            "display block must NOT resolve to the .rmarkdown intermediate \
             FileId({intermediate_id:?}) — that would mean reconcile \
             replaced it, attributing the author's own example to a temp \
             file; got {ids:?}"
        );
    }

    // ── T9 (bd-gy2ozix3): engine warnings reach the stage's diagnostics ──
    //
    // An engine can attach warnings to its `ExecuteResult` (knitr does for
    // an include file it could not read, `Q-18-2`). They must be drained
    // into `ctx.diagnostics` so they are counted, printed, and promotable
    // by `--strict` like every other stage diagnostic.
    struct WarningEngine;

    impl ExecutionEngine for WarningEngine {
        fn name(&self) -> &str {
            "warny"
        }
        fn execute(
            &self,
            _input: &str,
            _ctx: &ExecutionContext,
        ) -> Result<crate::engine::ExecuteResult, crate::engine::ExecutionError> {
            let mut result = crate::engine::ExecuteResult::new("---\ntitle: Test\n---\n\nran\n");
            result.warnings.push(
                DiagnosticMessageBuilder::warning("Engine Include File Could Not Be Read")
                    .with_code("Q-18-2")
                    .problem("test warning from the engine")
                    .build(),
            );
            Ok(result)
        }
        fn is_available(&self) -> bool {
            true
        }
        fn claims_language(
            &self,
            language: &str,
            _first_class: Option<&str>,
        ) -> crate::engine::LanguageClaim {
            if language == "warny" {
                crate::engine::LanguageClaim::Primary(1)
            } else {
                crate::engine::LanguageClaim::None
            }
        }
    }

    #[tokio::test]
    async fn engine_result_warnings_drain_to_stage_diagnostics() {
        use crate::format::Format;
        use crate::project::{DocumentInfo, ProjectContext};

        let mut reg = EngineRegistry::new();
        reg.register(Arc::new(WarningEngine));
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            registry: Arc::new(reg),
            is_single_file: true,
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        };
        let mut ctx = StageContext::new(
            Arc::new(MockRuntime),
            Format::html(),
            project,
            DocumentInfo::from_path("/project/test.qmd"),
        )
        .unwrap();

        let stage = EngineExecutionStage::new();
        let content = b"---\ntitle: Test\n---\n\n```{warny}\nx\n```\n";
        let doc_ast = parse_qmd_to_ast(content, "/project/test.qmd");

        stage
            .run(PipelineData::DocumentAst(doc_ast), &mut ctx)
            .await
            .expect("a warning does not fail the render");

        let drained: Vec<_> = ctx
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("Q-18-2"))
            .collect();
        assert_eq!(
            drained.len(),
            1,
            "the engine's warning must be drained exactly once; diagnostics: {:?}",
            ctx.diagnostics
        );
        assert_eq!(
            drained[0].problem.as_ref().map(|p| p.as_str()),
            Some("test warning from the engine")
        );
    }
}
