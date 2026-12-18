//! Pipeline-level tests for `LanguageResolveStage` (localization, bd-llhlzd7p).
//!
//! The stage runs immediately after `metadata-merge`, resolves the document's
//! term table from `lang` + `language:` metadata (+ project-root
//! `_language.yml`), and injects it into `doc.ast.meta` under
//! `quarto.language` — the single transport consumed by transforms
//! (`LanguageTerms::from_meta`) and templates (`$quarto.language.<key>$`).

use std::path::PathBuf;
use std::sync::Arc;

use quarto_core::format::Format;
use quarto_core::language::LanguageTerms;
use quarto_core::pipeline::build_html_pipeline_stages;
use quarto_core::project::{DocumentInfo, ProjectConfig, ProjectContext};
use quarto_core::stage::{
    LoadedSource, Pipeline, PipelineData, PipelineDataKind, PipelineStage, StageContext,
};
use quarto_error_reporting::DiagnosticKind;
use quarto_pandoc_types::ConfigValue;

fn make_context(project_dir: PathBuf, doc_path: PathBuf, is_single_file: bool) -> StageContext {
    let runtime = Arc::new(quarto_system_runtime::NativeRuntime::new());
    let format = Format::html();
    let project = ProjectContext {
        dir: project_dir.clone(),
        config: ProjectConfig::default(),
        is_single_file,
        files: vec![DocumentInfo::from_path(doc_path.clone())],
        output_dir: project_dir,
        ..Default::default()
    };
    let document = DocumentInfo::from_path(doc_path);
    StageContext::new(runtime, format, project, document).expect("stage context")
}

/// Run the html pipeline stages up to and including `language-resolve`,
/// returning the post-stage metadata and the collected diagnostics.
async fn run_through_language_resolve(
    content: &[u8],
    ctx: &mut StageContext,
    doc_path: PathBuf,
) -> ConfigValue {
    let full = build_html_pipeline_stages();
    let pos = full
        .iter()
        .position(|s| s.name() == "language-resolve")
        .expect("language-resolve stage present in html pipeline");
    let head: Vec<Box<dyn PipelineStage>> = full.into_iter().take(pos + 1).collect();
    let pipeline = Pipeline::new(head).expect("head pipeline valid");
    let input = PipelineData::LoadedSource(LoadedSource::new(doc_path, content.to_vec()));
    let out = pipeline.run(input, ctx).await.expect("pipeline runs");
    assert_eq!(out.kind(), PipelineDataKind::DocumentAst);
    out.into_document_ast().unwrap().ast.meta
}

/// Convenience: run in a synthetic cwd-based single-file context.
async fn run_simple(content: &[u8]) -> (ConfigValue, StageContext) {
    let dir = std::env::current_dir().unwrap();
    let doc = dir.join("test.qmd");
    let mut ctx = make_context(dir, doc.clone(), true);
    let meta = run_through_language_resolve(content, &mut ctx, doc).await;
    (meta, ctx)
}

fn quarto_language_term(meta: &ConfigValue, key: &str) -> Option<String> {
    meta.get("quarto")?
        .get("language")?
        .get(key)?
        .as_plain_text()
}

// ── Stage placement ────────────────────────────────────────────────────────

#[test]
fn pipelines_run_language_resolve_right_after_metadata_merge() {
    let stages = build_html_pipeline_stages();
    let names: Vec<&str> = stages.iter().map(|s| s.name()).collect();
    let merge = names
        .iter()
        .position(|n| *n == "metadata-merge")
        .expect("metadata-merge present");
    // Only the authored-metadata checkpoint (bd-xzsnuoqq), which records
    // `meta` before anything derived is added, may sit between the merge
    // and language resolution.
    assert_eq!(
        names.get(merge + 1..merge + 3),
        Some(&["authored-metadata", "language-resolve"][..]),
        "language-resolve must follow metadata-merge and its checkpoint: {names:?}"
    );

    // The former `build_wasm_html_pipeline()` half of this test is gone with
    // that builder (dead code — never had a production caller). It asserted
    // this same invariant against a hand-maintained parallel stage list; the
    // browser has always gone through the shared builder above.
}

// ── Meta injection ─────────────────────────────────────────────────────────

