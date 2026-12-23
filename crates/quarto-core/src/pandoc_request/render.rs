//! The logic behind the browser's `render_pandoc_request` export: run the
//! pandoc-format pipeline with `PandocPrepareStage` as the tail and hand back
//! the request. The wasm wrapper (`wasm-quarto-hub-client`) only converts the
//! outcome to a JS object; everything testable lives here, so native tests
//! drive it with `NativeRuntime` over a directory.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_error_reporting::{DiagnosticKind, DiagnosticMessage};
use quarto_source_map::SourceContext;

use super::captures::CapturePayload;
use quarto_system_runtime::SystemRuntime;

use super::formats::{TYPST_PDF_KEY, pandoc_format};
use super::{PandocRequest, PrepareOptions, RequestPost, constants};
use crate::error::QuartoError;
use crate::format::Format;
use crate::format_resolution::resolve_render_scope;
use crate::pipeline::{build_pandoc_request_stages_fetching, run_pipeline};
use crate::project::book::{BookScopeResolution, resolve_book_scope};
use crate::project::{DocumentInfo, ProjectContext};
use crate::render::{BinaryDependencies, RenderContext, RenderOptions};
use crate::resource_resolver::ResourceResolverContext;

pub use crate::project::book::ResolvedBookScope;

/// Present when the project is a book.
#[derive(Debug)]
pub struct BookOutcomeInfo {
    pub scope: ResolvedBookScope,
    /// File-bearing items in the book's render list.
    pub chapters: usize,
    /// Each chapter's diagnostics with that chapter's own `SourceContext`
    /// (the outcome's own `diagnostics` hold only the unlocatable
    /// book-level ones).
    pub chapter_diagnostics: Vec<crate::project::book::ChapterDiagnostics>,
}

pub struct PandocRequestInput<'a> {
    pub path: &'a Path,
    pub content: &'a [u8],
    /// A `format:` key (`docx`, ...). Must be a downloadable format.
    pub format: &'a str,
    /// The document's own declared format (`acme-typst`), when the host knows it. A `typst` or
    /// `typst-pdf` request resolves it in place of the bare `typst`, so an extension's Typst
    /// template and partials apply (plan 6.3). `None` resolves the bare format.
    pub declared_format: Option<&'a str>,
    pub project: &'a ProjectContext,
    /// Seconds. Set as `SOURCE_DATE_EPOCH`; `None` leaves it unset.
    pub source_date_epoch: Option<i64>,
    pub captures: CapturePayload,
    /// Echoed into the request (`None` until the PDF work).
    pub typst_available_fonts: Option<Vec<String>>,
    /// The hub prelude installs the vfs-root resolver for every render;
    /// `None` leaves the pipeline's default.
    pub resolver: Option<ResourceResolverContext>,
    /// Every chapter's gzipped `EngineCapture[]`, keyed by sidecar key (see
    /// [`super::captures`]). Only the whole-book path (and, as the fallback
    /// when `captures` is empty, the active file's entry for a chapter-scope
    /// request) reads it.
    pub captures_by_path: std::collections::BTreeMap<String, Vec<u8>>,
    /// The error from parsing the active file's own capture blob, if it did
    /// not parse. Reported only when the request ends up covering the active
    /// page alone (as before); a whole-book request ignores that blob.
    pub capture_error: Option<String>,
    /// Awaited between chapters of a whole-book request (progress and
    /// cancel).
    pub hooks: Option<&'a dyn crate::project::book::BookRenderHooks>,
    /// Who wrote what in the active file, for stamping `author`/`date` on
    /// editorial marks (docx comments and tracked changes). Read only when the
    /// request covers the active page alone: a whole-book request spans files
    /// the data does not describe.
    pub attribution: Option<Arc<dyn crate::attribution::AttributionSourceProvider>>,
}

#[derive(Debug)]
pub struct PandocRequestOutcome {
    /// Absent when the document has errors or the request could not be built.
    pub request: Option<PandocRequest>,
    /// Warnings, and the errors that kept `request` from being built.
    pub diagnostics: Vec<DiagnosticMessage>,
    pub source_context: SourceContext,
    /// Why there is no request, when there is none.
    pub error: Option<String>,
    /// Code cells with no cached result, which the document shows as source.
    pub unexecuted_cells: usize,
    /// `None` outside a book project.
    pub book: Option<BookOutcomeInfo>,
}

impl PandocRequestOutcome {
    /// [`Self::failed`] for callers outside this module.
    pub(crate) fn failed_with(error: impl Into<String>) -> Self {
        Self::failed(error)
    }

    fn failed(error: impl Into<String>) -> Self {
        Self {
            request: None,
            diagnostics: Vec::new(),
            source_context: SourceContext::default(),
            error: Some(error.into()),
            unexecuted_cells: 0,
            book: None,
        }
    }
}

