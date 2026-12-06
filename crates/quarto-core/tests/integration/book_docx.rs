/*
 * tests/integration/book_docx.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * DOCX book output (docx-book epic, plan 3.1): a book rendered to docx is one
 * merged `.docx`, inspected through the zip archive's `word/document.xml`,
 * like `book_epub.rs` inspects an EPUB.
 *
 * See claude-notes/plans/2026-12-05-docx-book-output-epic/03.1-admit-docx-to-gate.md.
 */

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::render_to_file::RenderToFileOptions;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;
use zip::ZipArchive;

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn book_quarto_yml(formats: &str, extra_book_keys: &str) -> String {
    format!(
        r#"project:
  type: book
{formats}
book:
  title: "Docx Book"
  output-file: docx-book
{extra_book_keys}  chapters:
    - index.qmd
    - ch1.qmd
    - ch2.qmd
"#
    )
}

fn write_fixture(project_dir: &Path, formats: &str, extra_book_keys: &str) {
    write(
        &project_dir.join("_quarto.yml"),
        &book_quarto_yml(formats, extra_book_keys),
    );
    write(
        &project_dir.join("index.qmd"),
        "---\ntitle: Home\n---\n\nWelcome to the book.\n",
    );
    write(
        &project_dir.join("ch1.qmd"),
        "# Chapter One\n\nBody one is distinctively first.\n",
    );
    write(
        &project_dir.join("ch2.qmd"),
        "# Chapter Two\n\nBody two is distinctively second.\n",
    );
}

/// What a book render produced: the output paths and the project-level
/// diagnostics.
struct Rendered {
    outputs: Vec<PathBuf>,
    diagnostics: Vec<String>,
}

fn render_to(project_dir: &Path, format: &str) -> Rendered {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(project_dir, runtime.as_ref()).unwrap();
    let project_type = project_type_for(&project);
    let fmt = Format::from_format_string(format).unwrap();
    let options = RenderToFileOptions::default();
    let mut pipeline =
        ProjectPipeline::new(&mut project, project_type, fmt, format, &options, runtime);
    let summary = pollster::block_on(pipeline.run_with_book_support())
        .unwrap_or_else(|e| panic!("run_with_book_support failed: {e}"));
    Rendered {
        outputs: summary
            .outputs
            .iter()
            .map(|o| o.output_path.clone())
            .collect(),
        diagnostics: summary
            .project_diagnostics
            .iter()
            .filter_map(|d| d.code.clone())
            .collect(),
    }
}

fn document_xml(docx: &Path) -> String {
    unescape_quotes(&raw_document_xml(docx))
}

/// The field instruction's quotes are XML-escaped in `document.xml`.
fn unescape_quotes(xml: &str) -> String {
    xml.replace("&quot;", "\"")
}

fn raw_document_xml(docx: &Path) -> String {
    let file = std::fs::File::open(docx)
        .unwrap_or_else(|e| panic!("expected {} to exist: {e}", docx.display()));
    let mut zip = ZipArchive::new(file).expect("docx should be a valid zip archive");
    let mut entry = zip.by_name("word/document.xml").unwrap();
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    text
}

fn docx_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.ends_with(".docx"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// A three-chapter docx book renders exactly one `.docx`, named from
/// `book_output_stem`, and no per-chapter `.docx` appears in `_book/`.
#[test]
fn docx_book_renders_one_merged_docx() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_fixture(&project_dir, "", "");

    let rendered = render_to(&project_dir, "docx");
    assert_eq!(rendered.outputs.len(), 1, "{:?}", rendered.outputs);
    assert_eq!(
        rendered.outputs[0].file_name().unwrap().to_string_lossy(),
        "docx-book.docx"
    );
    assert_eq!(
        docx_files(&project_dir.join("_book")),
        vec!["docx-book.docx".to_string()],
        "no per-chapter docx"
    );

    let xml = document_xml(&rendered.outputs[0]);
    let home = xml.find("Welcome to the book.").expect("index body");
    let one = xml
        .find("Body one is distinctively first.")
        .expect("ch1 body");
    let two = xml
        .find("Body two is distinctively second.")
        .expect("ch2 body");
    assert!(home < one && one < two, "chapters in book order");
}