#[tokio::test]
async fn lang_es_injects_spanish_terms_into_meta() {
    let (meta, ctx) = run_simple(b"---\nlang: es\n---\n\nHello.\n").await;
    assert_eq!(
        quarto_language_term(&meta, "callout-note-title").as_deref(),
        Some("Nota")
    );
    assert_eq!(
        quarto_language_term(&meta, "toc-title-document").as_deref(),
        Some("Tabla de contenidos")
    );
    assert!(
        ctx.diagnostics.is_empty(),
        "no diagnostics expected: {:?}",
        ctx.diagnostics
    );
}

#[tokio::test]
async fn no_lang_defaults_to_english_terms() {
    let (meta, _) = run_simple(b"---\ntitle: T\n---\n\nHello.\n").await;
    assert_eq!(
        quarto_language_term(&meta, "callout-note-title").as_deref(),
        Some("Note")
    );
}

#[tokio::test]
async fn from_meta_round_trips_resolved_terms() {
    let (meta, _) = run_simple(b"---\nlang: pt-BR\n---\n\nHello.\n").await;
    let terms = LanguageTerms::from_meta(&meta).expect("quarto.language present");
    assert_eq!(terms.lang(), "pt-BR");
    assert_eq!(terms.get("code-links-title"), Some("Links de código"));
    assert_eq!(terms.crossref_prefix("fig"), Some("Figura"));
}

#[tokio::test]
async fn inline_language_map_overrides_shipped_terms() {
    let src = b"---\nlang: fr\nlanguage:\n  toc-title-document: \"Sommaire\"\n---\n\nBonjour.\n";
    let (meta, ctx) = run_simple(src).await;
    assert_eq!(
        quarto_language_term(&meta, "toc-title-document").as_deref(),
        Some("Sommaire")
    );
    // Untouched keys keep shipped fr values.
    assert_eq!(
        quarto_language_term(&meta, "title-block-published").as_deref(),
        Some("Date de publication")
    );
    assert!(ctx.diagnostics.is_empty());
}

#[tokio::test]
async fn unknown_language_key_warns_through_stage_diagnostics() {
    let src = b"---\nlanguage:\n  my-custom-term: \"Zap\"\n---\n\nHello.\n";
    let (meta, ctx) = run_simple(src).await;
    let warnings: Vec<_> = ctx
        .diagnostics
        .iter()
        .filter(|d| d.kind == DiagnosticKind::Warning)
        .collect();
    assert_eq!(warnings.len(), 1, "one warning expected: {warnings:?}");
    assert!(warnings[0].title.contains("my-custom-term"));
    // The custom term is still resolvable.
    assert_eq!(
        quarto_language_term(&meta, "my-custom-term").as_deref(),
        Some("Zap")
    );
}

// ── File-based language config ─────────────────────────────────────────────

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("q2-language-pipeline-tests")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

#[tokio::test]
async fn language_file_resolves_relative_to_document() {
    let dir = scratch_dir("file-form");
    std::fs::write(
        dir.join("custom.yml"),
        "toc-title-document: \"Custom TOC\"\n",
    )
    .unwrap();
    let doc = dir.join("test.qmd");
    let mut ctx = make_context(dir, doc.clone(), true);
    let meta =
        run_through_language_resolve(b"---\nlanguage: custom.yml\n---\n\nHello.\n", &mut ctx, doc)
            .await;
    assert_eq!(
        quarto_language_term(&meta, "toc-title-document").as_deref(),
        Some("Custom TOC")
    );
    assert!(
        ctx.diagnostics.is_empty(),
        "no diagnostics expected: {:?}",
        ctx.diagnostics
    );
}

