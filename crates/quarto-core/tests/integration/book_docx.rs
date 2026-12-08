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
    let fmt = Format::resolve(format, &quarto_core::early::EarlySettings::default()).unwrap();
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
    let fmt = Format::resolve("docx", &quarto_core::early::EarlySettings::default()).unwrap();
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

// ---------------------------------------------------------------------------
// Plan 3.2: the merged docx book against the Quarto 1 oracle
// (claude-notes/research/2026-12-05-quarto1-docx-book-oracle.md)
// ---------------------------------------------------------------------------

const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn zip_entry(docx: &Path, name: &str) -> Option<String> {
    let file = std::fs::File::open(docx).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    let mut entry = zip.by_name(name).ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    Some(text)
}

fn zip_names(docx: &Path) -> Vec<String> {
    let file = std::fs::File::open(docx).unwrap();
    let zip = ZipArchive::new(file).unwrap();
    zip.file_names().map(|n| n.unwrap().to_string()).collect()
}

/// One body paragraph of `word/document.xml`: its paragraph style and the
/// text of its `w:t` runs joined (field instructions excluded).
#[derive(Debug, Clone, PartialEq)]
struct Para {
    style: String,
    text: String,
}

fn paragraphs(xml: &str) -> Vec<Para> {
    let doc = roxmltree::Document::parse(xml).expect("document.xml is well-formed");
    let w = |n: &roxmltree::Node, tag: &str| n.has_tag_name((W_NS, tag));
    doc.descendants()
        .filter(|n| w(n, "p"))
        .map(|p| {
            let style = p
                .descendants()
                .find(|n| w(n, "pStyle"))
                .and_then(|n| n.attribute((W_NS, "val")))
                .unwrap_or("-")
                .to_string();
            // Quarto 1's references join the label and number with U+00A0;
            // the oracle note shows it as a space.
            let text: String = p
                .descendants()
                .filter(|n| w(n, "t"))
                .filter_map(|n| n.text())
                .collect::<String>()
                .replace('\u{a0}', " ");
            Para { style, text }
        })
        .collect()
}

fn texts(paras: &[Para]) -> Vec<String> {
    paras.iter().map(|p| p.text.clone()).collect()
}

fn oracle_fig(id: &str, caption: &str) -> String {
    // A one-pixel PNG-free figure: a code-cell-free float needs an image.
    format!("![{caption}](img.png){{#{id}}}\n\n")
}

/// A 1x1 PNG.
const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xff, 0xff, 0x3f,
    0x00, 0x05, 0xfe, 0x02, 0xfe, 0xa7, 0x35, 0x81, 0x84, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