pub async fn render_pandoc_request(
    input: PandocRequestInput<'_>,
    runtime: Arc<dyn SystemRuntime>,
) -> PandocRequestOutcome {
    let PandocRequestInput {
        path,
        content,
        format: format_key,
        declared_format,
        project,
        source_date_epoch,
        captures,
        typst_available_fonts,
        resolver,
        captures_by_path,
        capture_error,
        hooks,
        attribution,
    } = input;

    // D8: only the table's formats. `typst-pdf` is the typst request plus a
    // `compile_typst` post step (the host compiles the `.typ`), so it is
    // built as typst.
    let Some(info) = pandoc_format(format_key) else {
        return PandocRequestOutcome::failed(format!(
            "{format_key} cannot be rendered by pandoc in the browser"
        ));
    };
    if !info.available {
        return PandocRequestOutcome::failed(format!(
            "{format_key} output is not available in the browser yet"
        ));
    }
    let compile_typst = format_key == TYPST_PDF_KEY;
    // The early fields come from the document's own extensions (plan 3.2): an extension format
    // (`acme-typst`) that sets `output-ext` resolves with it.
    // A Typst request resolves the document's declared extension format when the host sends one
    // (the browser: its `acme-typst` is classed `typst-pdf`).
    let is_typst_request = compile_typst || format_key == "typst";
    let resolve_key = match declared_format {
        Some(declared) if is_typst_request => declared,
        _ if compile_typst => "typst",
        _ => format_key,
    };
    let early = crate::early::resolve_discovering(
        project,
        runtime.as_ref(),
        path,
        std::str::from_utf8(content).unwrap_or_default(),
        resolve_key,
    );
    let format = match Format::resolve(resolve_key, &early) {
        Ok(f) => f,
        Err(e) => return PandocRequestOutcome::failed(e.to_string()),
    };

    let prepare_options = PrepareOptions {
        temp_root: PathBuf::from(&constants().share_root),
        source_date_epoch,
        collect_resources: true,
        typst_available_fonts: typst_available_fonts.clone(),
        post: if compile_typst {
            RequestPost::CompileTypst
        } else {
            RequestPost::None
        },
    };

    // A document inside a `_quarto.yml` project renders as the active page of
    // the project (R7), through the orchestrator's pass 1 (the index) and a
    // pandoc Pass2Renderer.
    if !project.is_single_file {
        return render_project_request(
            path,
            format,
            if compile_typst { "typst" } else { format_key },
            project,
            prepare_options,
            ProjectRequestInputs {
                captures,
                capture_error,
                captures_by_path,
                hooks,
                attribution,
            },
            runtime,
        )
        .await;
    }

    // A single document: the active file's own capture blob, else (the
    // chapter-scope fallback) its entry in the per-path map.
    let captures = match active_file_captures(
        runtime.as_ref(),
        path,
        captures,
        capture_error,
        &captures_by_path,
    ) {
        Ok(captures) => captures,
        Err(message) => return PandocRequestOutcome::failed(message),
    };

    let doc = DocumentInfo::from_path(path);
    let binaries = BinaryDependencies::new();
    let mut ctx =
        RenderContext::new(project, &doc, &format, &binaries).with_options(RenderOptions {
            verbose: false,
            execute: false,
            use_freeze: false,
            output_path: None,
        });
    ctx.resource_resolver = resolver;
    ctx.prepare_options = Some(prepare_options);
    ctx.attribution_provider = attribution;
    let source_name = path.to_string_lossy();
    build_request_in_context(
        &mut ctx,
        content,
        &source_name,
        runtime,
        captures,
        typst_available_fonts,
    )
    .await
}