#[tokio::test]
async fn language_file_loads_per_language_siblings() {
    // GH #1567: `language: strings.yml` also loads `strings-<prefix>.yml`
    // files beside it along the subtag walk of `lang` (Q1 behaviour).
    let dir = scratch_dir("file-form-siblings");
    std::fs::write(
        dir.join("strings.yml"),
        "toc-title-document: \"Custom TOC\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("strings-fr.yml"),
        "toc-title-document: \"Sommaire perso\"\n",
    )
    .unwrap();
    let doc = dir.join("test.qmd");

    let mut ctx = make_context(dir.clone(), doc.clone(), true);
    let meta = run_through_language_resolve(
        b"---\nlang: fr-CA\nlanguage: strings.yml\n---\n\nBonjour.\n",
        &mut ctx,
        doc.clone(),
    )
    .await;
    assert_eq!(
        quarto_language_term(&meta, "toc-title-document").as_deref(),
        Some("Sommaire perso")
    );
    assert!(
        ctx.diagnostics.is_empty(),
        "no diagnostics expected: {:?}",
        ctx.diagnostics
    );

    // Without a matching sibling, the base file applies.
    let mut ctx2 = make_context(dir, doc.clone(), true);
    let meta2 = run_through_language_resolve(
        b"---\nlang: de\nlanguage: strings.yml\n---\n\nHallo.\n",
        &mut ctx2,
        doc,
    )
    .await;
    assert_eq!(
        quarto_language_term(&meta2, "toc-title-document").as_deref(),
        Some("Custom TOC")
    );
}

#[tokio::test]
async fn missing_language_file_is_an_error_diagnostic() {
    let dir = scratch_dir("missing-file");
    let doc = dir.join("test.qmd");
    let mut ctx = make_context(dir, doc.clone(), true);
    let meta =
        run_through_language_resolve(b"---\nlanguage: nope.yml\n---\n\nHello.\n", &mut ctx, doc)
            .await;
    let errors: Vec<_> = ctx
        .diagnostics
        .iter()
        .filter(|d| d.kind == DiagnosticKind::Error)
        .collect();
    assert_eq!(errors.len(), 1, "one error expected: {:?}", ctx.diagnostics);
    assert!(
        errors[0].title.contains("nope.yml"),
        "error should name the file: {}",
        errors[0].title
    );
    // Shipped terms still resolve (render continues usable).
    assert_eq!(
        quarto_language_term(&meta, "callout-note-title").as_deref(),
        Some("Note")
    );
}

#[tokio::test]
async fn project_root_language_yml_is_autodetected() {
    let dir = scratch_dir("project-root");
    std::fs::write(
        dir.join("_language.yml"),
        "toc-title-document: \"Project TOC\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("_language-fr.yml"),
        "toc-title-document: \"TOC projet\"\n",
    )
    .unwrap();
    let doc = dir.join("test.qmd");

    // lang: fr picks the sibling _language-fr.yml value.
    let mut ctx = make_context(dir.clone(), doc.clone(), false);
    let meta =
        run_through_language_resolve(b"---\nlang: fr\n---\n\nBonjour.\n", &mut ctx, doc.clone())
            .await;
    assert_eq!(
        quarto_language_term(&meta, "toc-title-document").as_deref(),
        Some("TOC projet")
    );

    // Without lang, the project base file applies.
    let mut ctx2 = make_context(dir, doc.clone(), false);
    let meta2 =
        run_through_language_resolve(b"---\ntitle: T\n---\n\nHello.\n", &mut ctx2, doc).await;
    assert_eq!(
        quarto_language_term(&meta2, "toc-title-document").as_deref(),
        Some("Project TOC")
    );
}

#[tokio::test]
async fn single_file_render_ignores_project_root_language_yml() {
    // Auto-detection is a project feature (Q1: "alongside _quarto.yml").
    let dir = scratch_dir("single-file");
    std::fs::write(
        dir.join("_language.yml"),
        "toc-title-document: \"Should not apply\"\n",
    )
    .unwrap();
    let doc = dir.join("test.qmd");
    let mut ctx = make_context(dir, doc.clone(), true);
    let meta = run_through_language_resolve(b"---\ntitle: T\n---\n\nHello.\n", &mut ctx, doc).await;
    assert_eq!(
        quarto_language_term(&meta, "toc-title-document").as_deref(),
        Some("Table of contents")
    );
}

// ── `crossref.<type>-title` / `-prefix` options (GH #1317) ────────────────

