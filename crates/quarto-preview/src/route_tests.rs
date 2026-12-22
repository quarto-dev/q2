//! Route-level tests for Plan 9: `/api/preview/pdf` and `/api/preview/render`
//! driven against a real hub context with the render seam swapped for a fake,
//! so supersede and scope tests do not race real typst. The seams are
//! process-wide statics, so a test that installs one relies on nextest running
//! every test in its own process.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::Response;
use base64::Engine as _;
use quarto_core::QuartoError;
use quarto_core::engine::ExecutionPolicy;
use quarto_core::error::ParseError;
use quarto_core::format::Format;
use quarto_core::pipeline::RenderOutput;
use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{RenderToFileOptions, RenderToFileResult, RequestedArtifact};
use quarto_error_reporting::DiagnosticMessageBuilder;
use quarto_hub::HubContext;
use quarto_hub::context::{HubConfig, SharedContext};
use quarto_hub::index::{CaptureRef, CaptureState};
use quarto_hub::storage::StorageManager;
use quarto_source_map::SourceContext;
use quarto_system_runtime::{SystemRuntime, canonicalize};
use quarto_trace::{CaptureFile, EngineCapture};
use tempfile::TempDir;

use crate::pdf_preview::{PdfRequest, pdf_handler};
use crate::render_download::{RenderRequest, render_handler};
use crate::render_helper::{
    BookDownload, BookDownloadError, BookDownloadOutput, BookDownloadRequest, RenderJob,
    RenderOutcome, RenderSeam, may_render_book, render_blocking, set_book_download,
    set_render_seam,
};

// ---- fixtures ------------------------------------------------------------

async fn build_ctx(files: &[(&str, &str)]) -> (TempDir, SharedContext) {
    let project = TempDir::with_prefix("p9-test-").unwrap();
    let root = canonicalize(project.path()).unwrap();
    for (name, content) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let storage = StorageManager::new(&root).unwrap();
    let ctx = Arc::new(
        HubContext::new(storage, HubConfig::default())
            .await
            .unwrap(),
    );
    (project, ctx)
}

const BOOK: &[(&str, &str)] = &[
    (
        "_quarto.yml",
        "project:\n  type: book\nbook:\n  title: B\n  chapters:\n    - index.qmd\n    - one.qmd\n",
    ),
    ("index.qmd", "---\ntitle: Index\n---\n\nHome.\n"),
    ("one.qmd", "---\ntitle: One\n---\n\nChapter one.\n"),
    ("other.qmd", "---\ntitle: Other\n---\n\nNot in the book.\n"),
];

/// What the fake saw.
#[derive(Debug, Clone)]
struct Call {
    kind: &'static str,
    format: String,
    source: Option<Vec<u8>>,
    captures: usize,
    requested_artifact: Option<RequestedArtifact>,
    attribution: Option<String>,
    materialize_is_output: bool,
    has_materialize_dir: bool,
    policy_none: bool,
    has_cancellation: bool,
    has_deadline: bool,
    output_dir: PathBuf,
    /// `options.output_dir` was set (a TeX preview renders in place and sets none).
    output_dir_set: bool,
    /// `options.tex_preview`: the render ignores `keep-tex` and `latex-output-dir` (D33).
    tex_preview: bool,
    /// `options.tex_deadline`.
    tex_deadline: Option<Duration>,
    /// `runtime.runtime_metadata()` of the runtime the seam was handed.
    runtime_metadata: Option<serde_json::Value>,
    /// `options.record_sources.ceiling`: the host list a guest document is bounded by (OPR-6).
    record_sources_ceiling: Option<quarto_core::record::RecordSources>,
    /// `options.tex_policy`: which TeX settings a document may choose (plan 8.4).
    tex_policy: quarto_core::stage::stages::TexPolicy,
}

#[derive(Default)]
struct FakeSeam {
    calls: Mutex<Vec<Call>>,
    started: AtomicUsize,
    /// The first `hold_calls` renders wait for `release` (or cancellation).
    hold_calls: usize,
    release: AtomicBool,
    ignore_cancel: bool,
    unexecuted: usize,
    fail_parse: bool,
    /// Runs just before the fake writes its output (to look at the tree mid-render).
    on_render: Option<Box<dyn Fn(&Path, &RenderToFileOptions) + Send + Sync>>,
    /// Holds the global TeX compile lock for the render, as a TeX compile does (plan 6.7).
    take_compile_lock: bool,
    /// Progress reports the render makes, one per permit in `permits` (plan 8.3).
    script: Vec<quarto_core::stage::stages::TexProgress>,
    permits: AtomicUsize,
}