/// Run the pandoc-request pipeline over `content` in a prepared context and
/// collect the outcome. `ctx.prepare_options` must be set. Shared by the
/// single-document path and [`RenderToPandocRequestRenderer`], so a project
/// document goes through exactly the stages a single document does.
///
/// [`RenderToPandocRequestRenderer`]: crate::project::pass2_renderer::RenderToPandocRequestRenderer
pub(crate) async fn build_request_in_context(
    ctx: &mut RenderContext<'_>,
    content: &[u8],
    source_name: &str,
    runtime: Arc<dyn SystemRuntime>,
    captures: CapturePayload,
    typst_available_fonts: Option<Vec<String>>,
) -> PandocRequestOutcome {
    // The browser has no engines: cells without a capture pass through
    // inert and silently (the response counts them), whatever the native
    // registry would have done with them.
    ctx.execution_policy = crate::engine::ExecutionPolicy::None;

    let (output, diagnostics) = match run_pipeline(
        content,
        source_name,
        ctx,
        runtime,
        build_pandoc_request_stages_fetching(captures),
    )
    .await
    {
        Ok(ok) => ok,
        Err(QuartoError::Parse(parse_error)) => {
            return PandocRequestOutcome {
                request: None,
                diagnostics: parse_error.diagnostics.clone(),
                source_context: parse_error.source_context.clone(),
                error: Some(QuartoError::Parse(parse_error).to_string()),
                unexecuted_cells: 0,
                book: None,
            };
        }
        Err(e) => return PandocRequestOutcome::failed(e.to_string()),
    };
    let source_context = output
        .into_rendered_output()
        .map(|r| r.source_context)
        .unwrap_or_default();

    // A document with errors does not produce a request (as natively).
    let first_error = diagnostics
        .iter()
        .find(|d| d.kind == DiagnosticKind::Error)
        .map(|d| d.title.clone());
    if let Some(title) = first_error {
        return PandocRequestOutcome {
            request: None,
            diagnostics,
            source_context,
            error: Some(title),
            unexecuted_cells: ctx.unexecuted_cells,
            book: None,
        };
    }

    let Some(mut request) = ctx.pandoc_request.take() else {
        return PandocRequestOutcome::failed("the pipeline produced no pandoc request");
    };
    if typst_available_fonts.is_some() {
        request.typst_available_fonts = typst_available_fonts;
    }
    request.job_id = request.compute_job_id();
    PandocRequestOutcome {
        request: Some(request),
        diagnostics,
        source_context,
        error: None,
        unexecuted_cells: ctx.unexecuted_cells,
        book: None,
    }
}

/// The active file's capture inputs for a request that covers it alone:
/// `captures` (the blob the caller gave) when there is one, a parse error
/// from that blob as the same failure as before, else the file's entry in
/// `captures_by_path` (the chapter-scope fallback).
fn active_file_captures(
    runtime: &dyn SystemRuntime,
    path: &Path,
    captures: CapturePayload,
    capture_error: Option<String>,
    captures_by_path: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<CapturePayload, String> {
    if let Some(error) = capture_error {
        return Err(format!("Failed to parse capture: {error}"));
    }
    if !captures.is_empty() {
        return Ok(captures);
    }
    let key = super::captures::sidecar_key(runtime, path);
    match captures_by_path.get(&key) {
        Some(bytes) => super::captures::parse_capture_payload(Some(bytes), &key)
            .map_err(|e| format!("Failed to parse capture: {e}")),
        None => Ok(CapturePayload::Empty),
    }
}

/// What `render_project_request` needs beyond the document: the capture
/// inputs.
struct ProjectRequestInputs<'a> {
    captures: CapturePayload,
    capture_error: Option<String>,
    captures_by_path: std::collections::BTreeMap<String, Vec<u8>>,
    hooks: Option<&'a dyn crate::project::book::BookRenderHooks>,
    attribution: Option<Arc<dyn crate::attribution::AttributionSourceProvider>>,
}

/// [`render_project_request_resolved`] after deciding the scope. A book whose
/// chapter list is broken fails here with the book's own error when the
/// request would consolidate it, as a render does; the resolver's notices
/// lead the outcome's diagnostics.
async fn render_project_request(
    path: &Path,
    format: Format,
    format_str: &str,
    project: &ProjectContext,
    prepare_options: PrepareOptions,
    inputs: ProjectRequestInputs<'_>,
    runtime: Arc<dyn SystemRuntime>,
) -> PandocRequestOutcome {
    // `project.files` holds canonical paths and the active-page filter
    // compares by equality.
    let active = runtime
        .canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf());
    // The requested scope: the target is the active page, so the default is
    // `chapter`; a request for the book arrives as `book-scope` metadata in
    // the runtime layer.
    let request = resolve_render_scope(
        project,
        &crate::project::orchestrator::RenderMode::ActivePage(active.clone()),
        runtime.as_ref(),
    );
    let mut resolution =
        match resolve_book_scope(project, &active, &request, &format, runtime.as_ref()) {
            Ok(resolution) => resolution,
            Err(QuartoError::Parse(parse_error)) => {
                return PandocRequestOutcome {
                    request: None,
                    diagnostics: parse_error.diagnostics.clone(),
                    source_context: parse_error.source_context.clone(),
                    error: Some(QuartoError::Parse(parse_error).to_string()),
                    unexecuted_cells: 0,
                    book: None,
                };
            }
            Err(other) => return PandocRequestOutcome::failed(other.to_string()),
        };
    let notices = std::mem::take(&mut resolution.diagnostics);
    let mut outcome = render_project_request_resolved(
        path,
        format,
        format_str,
        project,
        prepare_options,
        inputs,
        resolution,
        runtime,
    )
    .await;
    outcome.diagnostics.splice(0..0, notices);
    outcome
}