/// docx under a book gets no `top-level-division` and no EPUB cover image:
/// those blocks of `single_file_render.rs` stay Typst- and EPUB-only.
#[test]
fn docx_book_gets_no_typst_or_epub_only_options() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_fixture(&project_dir, "", "  cover-image: cover.png\n");
    std::fs::write(project_dir.join("cover.png"), b"not really a png").unwrap();

    let rendered = render_to(&project_dir, "docx");
    let xml = document_xml(&rendered.outputs[0]);
    assert!(xml.contains("Body one is distinctively first."));
    let file = std::fs::File::open(&rendered.outputs[0]).unwrap();
    let zip = ZipArchive::new(file).unwrap();
    let names: Vec<_> = zip.file_names().map(|n| n.unwrap().to_string()).collect();
    assert!(
        !names.iter().any(|n| n.contains("cover")),
        "no cover image in a docx: {names:?}"
    );
}

/// `format: [html, docx]` with `book.downloads: [docx]`: a book renders the
/// first format only, so `--to docx` is needed. `Q-5-62` comes only from the
/// HTML multi-file render.
#[test]
fn mixed_format_book_download_hint_follows_the_docx() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_fixture(
        &project_dir,
        "format:\n  html: default\n  docx: default\n",
        "  downloads: [docx]\n",
    );

    let hinted = |r: &Rendered| r.diagnostics.iter().any(|c| c == "Q-5-62");

    let first = render_to(&project_dir, "html");
    assert!(
        hinted(&first),
        "hint while the docx is missing: {first:?}",
        first = first.diagnostics
    );

    let docx = render_to(&project_dir, "docx");
    assert!(!hinted(&docx), "a docx render never emits Q-5-62");
    assert!(project_dir.join("_book/docx-book.docx").is_file());
    assert!(
        project_dir.join("_book/index.html").is_file(),
        "html output intact"
    );

    let again = render_to(&project_dir, "html");
    assert!(
        !hinted(&again),
        "no hint once the docx exists: {:?}",
        again.diagnostics
    );
}

/// The Q-5-33 and Q-5-42 wording names the formats that now consolidate.
#[test]
fn diagnostics_wording_lists_docx_as_a_book_format() {
    let catalog: serde_json::Value = serde_json::from_str(include_str!(
        "../../../quarto-error-catalog/error_catalog.json"
    ))
    .unwrap();
    let template = |code: &str| -> String {
        catalog[code]["message_template"]
            .as_str()
            .unwrap_or_else(|| panic!("{code} has a message_template"))
            .to_string()
    };
    let q533 = template("Q-5-33");
    for fmt in ["`html`", "`typst`", "`epub`", "`docx`"] {
        assert!(q533.contains(fmt), "Q-5-33 lists {fmt}: {q533}");
    }
    let q542 = template("Q-5-42");
    assert!(
        !q542.contains("`docx`, `pptx`"),
        "Q-5-42 no longer lists docx among formats with no whole-book output: {q542}"
    );
}

// ---------------------------------------------------------------------------
// Plan 3.3: Word table of contents defaults
// ---------------------------------------------------------------------------

/// Writes the three-chapter fixture with `project_yml_extra` appended to
/// `_quarto.yml`, `first_front` as extra front matter of the first chapter
/// (`index.qmd`), and `later_front` (a complete front-matter block or empty)
/// on the second chapter.
fn write_toc_fixture(
    project_dir: &Path,
    project_yml_extra: &str,
    first_front: &str,
    later_front: &str,
) {
    write_fixture(project_dir, "", "");
    let yml = std::fs::read_to_string(project_dir.join("_quarto.yml")).unwrap();
    write(
        &project_dir.join("_quarto.yml"),
        &format!("{yml}{project_yml_extra}"),
    );
    write(
        &project_dir.join("index.qmd"),
        &format!("---\ntitle: Home\n{first_front}---\n\nWelcome to the book.\n"),
    );
    write(
        &project_dir.join("ch2.qmd"),
        &format!("{later_front}# Chapter Two\n\nBody two is distinctively second.\n"),
    );
}

fn render_docx_xml(project_dir: &Path) -> String {
    let rendered = render_to(project_dir, "docx");
    document_xml(&rendered.outputs[0])
}

/// Pandoc's own heading text; the `docPartGallery` value `Table of Contents`
/// is Word's fixed gallery name and is not a heading.
fn has_pandoc_heading(xml: &str) -> bool {
    xml.contains(">Table of Contents<")
}