impl FakeSeam {
    fn run(
        &self,
        kind: &'static str,
        input: &Path,
        format: &str,
        options: &RenderToFileOptions,
        runtime: &dyn SystemRuntime,
    ) -> quarto_core::Result<RenderToFileResult> {
        let n = self.started.fetch_add(1, Ordering::SeqCst);
        let report = |p| {
            if let Some(sink) = &options.tex_progress {
                sink.report(p);
            }
        };
        let _compile_guard = if self.take_compile_lock {
            let cancel = options.cancellation.clone().unwrap_or_default();
            match quarto_core::stage::stages::begin_compile(
                quarto_core::stage::stages::CompileLock::global(),
                &cancel,
                None,
                &report,
            ) {
                Ok(guard) => Some(guard),
                Err(_) => return Err(QuartoError::other("cancelled")),
            }
        } else {
            None
        };
        for (i, p) in self.script.iter().enumerate() {
            while self.permits.load(Ordering::SeqCst) <= i {
                std::thread::sleep(Duration::from_millis(5));
            }
            report(p.clone());
        }
        let output_dir_set = options.output_dir.is_some();
        let output_dir = options
            .output_dir
            .clone()
            .unwrap_or_else(|| input.parent().unwrap().to_path_buf());
        self.calls.lock().unwrap().push(Call {
            kind,
            format: format.to_string(),
            source: options.source_override.clone(),
            captures: options.captures.clone().into_captures().len(),
            requested_artifact: options.requested_artifact,
            attribution: options.attribution_json.clone(),
            materialize_is_output: options.capture_materialize_dir.as_deref()
                == Some(output_dir.as_path()),
            has_materialize_dir: options.capture_materialize_dir.is_some(),
            policy_none: matches!(options.execution_policy, ExecutionPolicy::None),
            has_cancellation: options.cancellation.is_some(),
            has_deadline: options.child_deadline.is_some(),
            output_dir: output_dir.clone(),
            output_dir_set,
            tex_preview: options.tex_preview,
            tex_deadline: options.tex_deadline,
            runtime_metadata: runtime.runtime_metadata(),
            record_sources_ceiling: options.record_sources.ceiling.clone(),
            tex_policy: options.tex_policy.clone(),
        });
        if n < self.hold_calls {
            loop {
                let cancelled = options
                    .cancellation
                    .as_ref()
                    .is_some_and(|c| c.is_cancelled());
                if cancelled && !self.ignore_cancel {
                    return Err(QuartoError::other("cancelled"));
                }
                if self.release.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if self.fail_parse {
            let diagnostic = DiagnosticMessageBuilder::error("boom")
                .problem("the document is broken")
                .build();
            return Err(QuartoError::Parse(ParseError::new(
                vec![diagnostic],
                SourceContext::new(),
            )));
        }
        let ext = match options.requested_artifact {
            Some(RequestedArtifact::Pdf) => "pdf",
            Some(RequestedArtifact::Source) => "typ",
            None => match format {
                "typst" => "pdf",
                other => other,
            },
        };
        let stem = input.file_stem().unwrap().to_string_lossy().into_owned();
        let output_path = output_dir.join(format!("{stem}.{ext}"));
        if let Some(hook) = &self.on_render {
            hook(input, options);
        }
        let bytes: &[u8] = if ext == "pdf" { b"%PDF-fake" } else { b"fake" };
        std::fs::write(&output_path, bytes).unwrap();
        Ok(RenderToFileResult {
            input_path: input.to_path_buf(),
            output_path,
            resources_dir: output_dir,
            render_output: RenderOutput {
                html: String::new(),
                diagnostics: Vec::new(),
                source_context: SourceContext::new(),
                execution_skipped: false,
            },
            resource_report: Default::default(),
            unexecuted_cells: self.unexecuted,
        })
    }
}

impl RenderSeam for Arc<FakeSeam> {
    fn render_document(
        &self,
        input: &Path,
        format: &str,
        options: &RenderToFileOptions,
        _project: &ProjectContext,
        runtime: Arc<dyn SystemRuntime>,
    ) -> quarto_core::Result<RenderToFileResult> {
        self.run("document", input, format, options, runtime.as_ref())
    }

    fn render_chapter(
        &self,
        _project: &ProjectContext,
        abs_path: &Path,
        format: &Format,
        options: &RenderToFileOptions,
        runtime: Arc<dyn SystemRuntime>,
    ) -> quarto_core::Result<RenderToFileResult> {
        self.run(
            "chapter",
            abs_path,
            &format.identifier.to_string(),
            options,
            runtime.as_ref(),
        )
    }
}

fn install(seam: FakeSeam) -> Arc<FakeSeam> {
    let seam = Arc::new(seam);
    set_render_seam(Some(Arc::new(seam.clone())));
    seam
}

/// The request `metadata` that asks for `scope` (`"book"` or `"chapter"`).
fn scope_metadata(scope: &str) -> Option<serde_json::Value> {
    Some(serde_json::json!({ "book-scope": scope }))
}

fn pdf_req(
    path: &str,
    content: Option<&str>,
    metadata: Option<serde_json::Value>,
) -> Json<PdfRequest> {
    Json(PdfRequest {
        path: path.to_string(),
        content: content.map(str::to_string),
        metadata,
        attribution_json: None,
        extra: Default::default(),
    })
}

fn render_req(
    path: &str,
    format: &str,
    content: Option<&str>,
    metadata: Option<serde_json::Value>,
) -> Json<RenderRequest> {
    Json(RenderRequest {
        path: path.to_string(),
        format: format.to_string(),
        content: content.map(str::to_string),
        metadata,
        attribution_json: None,
        extra: Default::default(),
    })
}

async fn body_bytes(response: Response) -> Vec<u8> {
    axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

fn decoded_header(response: &Response, name: &str) -> Option<String> {
    let value = response.headers().get(name)?.to_str().unwrap();
    Some(
        percent_encoding::percent_decode_str(value)
            .decode_utf8()
            .unwrap()
            .into_owned(),
    )
}

fn preview_out_is_empty(root: &Path) -> bool {
    let dir = root.join(".quarto/preview-out");
    !dir.exists()
        || std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .all(|e| e.file_name() == ".gitignore")
}

fn root_of(project: &TempDir) -> PathBuf {
    canonicalize(project.path()).unwrap()
}

async fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out waiting for {what}");
}

// ---- /api/preview/pdf ----------------------------------------------------

#[tokio::test]
async fn pdf_is_inline_with_stats_and_the_typst_pdf_target() {
    let (project, ctx) = build_ctx(&[("doc.qmd", "---\ntitle: T\n---\n\nHi\n")]).await;
    let fake = install(FakeSeam {
        unexecuted: 3,
        ..Default::default()
    });
    let response = pdf_handler(State(ctx), pdf_req("doc.qmd", None, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/pdf");
    assert!(
        response
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .is_none(),
        "the inline route has no Content-Disposition"
    );
    assert_eq!(
        decoded_header(&response, "x-q2-stats").as_deref(),
        Some(r#"{"unexecuted_cells":3}"#)
    );
    assert_eq!(&body_bytes(response).await[..4], b"%PDF");

    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call.kind, "document");
    assert_eq!(call.format, "typst", "typst-pdf renders the typst format");
    assert_eq!(call.requested_artifact, Some(RequestedArtifact::Pdf));
    assert!(call.policy_none, "no kernel launches");
    assert!(call.has_cancellation && call.has_deadline);
    assert!(call.materialize_is_output, "plots go to the request dir");
    assert!(
        call.output_dir
            .starts_with(root_of(&project).join(".quarto/preview-out")),
        "the request directory is under the project: {:?}",
        call.output_dir
    );
    drop(calls);
    assert!(
        preview_out_is_empty(&root_of(&project)),
        "the request directory is gone after the render"
    );
}

#[tokio::test]
async fn content_is_the_editor_text_and_a_missing_field_is_not_blank() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "disk\n")]).await;
    let fake = install(FakeSeam::default());
    for content in [Some("editor text"), None, Some("")] {
        let response = pdf_handler(State(ctx.clone()), pdf_req("doc.qmd", content, None)).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls[0].source.as_deref(), Some(&b"editor text"[..]));
    assert_eq!(calls[1].source, None, "omitted content reads the disk copy");
    assert_eq!(
        calls[2].source.as_deref(),
        Some(&b""[..]),
        "an explicit empty string is an empty document"
    );
}

#[tokio::test]
async fn pdf_unknown_path_is_400() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    for path in ["nonexistent.qmd", "../doc.qmd", "/etc/passwd"] {
        let response = pdf_handler(State(ctx.clone()), pdf_req(path, None, None)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
    }
}

#[tokio::test]
async fn a_broken_document_is_422_with_structured_diagnostics() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    install(FakeSeam {
        fail_parse: true,
        ..Default::default()
    });
    let response = pdf_handler(State(ctx), pdf_req("doc.qmd", None, None)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body: serde_json::Value = serde_json::from_slice(&body_bytes(response).await).unwrap();
    let diagnostics = body["diagnostics"].as_array().expect("diagnostics array");
    assert_eq!(diagnostics.len(), 1, "{body}");
    assert!(
        body.get("error").is_none(),
        "structured, not a message: {body}"
    );
}