/// The oracle fixture: a part, an unnumbered home page, a chapter with a
/// second body H1, a titled chapter with a body H1, an unnumbered chapter,
/// two appendix chapters, figures, and references to every label.
fn write_oracle_fixture(dir: &Path, extra_yml: &str) {
    write(
        &dir.join("_quarto.yml"),
        &format!(
            r#"project:
  type: book
book:
  title: "Spike Book"
  author: "A. Author"
  date: "2026-01-01"
  output-file: docx-book
  chapters:
    - index.qmd
    - part: "Part One"
      chapters:
        - ch1.qmd
        - ch2.qmd
    - ch3.qmd
  appendices:
    - app1.qmd
    - app2.qmd
format:
  docx: default
{extra_yml}"#
        ),
    );
    std::fs::write(dir.join("img.png"), PNG_1X1).unwrap();
    write(
        &dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nWelcome. See @sec-one and @fig-a.\n",
    );
    write(
        &dir.join("ch1.qmd"),
        &format!(
            "# One {{#sec-one}}\n\n{}## Sub one {{#sec-sub}}\n\n# Extra top-level {{#sec-extra}}\n\n{}",
            oracle_fig("fig-a", "Fig A"),
            oracle_fig("fig-b", "Fig B"),
        ),
    );
    write(
        &dir.join("ch2.qmd"),
        &format!(
            "---\ntitle: \"Two\"\n---\n\nSee @fig-a, @fig-b, @fig-c, @sec-one, @sec-sub, @sec-extra, @sec-app, @sec-two2.\n\n## Two sub {{#sec-two2}}\n\n{}# Body H1 in titled chapter {{#sec-bodyh1}}\n\n{}",
            oracle_fig("fig-c", "Fig C"),
            oracle_fig("fig-d", "Fig D"),
        ),
    );
    write(
        &dir.join("ch3.qmd"),
        &format!(
            "# Three unnumbered {{.unnumbered}}\n\n{}## Sub in unnumbered\n",
            oracle_fig("fig-e", "Fig E"),
        ),
    );
    write(
        &dir.join("app1.qmd"),
        &format!(
            "# App One {{#sec-app}}\n\n{}See @fig-f, @sec-app, @sec-appsub, @fig-a.\n\n## App sub {{#sec-appsub}}\n",
            oracle_fig("fig-f", "Fig F"),
        ),
    );
    write(
        &dir.join("app2.qmd"),
        &format!(
            "# App Two {{#sec-app2}}\n\n{}See @fig-g and @sec-app2.\n",
            oracle_fig("fig-g", "Fig G"),
        ),
    );
}

fn render_oracle(extra_yml: &str) -> (TempDir, PathBuf) {
    let temp = TempDir::new().unwrap();
    let dir = canonical(temp.path());
    write_oracle_fixture(&dir, extra_yml);
    let rendered = render_to(&dir, "docx");
    assert_eq!(rendered.outputs.len(), 1);
    let out = rendered.outputs[0].clone();
    (temp, out)
}

fn oracle_paragraphs() -> (TempDir, PathBuf, Vec<Para>) {
    let (temp, out) = render_oracle("");
    let paras = paragraphs(&raw_document_xml(&out));
    (temp, out, paras)
}

/// Paragraph texts of the oracle, filtered to the non-empty ones.
fn oracle_texts() -> (TempDir, PathBuf, Vec<String>) {
    let (temp, out, paras) = oracle_paragraphs();
    let t = texts(&paras)
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect();
    (temp, out, t)
}

fn has(texts: &[String], want: &str) -> bool {
    texts.iter().any(|t| t == want)
}

fn position(texts: &[String], want: &str) -> usize {
    texts
        .iter()
        .position(|t| t == want)
        .unwrap_or_else(|| panic!("no paragraph {want:?} in {texts:#?}"))
}

#[test]
fn oracle_title_block_then_table_of_contents() {
    let (_t, out, texts) = oracle_texts();
    assert_eq!(texts[0], "Spike Book", "{texts:#?}");
    assert_eq!(texts[1], "A. Author");
    assert_eq!(texts[2], "2026-01-01");
    assert_eq!(texts[3], "Table of contents");
    assert!(document_xml(&out).contains("TOC \\o"), "TOC field");
    assert_eq!(texts[4], "Preface");
}

#[test]
fn oracle_heading_and_float_numbers() {
    let (_t, _o, texts) = oracle_texts();
    let want_in_order = [
        "Preface",
        "1. One",
        "Figure 1.1: Fig A",
        "1.1 Sub one",
        "2. Extra top-level",
        "Figure 2.1: Fig B",
        "3. Two",
        "3.1 Two sub",
        "Figure 3.1: Fig C",
        "4. Body H1 in titled chapter",
        "Figure 4.1: Fig D",
        "Three unnumbered",
        "Figure 4.2: Fig E",
        "Sub in unnumbered",
        "Appendix A — App One",
        "Figure A.1: Fig F",
        "A.1 App sub",
        "Appendix B — App Two",
        "Figure B.1: Fig G",
    ];
    let mut last = 0;
    for want in want_in_order {
        let at = position(&texts, want);
        assert!(at >= last, "{want:?} out of order in {texts:#?}");
        last = at;
    }
}