/// A document inside a project: the project's pass 1 builds the index (so
/// cross-document links, the project's `format:` layers and its metadata all
/// resolve as they do natively), then pass 2 renders only the active page,
/// with a renderer that builds the request instead of writing a file. For a
/// book chapter whose format consolidates (docx, typst, pdf, epub) and whose scope
/// is not `Chapter`, the whole book is rendered instead.
async fn render_project_request_resolved(
    path: &Path,
    format: Format,
    format_str: &str,
    project: &ProjectContext,
    prepare_options: PrepareOptions,
    inputs: ProjectRequestInputs<'_>,
    resolution: BookScopeResolution,
    runtime: Arc<dyn SystemRuntime>,
) -> PandocRequestOutcome {
    use crate::project::orchestrator::{ProjectPipeline, RenderMode, project_type_for};
    use crate::project::pass2_renderer::RenderToPandocRequestRenderer;

    let ProjectRequestInputs {
        captures,
        capture_error,
        captures_by_path,
        hooks,
        attribution,
    } = inputs;

    // The pipeline fills in per-render state (the book's render list) and
    // takes the project by `&mut`; the caller's copy stays as it was.
    let mut project = project.clone();
    let project_type = project_type_for(&project);
    // `project.files` holds canonical paths and the active-page filter
    // compares by equality.
    let active = runtime
        .canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf());

    // The scope was decided before anything ran (see `resolve_book_scope`).
    let membership = resolution.membership;
    let whole_book = resolution.scope == ResolvedBookScope::Book;

    let renderer_captures;
    if whole_book {
        // The active chapter is treated like every other: its captures come
        // from the map, and the active file's own blob (and any error parsing
        // it) is ignored, so the request does not depend on which chapter is
        // active.
        renderer_captures = CapturePayload::Empty;
    } else {
        renderer_captures = match active_file_captures(
            runtime.as_ref(),
            path,
            captures,
            capture_error,
            &captures_by_path,
        ) {
            Ok(captures) => captures,
            Err(message) => return PandocRequestOutcome::failed(message),
        };
        // A page outside the chapter list (or a chapter requested alone)
        // renders as a page of the project (see `prepare_page_in_book`).
        crate::project::book::prepare_page_in_book(&mut project, &active, &format);
    }

    // Whole-book: the data describes the active file only, so it is not used.
    let renderer = RenderToPandocRequestRenderer::new(prepare_options.clone(), renderer_captures)
        .with_attribution(if whole_book { None } else { attribution });
    // The browser's export is an authoring view (bd-2hy80x1j).
    let mut pipeline = ProjectPipeline::with_renderer(
        &mut project,
        project_type,
        format,
        format_str,
        runtime,
        renderer,
    )
    .with_audience(crate::project::drafts::RenderAudience::Authoring);

    if whole_book {
        let mut outcome = pipeline
            .run_book_request(crate::project::orchestrator::BookRequestParams {
                prepare_options,
                captures_by_path: &captures_by_path,
                hooks,
            })
            .await;
        if let Some(book) = outcome.book.as_mut() {
            book.chapters = membership.as_ref().map_or(book.chapters, |m| m.chapters);
        }
        return outcome;
    }

    let mut pipeline = pipeline.with_mode(RenderMode::ActivePage(active.clone()));
    let book_info = membership.map(|m| BookOutcomeInfo {
        scope: resolution.scope,
        chapters: m.chapters,
        chapter_diagnostics: Vec::new(),
    });
    let summary = match pipeline.run().await {
        Ok(summary) => summary,
        Err(QuartoError::Parse(parse_error)) => {
            return PandocRequestOutcome {
                request: None,
                diagnostics: parse_error.diagnostics.clone(),
                source_context: parse_error.source_context.clone(),
                error: Some(QuartoError::Parse(parse_error).to_string()),
                unexecuted_cells: 0,
                book: book_info,
            };
        }
        Err(e) => return PandocRequestOutcome::failed(e.to_string()),
    };

    let Some(page) = summary.outputs.into_iter().next() else {
        // Pass 1 drops a page that fails to parse, and pass 2 never sees it:
        // report the page's own diagnostics (as the preview does).
        let failure = summary
            .pass1_failures
            .into_iter()
            .find(|f| f.input == active)
            .or_else(|| summary.pass2_failures.into_iter().next());
        return match failure {
            Some(failure) => PandocRequestOutcome {
                request: None,
                diagnostics: failure.diagnostics,
                source_context: failure.source_context.unwrap_or_default(),
                error: Some(format!(
                    "Rendering {} failed: {}",
                    failure.input.display(),
                    failure.error
                )),
                unexecuted_cells: 0,
                book: book_info,
            },
            None => PandocRequestOutcome {
                book: book_info,
                ..PandocRequestOutcome::failed(
                    "The project render produced no output for the active page",
                )
            },
        };
    };

    let mut outcome = page.outcome;
    outcome.diagnostics.extend(summary.project_diagnostics);
    outcome.book = book_info;
    outcome
}