#[tokio::test]
async fn the_pdf_route_is_mounted_and_has_an_8mb_body_limit() {
    use tower::ServiceExt;
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    install(FakeSeam::default());
    let post = |uri: &str, content_len: usize| {
        let body = serde_json::json!({ "path": "doc.qmd", "content": "x".repeat(content_len) });
        axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap()
    };
    let app = crate::extend_with_preview(axum::Router::new()).with_state(ctx);
    // Above axum's implicit 2 MB, below the route's 8 MB.
    let response = app
        .clone()
        .oneshot(post("/api/preview/pdf", 3 * 1024 * 1024))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = app
        .clone()
        .oneshot(post("/api/preview/pdf", 9 * 1024 * 1024))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    // The download route shares the limit.
    let big = serde_json::json!({
        "path": "doc.qmd", "format": "typst", "content": "x".repeat(3 * 1024 * 1024)
    });
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/api/preview/render")
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(big.to_string()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

// ---- /api/preview/pdf for the TeX family (plan 8.1) ------------------------

const TEX_DOC: &str = "---\nformat: pdf\n---\n\nHi\n";

#[tokio::test]
async fn a_tex_document_is_rendered_in_place_under_the_latex_pdf_key() {
    let (project, ctx) = build_ctx(&[("doc.qmd", TEX_DOC)]).await;
    let fake = install(FakeSeam::default());
    let response = pdf_handler(State(ctx), pdf_req("doc.qmd", None, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/pdf");
    assert_eq!(&body_bytes(response).await[..4], b"%PDF");

    let calls = fake.calls.lock().unwrap();
    let call = &calls[0];
    assert_eq!(call.format, "pdf", "the document's own TeX format renders");
    assert_eq!(call.requested_artifact, Some(RequestedArtifact::Pdf));
    assert!(call.policy_none && call.has_cancellation && call.has_deadline);
    assert!(!call.output_dir_set, "in place: no output directory (D33)");
    assert!(!call.has_materialize_dir, "no capture directory for TeX");
    assert!(
        call.tex_preview,
        "keep-tex and latex-output-dir are ignored"
    );
    assert_eq!(call.output_dir, root_of(&project));
    drop(calls);
    assert!(
        preview_out_is_empty(&root_of(&project)),
        "no per-request directory is made for TeX"
    );
}

#[tokio::test]
async fn the_tex_family_formats_map_to_their_own_render_format() {
    let fake = install(FakeSeam::default());
    for (declared, rendered) in [("pdf", "pdf"), ("beamer", "beamer")] {
        let doc = format!("---\nformat: {declared}\n---\n\nHi\n");
        let (_project, ctx) = build_ctx(&[("doc.qmd", &doc)]).await;
        let response = pdf_handler(State(ctx), pdf_req("doc.qmd", None, None)).await;
        assert_eq!(response.status(), StatusCode::OK, "{declared}");
        let calls = fake.calls.lock().unwrap();
        let call = calls.last().unwrap();
        assert_eq!(call.format, rendered, "{declared}");
        assert_eq!(call.requested_artifact, Some(RequestedArtifact::Pdf));
    }
}

/// Plan 7.2: the PDF route builds no PDF for `latex`; it answers with a notice and renders nothing.
#[tokio::test]
async fn the_latex_format_gets_a_tex_source_only_notice() {
    let fake = install(FakeSeam::default());
    let (_project, ctx) = build_ctx(&[("doc.qmd", "---\nformat: latex\n---\n\nHi\n")]).await;
    let response = pdf_handler(State(ctx), pdf_req("doc.qmd", None, None)).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["tex_source_only"], true);
    assert!(json["error"].as_str().unwrap().contains("TeX source"));
    assert!(fake.calls.lock().unwrap().is_empty(), "nothing renders");
}

#[tokio::test]
async fn the_route_is_unchanged_for_a_typst_document() {
    let (project, ctx) = build_ctx(&[("doc.qmd", "---\nformat: typst\n---\n\nHi\n")]).await;
    let fake = install(FakeSeam::default());
    let response = pdf_handler(State(ctx), pdf_req("doc.qmd", None, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let calls = fake.calls.lock().unwrap();
    let call = &calls[0];
    assert_eq!(call.format, "typst");
    assert!(call.output_dir_set && call.materialize_is_output && !call.tex_preview);
    assert!(
        call.output_dir
            .starts_with(root_of(&project).join(".quarto/preview-out"))
    );
}

#[tokio::test]
async fn the_intermediates_are_built_beside_the_source_and_the_pdf_is_read_from_there() {
    let (project, ctx) = build_ctx(&[("sub/doc.qmd", TEX_DOC)]).await;
    let root = root_of(&project);
    let seen = Arc::new(Mutex::new(None));
    let seen_in_hook = seen.clone();
    let fake = install(FakeSeam {
        on_render: Some(Box::new(move |input, _| {
            // The render is running: the build happens in the document's directory.
            *seen_in_hook.lock().unwrap() = Some(input.parent().unwrap().to_path_buf());
        })),
        ..Default::default()
    });
    let response = pdf_handler(State(ctx), pdf_req("sub/doc.qmd", None, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        seen.lock().unwrap().as_deref(),
        Some(root.join("sub").as_path())
    );
    assert!(
        root.join("sub/doc.pdf").exists(),
        "the PDF is where q2 render writes it"
    );
    assert_eq!(fake.calls.lock().unwrap()[0].output_dir, root.join("sub"));
}

#[tokio::test]
async fn the_tex_deadline_is_stored_once_and_reaches_every_job() {
    crate::render_helper::set_tex_deadline(Some(Duration::from_secs(7)));
    let (_project, ctx) = build_ctx(&[("doc.qmd", TEX_DOC), ("two.qmd", TEX_DOC)]).await;
    let fake = install(FakeSeam::default());
    for path in ["doc.qmd", "two.qmd"] {
        let response = pdf_handler(State(ctx.clone()), pdf_req(path, None, None)).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let calls = fake.calls.lock().unwrap();
    assert!(
        calls
            .iter()
            .all(|c| c.tex_deadline == Some(Duration::from_secs(7)))
    );
}

#[tokio::test]
async fn no_tex_deadline_when_the_setting_is_zero() {
    crate::render_helper::set_tex_deadline(None);
    let (_project, ctx) = build_ctx(&[("doc.qmd", TEX_DOC)]).await;
    let fake = install(FakeSeam::default());
    pdf_handler(State(ctx), pdf_req("doc.qmd", None, None)).await;
    assert_eq!(fake.calls.lock().unwrap()[0].tex_deadline, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tex_request_waiting_for_the_compile_lock_leaves_when_superseded() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", TEX_DOC)]).await;
    let holder = quarto_core::stage::stages::CompileLock::global()
        .acquire(&quarto_core::stage::Cancellation::new(), || {})
        .unwrap();
    let fake = install(FakeSeam {
        take_compile_lock: true,
        ..Default::default()
    });
    let a = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some(TEX_DOC), None),
    ));
    wait_until("the first render to queue for the lock", || {
        fake.started.load(Ordering::SeqCst) == 1
    })
    .await;
    let b = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some(TEX_DOC), None),
    ));
    // The old request leaves the queue at once, while another build still holds the lock.
    let a = tokio::time::timeout(Duration::from_secs(10), a)
        .await
        .expect("the queued request must leave promptly")
        .unwrap();
    assert_eq!(a.status(), StatusCode::CONFLICT);
    drop(holder);
    assert_eq!(b.await.unwrap().status(), StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_supersede_during_an_install_lets_it_finish_and_the_old_request_still_answers_409() {
    // The fake ignores the cancellation, as plan 6.7's shielded install does: the old render
    // runs to its end, and its result is still discarded as superseded.
    let (_project, ctx) = build_ctx(&[("doc.qmd", TEX_DOC)]).await;
    let fake = install(FakeSeam {
        hold_calls: 1,
        ignore_cancel: true,
        ..Default::default()
    });
    let a = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("a"), None),
    ));
    wait_until("the install to start", || {
        fake.started.load(Ordering::SeqCst) == 1
    })
    .await;
    let b = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("b"), None),
    ));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        fake.started.load(Ordering::SeqCst),
        1,
        "the new render waits"
    );
    fake.release.store(true, Ordering::SeqCst);
    assert_eq!(a.await.unwrap().status(), StatusCode::CONFLICT);
    assert_eq!(b.await.unwrap().status(), StatusCode::OK);
}