#[test]
fn oracle_cross_chapter_references() {
    let (_t, _o, texts) = oracle_texts();
    assert!(
        has(
            &texts,
            "See Figure 1.1, Figure 2.1, Figure 3.1, Chapter 1, Section 1.1, Chapter 2, Appendix A, Section 3.1."
        ),
        "{texts:#?}"
    );
    assert!(
        has(
            &texts,
            "See Figure A.1, Appendix A, Section A.1, Figure 1.1."
        ),
        "{texts:#?}"
    );
    assert!(has(&texts, "See Figure B.1 and Appendix B."), "{texts:#?}");
    assert!(
        has(&texts, "Welcome. See Chapter 1 and Figure 1.1."),
        "{texts:#?}"
    );
}

/// A markdown link to another chapter becomes an internal hyperlink whose
/// anchor names a bookmark. Pandoc derives both names (a `_` plus part of a
/// SHA-1), so the test compares the sets rather than recomputing.
#[test]
fn docx_book_cross_chapter_link_resolves_to_a_bookmark() {
    let temp = TempDir::new().unwrap();
    let dir = canonical(temp.path());
    write_oracle_fixture(&dir, "");
    write(
        &dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nGo to [chapter two](ch2.qmd#sec-two2).\n",
    );
    let out = render_to(&dir, "docx").outputs[0].clone();
    let xml = raw_document_xml(&out);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let node_text = |n: roxmltree::Node| -> String {
        n.descendants()
            .filter(|d| d.has_tag_name((W_NS, "t")))
            .filter_map(|d| d.text())
            .collect()
    };
    let bookmarks: std::collections::BTreeSet<String> = doc
        .descendants()
        .filter(|n| n.has_tag_name((W_NS, "bookmarkStart")))
        .filter_map(|n| n.attribute((W_NS, "name")))
        .map(String::from)
        .collect();
    // Every internal hyperlink (the link and the cross-reference links)
    // points at a bookmark.
    let links: Vec<(String, String)> = doc
        .descendants()
        .filter(|n| n.has_tag_name((W_NS, "hyperlink")))
        .filter_map(|n| Some((n.attribute((W_NS, "anchor"))?.to_string(), node_text(n))))
        .collect();
    assert!(!links.is_empty(), "internal hyperlinks: {xml}");
    for (anchor, text) in &links {
        assert!(
            bookmarks.contains(anchor),
            "hyperlink {text:?} anchor {anchor} has no bookmark: {bookmarks:?}"
        );
    }
    // The author's link lands on the heading it targets.
    let (anchor, _) = links
        .iter()
        .find(|(_, t)| t == "chapter two")
        .expect("the hyperlink written in index.qmd");
    let target = doc
        .descendants()
        .filter(|n| n.has_tag_name((W_NS, "p")))
        .find(|p| {
            p.descendants().any(|b| {
                b.has_tag_name((W_NS, "bookmarkStart"))
                    && b.attribute((W_NS, "name")) == Some(anchor.as_str())
            })
        })
        .expect("a paragraph carrying the bookmark");
    let text = node_text(target);
    assert!(
        text.contains("Two sub"),
        "bookmark on the heading: {text:?}"
    );
}

#[test]
fn docx_book_bibliography_is_unified_across_chapters() {
    let temp = TempDir::new().unwrap();
    let dir = canonical(temp.path());
    write(
        &dir.join("_quarto.yml"),
        r#"project:
  type: book
bibliography: refs.json
csl: numeric.csl
book:
  title: "Docx Citations"
  output-file: docx-book
  chapters:
    - index.qmd
    - ch1.qmd
    - ch2.qmd
"#,
    );
    write(
        &dir.join("index.qmd"),
        "---\ntitle: Home\n---\n\nWelcome.\n",
    );
    write(
        &dir.join("ch1.qmd"),
        "# Chapter One\n\nFirst use [@knuth1984] and also [@doe2020].\n",
    );
    write(
        &dir.join("ch2.qmd"),
        "# Chapter Two\n\nSecond use of the same source [@knuth1984].\n",
    );
    write(
        &dir.join("refs.json"),
        r#"[
  {"id": "knuth1984", "type": "book", "author": [{"family": "Knuth", "given": "Donald E."}],
   "title": "The TeXbook", "issued": {"date-parts": [[1984]]}, "publisher": "Addison-Wesley"},
  {"id": "doe2020", "type": "article-journal", "author": [{"family": "Doe", "given": "Jane"}],
   "title": "A Paper", "issued": {"date-parts": [[2020]]}}
]"#,
    );
    write(&dir.join("numeric.csl"), NUMERIC_CSL);
    let out = render_to(&dir, "docx").outputs[0].clone();
    let paras = paragraphs(&raw_document_xml(&out));
    let all: Vec<String> = texts(&paras);
    assert!(
        all.iter()
            .any(|t| t.contains("First use [1] and also [2].")),
        "{all:#?}"
    );
    assert!(
        all.iter().any(|t| t.contains("same source [1].")),
        "book-wide numbering: {all:#?}"
    );
    let bib: Vec<&Para> = paras.iter().filter(|p| p.style == "Bibliography").collect();
    assert_eq!(bib.len(), 2, "one merged bibliography: {paras:#?}");
    assert!(bib[0].text.contains("Knuth"), "{bib:?}");
    assert!(bib[1].text.contains("Doe"), "{bib:?}");
}