#[tokio::test]
async fn crossref_title_and_prefix_options_override_language_terms() {
    // Q1 precedence: the `crossref:` option wins over `language:` and the
    // shipped catalog.
    let src = b"---\nlanguage:\n  crossref-fig-title: \"Abb\"\ncrossref:\n  fig-title: Fig\n  fig-prefix: Fig.\n  tbl-title: Tab\n---\n\nHello.\n";
    let (meta, ctx) = run_simple(src).await;
    let terms = LanguageTerms::from_meta(&meta).expect("quarto.language present");
    assert_eq!(terms.crossref_title("fig"), Some("Fig"));
    assert_eq!(terms.crossref_prefix("fig"), Some("Fig."));
    assert_eq!(terms.crossref_title("tbl"), Some("Tab"));
    // No `tbl-prefix`: the prefix falls back to the overridden title.
    assert_eq!(terms.crossref_prefix("tbl"), Some("Tab"));
    // Untouched types keep the shipped terms.
    assert_eq!(terms.crossref_title("lst"), Some("Listing"));
    assert!(ctx.diagnostics.is_empty(), "{:?}", ctx.diagnostics);
}

#[test]
fn crossref_title_and_prefix_options_reach_html_output() {
    use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};

    let project_dir = tempfile::tempdir().expect("temp project dir");
    let input_path = project_dir.path().join("xp.qmd");
    std::fs::write(
        &input_path,
        "---\ncrossref:\n  fig-title: Fig\n  fig-prefix: Fig.\n---\n\nSee @fig-a.\n\n![Cap](fig-a.png){#fig-a}\n",
    )
    .expect("write fixture");

    let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
        Arc::new(quarto_system_runtime::NativeRuntime::new());
    let project =
        ProjectContext::discover(&input_path, runtime.as_ref()).expect("project discovery");
    let result = render_document_to_file(
        &input_path,
        "html",
        &RenderToFileOptions::default(),
        Some(&project),
        runtime.clone(),
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("HTML render must succeed: {e}"));
    let html = std::fs::read_to_string(&result.output_path).expect("read rendered HTML");
    let text = crate::html_text::display_text(&html).replace("&nbsp;", "\u{a0}");

    assert!(text.contains("Fig\u{a0}1: Cap"), "caption label: {text}");
    assert!(text.contains("See Fig.\u{a0}1"), "reference text: {text}");
    assert!(
        !text.contains("Figure\u{a0}1"),
        "default term leaked: {text}"
    );
}

// ── Callout crossref names follow `lang` (GH #1473) ───────────────────────

const NL_CALLOUT_QMD: &str =
    "---\nlang: nl\n---\n\n::: {#nte-a .callout-note}\n## Titel\nTekst.\n:::\n\nZie @nte-a.\n";

/// Renders the fixture and returns the output path together with the
/// `TempDir` that owns it; the caller must keep the guard alive while it
/// reads the output.
fn render_nl_callout(format: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};

    let project_dir = tempfile::tempdir().expect("temp project dir");
    let input_path = project_dir.path().join("callout.qmd");
    std::fs::write(&input_path, NL_CALLOUT_QMD).expect("write fixture");

    let runtime: Arc<dyn quarto_system_runtime::SystemRuntime> =
        Arc::new(quarto_system_runtime::NativeRuntime::new());
    let project =
        ProjectContext::discover(&input_path, runtime.as_ref()).expect("project discovery");
    let output_path = render_document_to_file(
        &input_path,
        format,
        &RenderToFileOptions::default(),
        Some(&project),
        runtime.clone(),
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("{format} render must succeed: {e}"))
    .output_path;
    (project_dir, output_path)
}

#[test]
fn callout_crossref_name_is_localized_in_html() {
    let (_dir, out) = render_nl_callout("html");
    let html = std::fs::read_to_string(&out).expect("read rendered HTML");
    let text = crate::html_text::display_text(&html).replace("&nbsp;", "\u{a0}");

    assert!(text.contains("Opmerking\u{a0}1: Titel"), "title: {text}");
    assert!(text.contains("Zie Opmerking\u{a0}1"), "reference: {text}");
    assert!(!text.contains("Note"), "English name leaked: {text}");
}

#[test]
fn callout_crossref_name_is_localized_in_docx() {
    let (_dir, out) = render_nl_callout("docx");
    let file = std::fs::File::open(&out).expect("open docx");
    let mut zip = zip::ZipArchive::new(file).expect("docx is a zip");
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();

    assert!(xml.contains("Opmerking"), "localized name missing: {xml}");
    assert!(!xml.contains(">Note"), "English name leaked: {xml}");
}