// ---- supersede ------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_request_supersedes_the_running_render() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    let fake = install(FakeSeam {
        hold_calls: 1,
        ..Default::default()
    });
    let a = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("a"), None),
    ));
    wait_until("the first render to start", || {
        fake.started.load(Ordering::SeqCst) == 1
    })
    .await;
    let b = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("b"), None),
    ));

    let a = a.await.unwrap();
    assert_eq!(a.status(), StatusCode::CONFLICT);
    let body: serde_json::Value = serde_json::from_slice(&body_bytes(a).await).unwrap();
    assert_eq!(body, serde_json::json!({ "superseded": true }));
    let b = b.await.unwrap();
    assert_eq!(b.status(), StatusCode::OK);
    assert_eq!(fake.started.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_replaced_while_waiting_never_renders() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    // The first render ignores its cancellation, so the slot stays held.
    let fake = install(FakeSeam {
        hold_calls: 1,
        ignore_cancel: true,
        ..Default::default()
    });
    let a = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("a"), None),
    ));
    wait_until("the first render to start", || {
        fake.started.load(Ordering::SeqCst) == 1
    })
    .await;
    let b = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("b"), None),
    ));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let c = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("c"), None),
    ));

    // B is told at once, while A still holds the slot.
    let b = tokio::time::timeout(Duration::from_secs(5), b)
        .await
        .expect("a replaced waiter answers without waiting for the running render")
        .unwrap();
    assert_eq!(b.status(), StatusCode::CONFLICT);

    fake.release.store(true, Ordering::SeqCst);
    assert_eq!(a.await.unwrap().status(), StatusCode::CONFLICT);
    assert_eq!(c.await.unwrap().status(), StatusCode::OK);
    let calls = fake.calls.lock().unwrap();
    let sources: Vec<_> = calls.iter().map(|c| c.source.clone().unwrap()).collect();
    assert_eq!(
        sources,
        vec![b"a".to_vec(), b"c".to_vec()],
        "B never rendered"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn different_paths_do_not_supersede_each_other() {
    let (_project, ctx) = build_ctx(&[("a.qmd", "a\n"), ("b.qmd", "b\n")]).await;
    let fake = install(FakeSeam {
        hold_calls: 1,
        ignore_cancel: true,
        ..Default::default()
    });
    let a = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("a.qmd", None, None),
    ));
    wait_until("the first render to start", || {
        fake.started.load(Ordering::SeqCst) == 1
    })
    .await;
    let b = pdf_handler(State(ctx.clone()), pdf_req("b.qmd", None, None)).await;
    assert_eq!(b.status(), StatusCode::OK, "b renders while a is held");
    fake.release.store(true, Ordering::SeqCst);
    assert_eq!(a.await.unwrap().status(), StatusCode::OK);
}

// ---- /api/preview/render --------------------------------------------------

#[tokio::test]
async fn the_download_keys_map_to_formats_and_requested_artifacts() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    let fake = install(FakeSeam::default());
    let mut seen = Vec::new();
    for key in ["typst", "typst-pdf", "odt", "docx"] {
        let response =
            render_handler(State(ctx.clone()), render_req("doc.qmd", key, None, None)).await;
        assert_eq!(response.status(), StatusCode::OK, "{key}");
        let disposition = response.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .to_string();
        let mime = response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .to_string();
        seen.push((key, disposition, mime));
    }
    assert!(seen[0].1.contains("filename=\"doc.typ\""), "{:?}", seen[0]);
    assert_eq!(seen[0].2, "text/plain");
    assert!(seen[1].1.contains("filename=\"doc.pdf\""), "{:?}", seen[1]);
    assert_eq!(seen[1].2, "application/pdf");
    assert!(seen[2].1.contains("filename=\"doc.odt\""), "{:?}", seen[2]);
    assert_eq!(seen[2].2, "application/vnd.oasis.opendocument.text");

    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls[0].requested_artifact, Some(RequestedArtifact::Source));
    assert_eq!(calls[0].format, "typst");
    assert_eq!(calls[1].requested_artifact, Some(RequestedArtifact::Pdf));
    assert_eq!(calls[1].format, "typst");
    assert_eq!(calls[2].requested_artifact, None);
    assert_eq!(calls[2].format, "odt");
}

#[tokio::test]
async fn unknown_and_preview_formats_are_400() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    install(FakeSeam::default());
    for key in ["html", "bogus", "pdf"] {
        let response =
            render_handler(State(ctx.clone()), render_req("doc.qmd", key, None, None)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{key}");
    }
}

#[tokio::test]
async fn the_attribution_payload_reaches_the_render() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    let fake = install(FakeSeam::default());
    let mut request = render_req("doc.qmd", "docx", None, None);
    request.0.attribution_json = Some(r#"{"runs":[],"identities":{}}"#.to_string());
    let response = render_handler(State(ctx), request).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        fake.calls.lock().unwrap()[0].attribution.as_deref(),
        Some(r#"{"runs":[],"identities":{}}"#)
    );
}

// ---- captures (E10) -------------------------------------------------------

fn capture(input: &str) -> EngineCapture {
    EngineCapture {
        engine_name: "r".to_string(),
        input_qmd: input.to_string(),
        result: serde_json::json!({ "markdown": input }),
        files: vec![CaptureFile {
            path: "plot.png".to_string(),
            contents_base64: base64::engine::general_purpose::STANDARD.encode(b"png"),
        }],
        record: None,
    }
}

async fn record(ctx: &SharedContext, path: &str, captures: &[EngineCapture]) {
    let id = crate::capture_driver::write_capture_doc(
        ctx,
        path,
        &quarto_core::engine::preview_record::CaptureRun {
            captures: captures.to_vec(),
            record: None,
        },
    )
    .await
    .expect("capture doc");
    ctx.index()
        .set_capture(
            path,
            &CaptureRef {
                capture_doc_id: id,
                staleness: None,
                state: Some(CaptureState::Idle),
                last_error: None,
            },
        )
        .unwrap();
}

#[tokio::test]
async fn captures_come_from_the_sidecar_entry_of_the_requested_path_only() {
    let (_project, ctx) = build_ctx(&[("a.qmd", "a\n"), ("b.qmd", "b\n")]).await;
    record(&ctx, "a.qmd", &[capture("a\n"), capture("a2\n")]).await;
    let fake = install(FakeSeam::default());
    for path in ["a.qmd", "b.qmd"] {
        let response = pdf_handler(State(ctx.clone()), pdf_req(path, None, None)).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls[0].captures, 2, "a.qmd has its sidecar entry");
    assert_eq!(calls[1].captures, 0, "b.qmd must not use a.qmd's captures");
}

// ---- scope (E11) ----------------------------------------------------------

fn codes(response: &Response) -> String {
    decoded_header(response, "x-q2-diagnostics").unwrap_or_default()
}