/// The numeric CSL style `book_epub.rs` uses.
const NUMERIC_CSL: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text" default-locale="en-US">
  <info>
    <title>Test Numeric</title>
    <id>http://www.zotero.org/styles/test-numeric</id>
    <link href="http://www.zotero.org/styles/test-numeric" rel="self"/>
    <author><name>Test</name></author>
    <category citation-format="numeric"/>
    <updated>2026-01-01T00:00:00+00:00</updated>
    <rights license="http://creativecommons.org/licenses/by-sa/3.0/">CC BY-SA</rights>
  </info>
  <citation>
    <sort><key variable="citation-number"/></sort>
    <layout delimiter=", "><text variable="citation-number" prefix="[" suffix="]"/></layout>
  </citation>
  <bibliography>
    <sort><key variable="citation-number"/></sort>
    <layout><text variable="citation-number" prefix="[" suffix="] "/><group delimiter=" "><names variable="author"><name/></names><date variable="issued" form="numeric" date-parts="year"/><text variable="title"/></group></layout>
  </bibliography>
</style>
"#;

#[test]
fn oracle_has_no_part_or_marker_text() {
    let (_t, out, texts) = oracle_texts();
    let xml = raw_document_xml(&out);
    assert!(!xml.contains("quarto-file-metadata"));
    assert!(!xml.contains("quarto-book-part"));
    assert!(!has(&texts, "Part One"), "no part title: {texts:#?}");
    assert!(!has(&texts, "Appendices"), "no divider: {texts:#?}");
}

#[test]
fn oracle_images_are_embedded() {
    let (_t, out, _) = oracle_texts();
    let media: Vec<String> = zip_names(&out)
        .into_iter()
        .filter(|n| n.starts_with("word/media/"))
        .collect();
    let xml = raw_document_xml(&out);
    let blips = xml.matches("<a:blip ").count();
    assert!(!media.is_empty(), "media present");
    assert_eq!(blips, 7, "one blip per figure (a:blip r:embed): {media:?}");
    // Pandoc names media by relationship id, so match by count, not filename.
    assert!(media.len() <= 7, "{media:?}");
}