fn has_toc_field(xml: &str) -> bool {
    xml.contains("TOC \\o")
}

/// A docx book gets a Word `TOC` field by default (Quarto 1 `book.ts:217`).
#[test]
fn docx_book_has_a_toc_field_by_default() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_toc_fixture(&project_dir, "", "", "");
    let xml = render_docx_xml(&project_dir);
    assert!(has_toc_field(&xml), "expected a TOC field instruction");
    assert!(
        xml.contains("TOCHeading"),
        "expected a TOCHeading paragraph"
    );
    assert!(xml.contains("\\o \"1-3\""), "default depth is 3");
}

/// A user's `toc: false` wins at each layer. NOTE: before the default exists
/// these pass trivially (no `TOC` field appears at all); they become
/// meaningful once `docx_book_has_a_toc_field_by_default` passes.
#[test]
fn docx_book_toc_false_wins_at_every_layer() {
    let cases: [(&str, &str, &str, &str); 3] = [
        ("project", "toc: false\n", "", ""),
        ("format", "format:\n  docx:\n    toc: false\n", "", ""),
        ("first chapter", "", "toc: false\n", ""),
    ];
    for (label, project_extra, ch1, ch2) in cases {
        let temp = TempDir::new().unwrap();
        let project_dir = canonical(temp.path());
        write_toc_fixture(&project_dir, project_extra, ch1, ch2);
        let xml = render_docx_xml(&project_dir);
        assert!(!has_toc_field(&xml), "{label}: toc: false must win");
    }
}

/// `toc: false` in a later chapter is ignored, as in Quarto 1.
#[test]
fn docx_book_later_chapter_toc_false_is_ignored() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_toc_fixture(&project_dir, "", "", "---\ntoc: false\n---\n\n");
    let xml = render_docx_xml(&project_dir);
    assert!(has_toc_field(&xml), "later chapter's toc: false is ignored");
}

/// `toc-depth` at each layer gives `\o "1-N"`.
#[test]
fn docx_book_toc_depth_at_every_layer() {
    let cases: [(&str, &str, &str); 3] = [
        ("project", "toc-depth: 2\n", ""),
        ("format", "format:\n  docx:\n    toc-depth: 2\n", ""),
        ("first chapter", "", "toc-depth: 2\n"),
    ];
    for (label, project_extra, ch1) in cases {
        let temp = TempDir::new().unwrap();
        let project_dir = canonical(temp.path());
        write_toc_fixture(&project_dir, project_extra, ch1, "");
        let xml = render_docx_xml(&project_dir);
        assert!(xml.contains("\\o \"1-2\""), "{label}: expected depth 2");
    }
}

fn render_single_docx(front: &str) -> String {
    let temp = TempDir::new().unwrap();
    let dir = canonical(temp.path());
    let input = dir.join("doc.qmd");
    write(&input, &format!("---\n{front}---\n\n# Heading\n\nBody.\n"));
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(&dir, runtime.as_ref()).unwrap();
    let project_type = project_type_for(&project);
    let fmt = Format::from_format_string("docx").unwrap();
    let options = RenderToFileOptions::default();
    let mut pipeline =
        ProjectPipeline::new(&mut project, project_type, fmt, "docx", &options, runtime);
    let summary = pollster::block_on(pipeline.run_with_book_support()).unwrap();
    document_xml(&summary.outputs[0].output_path)
}

/// The docx table-of-contents heading reads `Table of contents` for a
/// single document; a user's `toc-title` wins; `lang: fr` is localized.
#[test]
fn docx_toc_title_defaults_and_overrides() {
    let xml = render_single_docx("toc: true\n");
    assert!(xml.contains("Table of contents"), "default heading");
    assert!(!has_pandoc_heading(&xml), "not Pandoc's spelling");

    let xml = render_single_docx("toc: true\ntoc-title: Contents here\n");
    assert!(xml.contains("Contents here"), "user toc-title wins (guard)");

    let xml = render_single_docx("toc: true\nlang: fr\n");
    assert!(xml.contains("Table des matières"), "localized heading");
}

/// The same heading for a book.
#[test]
fn docx_book_toc_title_is_localized_term() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_toc_fixture(&project_dir, "", "", "");
    let xml = render_docx_xml(&project_dir);
    assert!(xml.contains(">Table of contents<"));
    assert!(!has_pandoc_heading(&xml));
}