#[tokio::test]
async fn chapter_scope_renders_the_chapter_alone_and_a_non_member_renders_as_a_page() {
    let (_project, ctx) = build_ctx(BOOK).await;
    let fake = install(FakeSeam::default());

    let response = pdf_handler(
        State(ctx.clone()),
        pdf_req("one.qmd", None, scope_metadata("chapter")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!codes(&response).contains("Q-5-41"));

    // Asking for the chapter of a non-member is just that page, with the
    // info notice (it states a fact about the output, not about the request).
    let response = pdf_handler(
        State(ctx.clone()),
        pdf_req("other.qmd", None, scope_metadata("chapter")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(codes(&response).contains("Q-5-41"), "{}", codes(&response));

    // Nothing chosen: the non-member is delivered standalone with the notice.
    let response = pdf_handler(State(ctx.clone()), pdf_req("other.qmd", None, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(codes(&response).contains("Q-5-41"), "{}", codes(&response));

    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls[0].kind, "chapter");
    assert_eq!(calls[1].kind, "document");
    assert_eq!(calls[2].kind, "document");
}

#[tokio::test]
async fn a_book_seam_without_downloads_answers_501() {
    struct Nothing;
    impl BookDownload for Nothing {
        fn render(
            &self,
            _req: BookDownloadRequest,
        ) -> Result<BookDownloadOutput, BookDownloadError> {
            Err(BookDownloadError::Unavailable(
                "book downloads are not available in this build".to_string(),
            ))
        }
    }
    let (_project, ctx) = build_ctx(BOOK).await;
    install(FakeSeam::default());
    set_book_download(Some(Arc::new(Nothing)));
    // A member that asks for the book consolidates it (nothing chosen is the
    // chapter: the page is the target).
    let response = pdf_handler(State(ctx), pdf_req("one.qmd", None, scope_metadata("book"))).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let body: serde_json::Value = serde_json::from_slice(&body_bytes(response).await).unwrap();
    assert_eq!(
        body["error"],
        "book downloads are not available in this build"
    );
}

#[tokio::test]
async fn a_book_request_reaches_the_book_seam_with_every_capture() {
    struct Recorder(
        Mutex<
            Option<(
                PathBuf,
                PathBuf,
                PathBuf,
                String,
                Option<RequestedArtifact>,
                Vec<String>,
            )>,
        >,
    );
    impl BookDownload for Arc<Recorder> {
        fn render(
            &self,
            req: BookDownloadRequest,
        ) -> Result<BookDownloadOutput, BookDownloadError> {
            let mut keys: Vec<String> = req.captures.keys().cloned().collect();
            keys.sort();
            assert!(req.request_dir.is_dir());
            *self.0.lock().unwrap() = Some((
                req.path.clone(),
                req.request_dir.clone(),
                req.hub_root.clone(),
                req.format.clone(),
                req.requested_artifact,
                keys,
            ));
            let file = req.request_dir.join("book.pdf");
            std::fs::write(&file, b"%PDF-book").unwrap();
            Ok(BookDownloadOutput {
                file,
                chapters: 2,
                unexecuted_cells: 4,
                diagnostics: Vec::new(),
            })
        }
    }
    let (project, ctx) = build_ctx(BOOK).await;
    record(&ctx, "one.qmd", &[capture("one\n")]).await;
    install(FakeSeam::default());
    let recorder = Arc::new(Recorder(Mutex::new(None)));
    set_book_download(Some(Arc::new(recorder.clone())));

    let response = render_handler(
        State(ctx),
        render_req("one.qmd", "typst-pdf", None, scope_metadata("book")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        decoded_header(&response, "x-q2-stats").as_deref(),
        Some(r#"{"book":{"chapters":2,"scope":"book"},"unexecuted_cells":4}"#)
    );
    assert_eq!(body_bytes(response).await, b"%PDF-book");

    let root = root_of(&project);
    let (path, request_dir, hub_root, format, target, keys) =
        recorder.0.lock().unwrap().clone().expect("the seam ran");
    assert_eq!(path, root.join("one.qmd"));
    assert!(request_dir.starts_with(root.join(".quarto/preview-out")));
    assert_eq!(hub_root, root);
    assert_eq!(format, "typst-pdf");
    assert_eq!(target, Some(RequestedArtifact::Pdf));
    assert_eq!(keys, vec!["one.qmd".to_string()]);
    assert!(preview_out_is_empty(&root));
}

/// Plan 4.1: a docx request with `book` scope on a chapter reaches the whole-book seam and
/// carries no `Q-5-42` notice (before plan 3.1 it rendered the chapter with that notice).
#[tokio::test]
async fn a_docx_book_request_reaches_the_book_seam_without_a_notice() {
    struct Recorder(Mutex<Option<(String, PathBuf)>>);
    impl BookDownload for Arc<Recorder> {
        fn render(
            &self,
            req: BookDownloadRequest,
        ) -> Result<BookDownloadOutput, BookDownloadError> {
            *self.0.lock().unwrap() = Some((req.format.clone(), req.path.clone()));
            let file = req.request_dir.join("book.docx");
            std::fs::write(&file, b"PK-book").unwrap();
            Ok(BookDownloadOutput {
                file,
                chapters: 2,
                unexecuted_cells: 0,
                diagnostics: Vec::new(),
            })
        }
    }
    let (project, ctx) = build_ctx(BOOK).await;
    let fake = install(FakeSeam::default());
    let recorder = Arc::new(Recorder(Mutex::new(None)));
    set_book_download(Some(Arc::new(recorder.clone())));

    let response = render_handler(
        State(ctx),
        render_req("one.qmd", "docx", None, scope_metadata("book")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!codes(&response).contains("Q-5-42"), "{}", codes(&response));
    assert_eq!(body_bytes(response).await, b"PK-book");
    let (format, path) = recorder
        .0
        .lock()
        .unwrap()
        .clone()
        .expect("the book seam ran");
    assert_eq!(format, "docx");
    assert_eq!(path, root_of(&project).join("one.qmd"));
    assert!(fake.calls.lock().unwrap().is_empty(), "no chapter render");
}

#[tokio::test]
async fn an_explicit_scope_for_a_page_format_is_ignored_with_a_notice() {
    let (_project, ctx) = build_ctx(BOOK).await;
    let fake = install(FakeSeam::default());

    let response = render_handler(
        State(ctx.clone()),
        render_req("one.qmd", "pptx", None, scope_metadata("book")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(codes(&response).contains("Q-5-42"), "{}", codes(&response));

    let response = render_handler(State(ctx), render_req("one.qmd", "pptx", None, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        !codes(&response).contains("Q-5-42"),
        "an absent scope is silent"
    );

    let calls = fake.calls.lock().unwrap();
    assert!(calls.iter().all(|c| c.kind == "chapter"), "{calls:?}");
}

#[test]
fn the_route_contract_constants() {
    assert_eq!(crate::render_helper::BODY_LIMIT, 8 * 1024 * 1024);
    assert_eq!(
        crate::render_helper::CHILD_DEADLINE,
        Duration::from_secs(120)
    );
}

// ---- the render overlay (FR12) ---------------------------------------------

fn job_with_metadata(
    root: &Path,
    path: &str,
    format_key: &str,
    metadata: Option<serde_json::Value>,
) -> RenderJob {
    RenderJob {
        abs_path: root.join(path),
        format_key: format_key.to_string(),
        content: None,
        metadata,
        attribution_json: None,
        captures: Default::default(),
        all_captures: Default::default(),
        hub_root: root.to_path_buf(),
        cancellation: quarto_core::stage::Cancellation::new(),
        slot_key: None,
    }
}

/// OPR-6: under `--share` both render routes (the PDF pane and the downloads) hand the render the
/// host's list as a ceiling, whatever the request's `metadata` says; without `--share` there is
/// no ceiling and the request metadata is an ordinary override.
#[tokio::test]
async fn the_render_routes_pass_the_share_ceiling_to_the_render() {
    use quarto_core::record::{RecordSource as S, RecordSources};
    let (_project, ctx) = build_ctx(BOOK).await;
    let fake = install(FakeSeam::default());
    let guest = Some(serde_json::json!({"execute": {"record-sources": "positron"}}));

    // No `--share`: no ceiling.
    let r = pdf_handler(
        State(ctx.clone()),
        pdf_req("other.qmd", None, guest.clone()),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    // `--share` with the host's list `cache,q2`.
    crate::render_helper::set_record_sources_ceiling(Some(RecordSources::new(vec![
        S::Cache,
        S::Q2,
    ])));
    let r = pdf_handler(
        State(ctx.clone()),
        pdf_req("other.qmd", None, guest.clone()),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    let r = render_handler(
        State(ctx),
        render_req("other.qmd", "docx", None, guest.clone()),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    crate::render_helper::set_record_sources_ceiling(None);

    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls[0].record_sources_ceiling, None);
    let host = Some(RecordSources::new(vec![S::Cache, S::Q2]));
    assert_eq!(calls[1].record_sources_ceiling, host);
    assert_eq!(calls[2].record_sources_ceiling, host);
    // The request's own metadata still reaches the runtime layer (the reader ignores that
    // layer under a ceiling).
    assert_eq!(calls[1].runtime_metadata, guest);
}

#[tokio::test]
async fn render_blocking_hands_the_seam_a_runtime_carrying_the_job_metadata() {
    let (project, _ctx) = build_ctx(BOOK).await;
    let root = root_of(&project);
    let fake = install(FakeSeam::default());
    let metadata = serde_json::json!({"title": "X", "format": {"typst": {"toc": true}}});

    // A page render (a non-member, so the document path) and a chapter render.
    let chapter_metadata = serde_json::json!({
        "title": "X",
        "format": {"typst": {"toc": true}},
        "book-scope": "chapter",
    });
    for (path, sent) in [
        ("other.qmd", metadata.clone()),
        ("one.qmd", chapter_metadata.clone()),
    ] {
        let job = job_with_metadata(&root, path, "typst-pdf", Some(sent));
        let outcome = tokio::task::spawn_blocking(move || render_blocking(job))
            .await
            .unwrap();
        assert!(matches!(outcome, RenderOutcome::Ok(_)), "{path}");
    }
    // And one with no metadata: the seam's runtime has none.
    let job = job_with_metadata(&root, "other.qmd", "typst-pdf", None);
    tokio::task::spawn_blocking(move || render_blocking(job))
        .await
        .unwrap();

    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls[0].kind, "document");
    assert_eq!(calls[0].runtime_metadata.as_ref(), Some(&metadata));
    assert_eq!(calls[1].kind, "chapter");
    assert_eq!(calls[1].runtime_metadata.as_ref(), Some(&chapter_metadata));
    assert_eq!(calls[2].runtime_metadata, None);
}

#[tokio::test]
async fn render_blocking_passes_the_job_metadata_to_the_book_download() {
    struct Recorder(Mutex<Option<serde_json::Value>>);
    impl BookDownload for Arc<Recorder> {
        fn render(
            &self,
            req: BookDownloadRequest,
        ) -> Result<BookDownloadOutput, BookDownloadError> {
            *self.0.lock().unwrap() = req.metadata.clone();
            let file = req.request_dir.join("book.pdf");
            std::fs::write(&file, b"%PDF-book").unwrap();
            Ok(BookDownloadOutput {
                file,
                chapters: 2,
                unexecuted_cells: 0,
                diagnostics: Vec::new(),
            })
        }
    }
    let (project, _ctx) = build_ctx(BOOK).await;
    let root = root_of(&project);
    install(FakeSeam::default());
    let recorder = Arc::new(Recorder(Mutex::new(None)));
    set_book_download(Some(Arc::new(recorder.clone())));
    let metadata = serde_json::json!({"title": "Whole book", "book-scope": "book"});

    let job = job_with_metadata(&root, "one.qmd", "typst-pdf", Some(metadata.clone()));
    let outcome = tokio::task::spawn_blocking(move || render_blocking(job))
        .await
        .unwrap();
    assert!(matches!(outcome, RenderOutcome::Ok(_)));
    assert_eq!(recorder.0.lock().unwrap().clone(), Some(metadata));
}

// ---- the wire: `metadata` replaces `scope` (F4) ------------------------------

/// A book-download seam that records the request and writes a tiny file.
struct BookRecorder(Mutex<Vec<BookDownloadRequest>>);

impl BookDownload for Arc<BookRecorder> {
    fn render(&self, req: BookDownloadRequest) -> Result<BookDownloadOutput, BookDownloadError> {
        let file = req.request_dir.join("book.pdf");
        std::fs::write(&file, b"%PDF-book").unwrap();
        self.0.lock().unwrap().push(req);
        Ok(BookDownloadOutput {
            file,
            chapters: 2,
            unexecuted_cells: 0,
            diagnostics: Vec::new(),
        })
    }
}

fn install_book_recorder() -> Arc<BookRecorder> {
    let recorder = Arc::new(BookRecorder(Mutex::new(Vec::new())));
    set_book_download(Some(Arc::new(recorder.clone())));
    recorder
}

/// Plan 7.3 (G6): a book whose format is an extension's Typst format downloads as that format,
/// not as bare `typst`.
#[tokio::test]
async fn a_book_download_carries_the_extension_format_key() {
    let (_project, ctx) = build_ctx(&[
        (
            "_quarto.yml",
            "project:\n  type: book\nformat: acme-typst\nbook:\n  title: B\n  chapters:\n    - index.qmd\n    - one.qmd\n",
        ),
        // The extension must be installed: an uninstalled name is not an extension format
        // (plan 3.3).
        (
            "_extensions/acme/_extension.yml",
            "title: Acme\ncontributes:\n  formats:\n    typst:\n      output-ext: pdf\n",
        ),
        BOOK[1],
        BOOK[2],
    ])
    .await;
    install(FakeSeam::default());
    let recorder = install_book_recorder();

    let response = render_handler(
        State(ctx),
        render_req("one.qmd", "typst-pdf", None, scope_metadata("book")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let requests = recorder.0.lock().unwrap();
    assert_eq!(requests.len(), 1, "the book branch ran");
    assert_eq!(requests[0].format, "acme-typst");
    assert_eq!(requests[0].requested_artifact, Some(RequestedArtifact::Pdf));
}

#[tokio::test]
async fn a_book_scope_present_only_in_the_editor_buffer_is_honoured() {
    let (_project, ctx) = build_ctx(BOOK).await;
    let fake = install(FakeSeam::default());
    let recorder = install_book_recorder();

    // The disk copy of one.qmd says nothing about the scope; the buffer asks
    // for the book, so the book branch runs.
    let buffer = "---\ntitle: One\nbook-scope: book\n---\n\nEdited.\n";
    let response = pdf_handler(State(ctx.clone()), pdf_req("one.qmd", Some(buffer), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(recorder.0.lock().unwrap().len(), 1, "the book branch ran");
    assert_eq!(
        recorder.0.lock().unwrap()[0].content.as_deref(),
        Some(buffer)
    );
    assert!(fake.calls.lock().unwrap().is_empty());

    // Without the buffer's key the same page is its chapter.
    let response = pdf_handler(State(ctx), pdf_req("one.qmd", Some("one\n"), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(recorder.0.lock().unwrap().len(), 1);
    assert_eq!(fake.calls.lock().unwrap()[0].kind, "chapter");
}

#[tokio::test]
async fn an_explicit_chapter_beats_a_document_book_scope() {
    // The PDF pane sends `chapter`; a document's own `book-scope: book` must
    // not turn the preview into a book.
    let (_project, ctx) = build_ctx(&[
        BOOK[0],
        BOOK[1],
        (
            "one.qmd",
            "---\ntitle: One\nbook-scope: book\n---\n\nOne.\n",
        ),
    ])
    .await;
    let fake = install(FakeSeam::default());
    let recorder = install_book_recorder();

    let response = pdf_handler(
        State(ctx),
        pdf_req("one.qmd", None, scope_metadata("chapter")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(recorder.0.lock().unwrap().is_empty());
    assert_eq!(fake.calls.lock().unwrap()[0].kind, "chapter");
}

#[tokio::test]
async fn a_non_object_metadata_is_a_400_on_both_routes() {
    let (_project, ctx) = build_ctx(BOOK).await;
    install(FakeSeam::default());
    for bad in [
        serde_json::json!("chapter"),
        serde_json::json!([1]),
        serde_json::json!(3),
    ] {
        let response = pdf_handler(
            State(ctx.clone()),
            pdf_req("one.qmd", None, Some(bad.clone())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
        let response = render_handler(
            State(ctx.clone()),
            render_req("one.qmd", "docx", None, Some(bad.clone())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test]
async fn a_stale_scope_field_is_ignored_and_deserialises() {
    // No body denies unknown fields: a stale client's `scope` parses (into
    // `extra`, where it is logged at debug level) and the render proceeds.
    let body: PdfRequest =
        serde_json::from_str(r#"{"path":"one.qmd","scope":"chapter","attributionJson":null}"#)
            .unwrap();
    assert_eq!(body.metadata, None);
    assert_eq!(body.extra.get("scope"), Some(&serde_json::json!("chapter")));
    let body: RenderRequest =
        serde_json::from_str(r#"{"path":"one.qmd","format":"docx","scope":"book"}"#).unwrap();
    assert_eq!(body.extra.get("scope"), Some(&serde_json::json!("book")));
}

#[test]
fn the_captures_pre_gate_reads_the_requests_book_scope() {
    let chapter = serde_json::json!({ "book-scope": "chapter" });
    let book = serde_json::json!({ "book-scope": "book" });
    let other = serde_json::json!({ "title": "T" });
    for key in ["typst-pdf", "typst", "epub", "docx"] {
        // The PDF pane's explicit chapter does not load every capture ...
        assert!(!may_render_book(key, Some(&chapter)), "{key} chapter");
        // ... an explicit book does, and so does a request with no
        // `book-scope` (a document, directory or project layer may ask for
        // the book, which this side cannot see).
        assert!(may_render_book(key, Some(&book)), "{key} book");
        assert!(may_render_book(key, Some(&other)), "{key} other");
        assert!(may_render_book(key, None), "{key} none");
    }
    // A format with no whole-book output never loads them.
    for key in ["pptx", "odt"] {
        assert!(!may_render_book(key, None), "{key}");
        assert!(!may_render_book(key, Some(&book)), "{key}");
    }
    // An invalid value is not an explicit chapter: the resolver reports it.
    let bad = serde_json::json!({ "book-scope": "none" });
    assert!(may_render_book("typst-pdf", Some(&bad)));
}

#[tokio::test]
async fn a_request_with_no_book_scope_on_a_consolidating_format_loads_every_capture() {
    // The project layer asks for the book; the request says nothing. The
    // captures of every chapter must reach the book seam.
    let (_project, ctx) = build_ctx(&[
        (
            "_quarto.yml",
            "project:\n  type: book\nbook-scope: book\nbook:\n  title: B\n  chapters:\n    - index.qmd\n    - one.qmd\n",
        ),
        BOOK[1],
        BOOK[2],
    ])
    .await;
    record(&ctx, "one.qmd", &[capture("one\n")]).await;
    install(FakeSeam::default());
    let recorder = install_book_recorder();

    let response = render_handler(State(ctx), render_req("one.qmd", "typst-pdf", None, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let requests = recorder.0.lock().unwrap();
    assert_eq!(requests.len(), 1, "the project's book-scope: book applies");
    let keys: Vec<_> = requests[0].captures.keys().cloned().collect();
    assert_eq!(keys, vec!["one.qmd".to_string()]);
}

// ---- /api/preview/status (plan 8.3) ------------------------------------------

use crate::pdf_preview::{StatusQuery, status_handler};
use quarto_core::stage::stages::{TexEvent, TexProgress};

async fn status_of(ctx: &SharedContext, path: &str) -> (StatusCode, serde_json::Value) {
    let response = status_handler(
        State(ctx.clone()),
        axum::extract::Query(StatusQuery {
            path: path.to_string(),
        }),
    )
    .await;
    let status = response.status();
    let body = body_bytes(response).await;
    let json = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, json)
}

async fn wait_for_status(
    ctx: &SharedContext,
    what: &str,
    want: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    for _ in 0..1000 {
        let (_, body) = status_of(ctx, "doc.qmd").await;
        if want(&body) {
            return body;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out waiting for status {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_snapshot_advances_through_the_compile_stages_and_clears_when_the_render_ends() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", TEX_DOC)]).await;
    let fake = install(FakeSeam {
        hold_calls: 1,
        script: vec![
            TexProgress::Event(TexEvent::InstallingPackage {
                name: "booktabs".into(),
                index: 1,
                of: 2,
            }),
            TexProgress::Event(TexEvent::RunningEngine { run: 1 }),
        ],
        ..Default::default()
    });
    assert_eq!(
        status_of(&ctx, "doc.qmd").await.1,
        serde_json::json!({"state": "idle"}),
        "before any render"
    );
    let a = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", None, None),
    ));
    wait_until("the render to start", || {
        fake.started.load(Ordering::SeqCst) == 1
    })
    .await;
    let (code, body) = status_of(&ctx, "doc.qmd").await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        body,
        serde_json::json!({"state": "running"}),
        "no event yet: progress is absent"
    );
    fake.permits.store(1, Ordering::SeqCst);
    let body = wait_for_status(&ctx, "the first event", |b| b.get("progress").is_some()).await;
    assert_eq!(body["state"], "running");
    assert_eq!(
        body["progress"],
        serde_json::json!({"event": "installing_package", "name": "booktabs", "index": 1, "of": 2})
    );
    fake.permits.store(2, Ordering::SeqCst);
    let body = wait_for_status(&ctx, "the second event", |b| {
        b["progress"]["event"] == "running_engine"
    })
    .await;
    assert_eq!(body["progress"]["run"], 1);
    fake.release.store(true, Ordering::SeqCst);
    assert_eq!(a.await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        status_of(&ctx, "doc.qmd").await.1,
        serde_json::json!({"state": "idle"}),
        "a finished render leaves nothing behind"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_render_queued_behind_another_tex_build_reports_queued_until_it_gets_the_lock() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", TEX_DOC)]).await;
    let holder = quarto_core::stage::stages::CompileLock::global()
        .acquire(&quarto_core::stage::Cancellation::new(), || {})
        .unwrap();
    let fake = install(FakeSeam {
        take_compile_lock: true,
        hold_calls: 1,
        ..Default::default()
    });
    let a = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", None, None),
    ));
    let body = wait_for_status(&ctx, "queued", |b| b["state"] == "queued").await;
    assert_eq!(
        body,
        serde_json::json!({"state": "queued", "reason": "other-build"})
    );
    drop(holder);
    let body = wait_for_status(&ctx, "running", |b| b["state"] == "running").await;
    assert!(body.get("reason").is_none(), "{body}");
    fake.release.store(true, Ordering::SeqCst);
    assert_eq!(a.await.unwrap().status(), StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_parked_behind_the_previous_render_of_its_path_reports_queued() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", TEX_DOC)]).await;
    // The first render ignores the cancellation, so it is still running when the second parks.
    let fake = install(FakeSeam {
        hold_calls: 1,
        ignore_cancel: true,
        ..Default::default()
    });
    let a = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("a"), None),
    ));
    wait_until("the first render to start", || {
        fake.started.load(Ordering::SeqCst) == 1
    })
    .await;
    assert_eq!(status_of(&ctx, "doc.qmd").await.1["state"], "running");
    let b = tokio::spawn(pdf_handler(
        State(ctx.clone()),
        pdf_req("doc.qmd", Some("b"), None),
    ));
    let body = wait_for_status(&ctx, "queued", |b| b["state"] == "queued").await;
    assert_eq!(
        body,
        serde_json::json!({"state": "queued", "reason": "previous-render"})
    );
    fake.release.store(true, Ordering::SeqCst);
    assert_eq!(a.await.unwrap().status(), StatusCode::CONFLICT);
    assert_eq!(b.await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        status_of(&ctx, "doc.qmd").await.1,
        serde_json::json!({"state": "idle"})
    );
}

#[tokio::test]
async fn the_status_of_a_path_the_index_does_not_know_is_400_like_the_pdf_route() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    for path in ["nonexistent.qmd", "../doc.qmd", "/etc/passwd"] {
        assert_eq!(
            status_of(&ctx, path).await.0,
            StatusCode::BAD_REQUEST,
            "{path}"
        );
    }
}

#[tokio::test]
async fn a_known_path_with_no_render_is_idle() {
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n"), ("other.qmd", "x\n")]).await;
    install(FakeSeam::default());
    pdf_handler(State(ctx.clone()), pdf_req("doc.qmd", None, None)).await;
    for path in ["doc.qmd", "other.qmd"] {
        assert_eq!(
            status_of(&ctx, path).await,
            (StatusCode::OK, serde_json::json!({"state": "idle"})),
            "{path}"
        );
    }
}

#[tokio::test]
async fn the_status_route_is_mounted_as_a_get() {
    use tower::ServiceExt;
    let (_project, ctx) = build_ctx(&[("doc.qmd", "hi\n")]).await;
    let app = crate::extend_with_preview(axum::Router::new()).with_state(ctx);
    let request = axum::http::Request::builder()
        .uri("/api/preview/status?path=doc.qmd")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&body_bytes(response).await).unwrap();
    assert_eq!(body, serde_json::json!({"state": "idle"}));
}

// ---- the shared-session TeX policy (plan 8.4) ------------------------------

mod host_tex_policy {
    use super::*;
    use crate::host_tex::{HostTexPolicy, set_host_tex_policy};
    use quarto_core::stage::stages::{HostTexSettings, TexPolicy};
    use serde_json::json;

    async fn render_tex(
        files: &[(&str, &str)],
        metadata: Option<serde_json::Value>,
    ) -> (Arc<FakeSeam>, crate::render_helper::RenderedFile) {
        let (project, _ctx) = build_ctx(files).await;
        let root = root_of(&project);
        let fake = install(FakeSeam::default());
        let job = job_with_metadata(&root, "doc.qmd", "latex-pdf", metadata);
        let outcome = tokio::task::spawn_blocking(move || render_blocking(job))
            .await
            .unwrap();
        let RenderOutcome::Ok(file) = outcome else {
            panic!("the render must succeed")
        };
        drop(project);
        (fake, file)
    }

    fn warnings_text(file: &crate::render_helper::RenderedFile) -> String {
        serde_json::to_string(&file.warnings).unwrap()
    }

    #[tokio::test]
    async fn forged_request_keys_are_ignored_at_the_top_level_and_under_format() {
        set_host_tex_policy(HostTexPolicy::from_overlay(None, true));
        let forged = json!({
            "title": "T",
            "latex-auto-install": true,
            "pdf-engine-opts": ["--shell-escape"],
            "latex-makeindex": "evil",
            "latex-input-paths": ["/etc"],
            "format": {"pdf": {"latex-tlmgr-opts": ["--repository=x"], "toc": true}},
        });
        let (fake, _) = render_tex(&[("doc.qmd", TEX_DOC)], Some(forged)).await;
        let calls = fake.calls.lock().unwrap();
        assert_eq!(
            calls[0].runtime_metadata,
            Some(json!({"title": "T", "format": {"pdf": {"toc": true}}}))
        );
    }

    #[tokio::test]
    async fn a_host_value_is_honored_in_every_ui_because_the_server_injects_it() {
        let host = json!({"latex-auto-install": true, "pdf-engine-opts": ["-x"]});
        set_host_tex_policy(HostTexPolicy::from_overlay(Some(&host), false));
        // The editor sends no metadata; the viewer sends the host's own -M back.
        let (fake, _) = render_tex(&[("doc.qmd", TEX_DOC)], None).await;
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls[0].runtime_metadata, Some(host));
    }

    #[tokio::test]
    async fn a_non_shared_session_leaves_the_document_and_project_layers_alone() {
        set_host_tex_policy(HostTexPolicy::from_overlay(None, false));
        let doc = "---\nformat: pdf\nlatex-auto-install: true\n---\n\nHi\n";
        let files = [
            (
                "_quarto.yml",
                "project:\n  type: default\nlatex-input-paths: [x]\n",
            ),
            ("doc.qmd", doc),
        ];
        let (fake, file) = render_tex(&files, None).await;
        assert_eq!(
            fake.calls.lock().unwrap()[0].tex_policy,
            TexPolicy::Permissive
        );
        assert!(
            !warnings_text(&file).contains("shared"),
            "{}",
            warnings_text(&file)
        );
    }

    #[tokio::test]
    async fn a_shared_session_closes_auto_install_unless_the_host_opens_it() {
        set_host_tex_policy(HostTexPolicy::from_overlay(None, true));
        let (fake, _) = render_tex(&[("doc.qmd", TEX_DOC)], None).await;
        assert_eq!(
            fake.calls.lock().unwrap()[0].tex_policy,
            TexPolicy::shared(HostTexSettings::default())
        );
    }

    #[tokio::test]
    async fn the_hosts_auto_install_opt_in_reaches_the_shared_policy() {
        let host = json!({"latex-auto-install": true});
        set_host_tex_policy(HostTexPolicy::from_overlay(Some(&host), true));
        let (fake, _) = render_tex(&[("doc.qmd", TEX_DOC)], None).await;
        let settings = HostTexSettings {
            latex_auto_install: Some(true),
            ..HostTexSettings::default()
        };
        assert_eq!(
            fake.calls.lock().unwrap()[0].tex_policy,
            TexPolicy::shared(settings)
        );
    }

    #[tokio::test]
    async fn guest_document_directory_and_project_values_are_ignored_with_a_notice() {
        set_host_tex_policy(HostTexPolicy::from_overlay(None, true));
        let doc = "---\nformat:\n  pdf:\n    latex-auto-install: true\npdf-engine-opts: [--x]\n---\n\nHi\n";
        let files = [
            (
                "_quarto.yml",
                "project:\n  type: default\nlatex-input-paths: [x]\n",
            ),
            ("_metadata.yml", "latex-tlmgr-opts: [--y]\n"),
            ("doc.qmd", doc),
        ];
        let (_, file) = render_tex(&files, None).await;
        let text = warnings_text(&file);
        for key in [
            "latex-auto-install",
            "pdf-engine-opts",
            "latex-input-paths",
            "latex-tlmgr-opts",
        ] {
            assert!(text.contains(key), "no notice for {key}: {text}");
        }
        for layer in ["document", "_metadata.yml", "_quarto.yml"] {
            assert!(text.contains(layer), "no layer {layer}: {text}");
        }
    }

    #[tokio::test]
    async fn pdf_engine_is_not_gated() {
        // D34 leaves `pdf-engine` open and documents the risk.
        set_host_tex_policy(HostTexPolicy::from_overlay(None, true));
        let doc = "---\nformat: pdf\npdf-engine: latexmk\n---\n\nHi\n";
        let (fake, file) = render_tex(&[("doc.qmd", doc)], None).await;
        assert!(!warnings_text(&file).contains("pdf-engine"));
        assert_eq!(fake.calls.lock().unwrap()[0].runtime_metadata, None);
    }
}