#[test]
fn oracle_has_no_page_breaks() {
    let (_t, out, _) = oracle_texts();
    let xml = raw_document_xml(&out);
    assert_eq!(xml.matches("pageBreakBefore").count(), 0);
    assert!(!xml.contains("w:type=\"page\""));
    assert_eq!(xml.matches("<w:sectPr").count(), 1);
}

/// Pins today's q2 behavior (quarto-dev/quarto-cli#15475 drops a chapter's
/// `author:` in Quarto 1 by mistake; bd-ock6cyiy may reverse this). A
/// chapter's `subtitle` and `abstract` are not asserted: Quarto 1 shows both
/// and q2's merge drops them, a decided difference (bd-ock6cyiy).
#[test]
fn docx_book_chapter_author_and_date_do_not_appear() {
    let temp = TempDir::new().unwrap();
    let dir = canonical(temp.path());
    write_oracle_fixture(&dir, "");
    write(
        &dir.join("ch3.qmd"),
        "---\nauthor: Chapter Author Zed\ndate: 1999-09-09\n---\n\n# Three unnumbered {.unnumbered}\n\nBody three.\n",
    );
    let out = render_to(&dir, "docx").outputs[0].clone();
    let xml = raw_document_xml(&out);
    assert!(xml.contains("Body three."));
    assert!(!xml.contains("Chapter Author Zed"));
    assert!(!xml.contains("1999-09-09"));
}

/// `format: docx: reference-doc:` in `_quarto.yml` reaches a merged book.
#[test]
fn docx_book_honors_a_user_reference_doc() {
    let temp = TempDir::new().unwrap();
    let dir = canonical(temp.path());
    // Build a reference docx with Pandoc, then recolor Heading1.
    let base = dir.join("base.docx");
    let status = std::process::Command::new("pandoc")
        .args(["--print-default-data-file", "reference.docx"])
        .output()
        .expect("pandoc is required (Decision D16)");
    assert!(status.status.success());
    std::fs::write(&base, &status.stdout).unwrap();
    let styles = zip_entry(&base, "word/styles.xml").unwrap();
    let marker = "C0FFEE";
    let h1 = styles
        .find("w:styleId=\"Heading1\"")
        .expect("Heading1 style");
    let color_at = styles[h1..].find("<w:color ").expect("a Heading1 color") + h1;
    let end = styles[color_at..].find("/>").unwrap() + color_at + 2;
    let new_styles = format!(
        "{}<w:color w:val=\"{marker}\"/>{}",
        &styles[..color_at],
        &styles[end..]
    );
    // Rewrite the zip with the new styles.xml.
    let custom = dir.join("custom.docx");
    {
        let src = std::fs::File::open(&base).unwrap();
        let mut zin = ZipArchive::new(src).unwrap();
        let dst = std::fs::File::create(&custom).unwrap();
        let mut zout = zip::ZipWriter::new(dst);
        for i in 0..zin.len() {
            let mut e = zin.by_index(i).unwrap();
            let name = e.name().unwrap().to_string();
            let mut bytes = Vec::new();
            e.read_to_end(&mut bytes).unwrap();
            if name == "word/styles.xml" {
                bytes = new_styles.clone().into_bytes();
            }
            zout.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zout, &bytes).unwrap();
        }
        zout.finish().unwrap();
    }
    write_oracle_fixture(&dir, "");
    let yml = std::fs::read_to_string(dir.join("_quarto.yml")).unwrap();
    write(
        &dir.join("_quarto.yml"),
        &yml.replace(
            "  docx: default\n",
            "  docx:\n    reference-doc: custom.docx\n",
        ),
    );
    let rendered = render_to(&dir, "docx");
    assert!(
        !rendered.diagnostics.iter().any(|c| c == "Q-5-30"),
        "{:?}",
        rendered.diagnostics
    );
    let out_styles = zip_entry(&rendered.outputs[0], "word/styles.xml").unwrap();
    assert!(
        out_styles.contains(marker),
        "the custom Heading1 color reaches the merged docx"
    );
}
