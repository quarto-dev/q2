/*
 * tests/integration/epub_numbering_external.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * DOCX book plan 5.1: does EPUB need the Rust numbering that docx uses
 * (`crossref-numbering: external`) instead of the vendored Lua numbering?
 *
 * docx is the oracle: after plans 1.1 and 2.2 its float captions and
 * reference text agree. These tests render the same book to both formats and
 * compare the caption and reference text after whitespace normalization.
 * Headings are left out on purpose: EPUB headings are bare in q2
 * (`params.rs` hardcodes `number-sections: false`, bd-5aklrxgi).
 *
 * The findings live in
 * claude-notes/plans/2026-12-05-docx-book-output-epic/05.1-epub-numbering-external.md.
 */

use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use regex::Regex;
use tempfile::TempDir;
use zip::ZipArchive;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::render_to_file::RenderToFileOptions;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// A 1x1 PNG.
const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xff, 0xff, 0x3f,
    0x00, 0x05, 0xfe, 0x02, 0xfe, 0xa7, 0x35, 0x81, 0x84, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn fig(id: &str, caption: &str) -> String {
    format!("![{caption}](img.png){{#{id}}}\n\n")
}

/// A book with two body chapters (the first with a second H1) and two
/// appendix chapters (the second with a second H1), a float in each, and a
/// reference paragraph that cites every float and every chapter.
fn write_book(dir: &Path, extra_yml: &str) {
    write(
        &dir.join("_quarto.yml"),
        &format!(
            "project:\n  type: book\nbook:\n  title: \"Numbering Book\"\n  output-file: numbering-book\n  chapters:\n    - index.qmd\n    - ch1.qmd\n    - ch2.qmd\n  appendices:\n    - app1.qmd\n    - app2.qmd\n{extra_yml}"
        ),
    );
    std::fs::write(dir.join("img.png"), PNG_1X1).unwrap();
    write(
        &dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nWelcome.\n",
    );
    write(
        &dir.join("ch1.qmd"),
        &format!(
            "# One {{#sec-one}}\n\n{}# Extra {{#sec-extra}}\n\n{}",
            fig("fig-a", "Fig A"),
            fig("fig-b", "Fig B"),
        ),
    );
    write(
        &dir.join("ch2.qmd"),
        &format!(
            "# Two {{#sec-two}}\n\n{}REFS @fig-a | @fig-b | @fig-c | @fig-f | @fig-g | @sec-one | @sec-two | @sec-app REFS-END\n",
            fig("fig-c", "Fig C"),
        ),
    );
    write(
        &dir.join("app1.qmd"),
        &format!("# App One {{#sec-app}}\n\n{}", fig("fig-f", "Fig F")),
    );
    write(
        &dir.join("app2.qmd"),
        &format!(
            "# App Two {{#sec-app2}}\n\n{}# App Extra {{#sec-appx}}\n\n{}",
            fig("fig-g", "Fig G"),
            fig("fig-h", "Fig H"),
        ),
    );
}

fn render(dir: &Path, format: &str) -> PathBuf {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(dir, runtime.as_ref()).unwrap();
    let project_type = project_type_for(&project);
    let fmt = Format::resolve(format, &quarto_core::early::EarlySettings::default()).unwrap();
    let options = RenderToFileOptions::default();
    let mut pipeline =
        ProjectPipeline::new(&mut project, project_type, fmt, format, &options, runtime);
    let summary = pollster::block_on(pipeline.run_with_book_support())
        .unwrap_or_else(|e| panic!("run_with_book_support failed: {e}"));
    assert_eq!(summary.outputs.len(), 1, "{summary:?}");
    summary.outputs[0].output_path.clone()
}

fn collapse(text: &str) -> String {
    text.replace(['\u{a0}', '\u{202f}'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn unescape(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
}

/// Paragraph-level text of a docx, one string per paragraph.
fn docx_paragraphs(path: &Path) -> Vec<String> {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = ZipArchive::new(file).expect("a ZIP archive");
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .expect("document.xml")
        .read_to_string(&mut xml)
        .unwrap();
    let para = Regex::new(r"(?s)<w:p[ >].*?</w:p>").unwrap();
    let run = Regex::new(r"(?s)<w:t(?: [^>]*)?>(.*?)</w:t>").unwrap();
    para.find_iter(&xml)
        .map(|p| {
            collapse(&unescape(
                &run.captures_iter(p.as_str())
                    .map(|c| c[1].to_string())
                    .collect::<String>(),
            ))
        })
        .filter(|t| !t.is_empty())
        .collect()
}

fn read_entry(zip: &mut ZipArchive<impl Read + Seek>, name: &str) -> String {
    let mut text = String::new();
    zip.by_name(name)
        .unwrap_or_else(|e| panic!("entry {name}: {e}"))
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// Paragraph-level text of every chapter `.xhtml` of an EPUB, in name order.
fn epub_paragraphs(path: &Path) -> Vec<String> {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = ZipArchive::new(file).expect("a ZIP archive");
    let mut names: Vec<String> = zip
        .file_names()
        .map(|n| n.expect("entry name").to_string())
        .filter(|n| n.ends_with(".xhtml") && n.contains("text/") && !n.contains("title_page"))
        .collect();
    names.sort();
    let block =
        Regex::new(r"(?s)<(p|figcaption|div class=.caption.)[ >].*?</(p|figcaption|div)>").unwrap();
    let tag = Regex::new(r"(?s)<[^>]*>").unwrap();
    let mut out = Vec::new();
    for name in names {
        let xhtml = read_entry(&mut zip, &name);
        for b in block.find_iter(&xhtml) {
            let t = collapse(&unescape(&tag.replace_all(b.as_str(), "")));
            if !t.is_empty() {
                out.push(t);
            }
        }
    }
    out
}

/// Float captions (`Figure N.M: Fig X`) and the reference paragraph, in
/// document order, from paragraph-level text.
fn captions_and_refs(paras: &[String]) -> (Vec<String>, String) {
    let caption = Regex::new(r"^(Figure \S+:) (Fig [A-H])$").unwrap();
    let captions = paras
        .iter()
        .filter_map(|p| caption.captures(p).map(|c| format!("{} {}", &c[1], &c[2])))
        .collect();
    let refs = paras
        .iter()
        .find(|p| p.starts_with("REFS"))
        .unwrap_or_else(|| panic!("no REFS paragraph in {paras:#?}"))
        .clone();
    (captions, refs)
}

fn render_both(extra_yml: &str) -> ((Vec<String>, String), (Vec<String>, String)) {
    let temp = TempDir::new().unwrap();
    let dir = canonical(temp.path());
    write_book(&dir, extra_yml);
    let docx = render(&dir, "docx");
    let epub = render(&dir, "epub");
    (
        captions_and_refs(&docx_paragraphs(&docx)),
        captions_and_refs(&epub_paragraphs(&epub)),
    )
}

/// The docx oracle: per-chapter float numbers, appendix letters, and
/// references that agree with the captions.
#[test]
fn docx_book_is_the_oracle() {
    let ((captions, refs), _) = render_both("");
    assert_eq!(
        captions,
        [
            "Figure 1.1: Fig A",
            "Figure 2.1: Fig B",
            "Figure 3.1: Fig C",
            "Figure A.1: Fig F",
            "Figure B.1: Fig G",
            "Figure C.1: Fig H",
        ]
    );
    assert_eq!(
        refs,
        "REFS Figure 1.1 | Figure 2.1 | Figure 3.1 | Figure A.1 | Figure B.1 | \
         Chapter 1 | Chapter 3 | Appendix A REFS-END"
    );
}

/// EPUB captions agree with docx.
#[test]
fn epub_captions_agree_with_docx() {
    let ((docx, _), (epub, _)) = render_both("");
    assert_eq!(epub, docx);
}

/// EPUB reference text agrees with the captions and with docx.
#[test]
fn epub_references_agree_with_docx() {
    let ((_, docx), (_, epub)) = render_both("");
    assert_eq!(epub, docx);
}

/// Divergence case: `crossref: {chapters: false}` gives book-wide float
/// numbers; both formats must keep captions and references in step.
#[test]
fn epub_and_docx_agree_with_chapters_false() {
    let ((dc, dr), (ec, er)) = render_both("crossref:\n  chapters: false\n");
    assert_eq!(ec, dc);
    assert_eq!(er, dr);
}

/// Within EPUB itself, every reference reads the number its caption shows.
#[test]
fn epub_references_match_epub_captions() {
    let (_, (captions, refs)) = render_both("");
    for (id, label) in [
        ("Fig A", "REFS "),
        ("Fig B", " | "),
        ("Fig C", " | "),
        ("Fig F", " | "),
        ("Fig G", " | "),
    ] {
        let caption = captions
            .iter()
            .find(|c| c.ends_with(id))
            .unwrap_or_else(|| panic!("no caption for {id} in {captions:#?}"));
        let number = caption
            .trim_end_matches(id)
            .trim_end()
            .trim_end_matches(':');
        assert!(
            refs.contains(&format!("{label}{number}")),
            "reference text {refs:?} should contain {label:?}{number:?} for {id}"
        );
    }
}

/// An EPUB book with `crossref-numbering: external` set explicitly is
/// accepted by the `main.lua` guard, which rejects only LaTeX and Typst.
#[test]
fn epub_book_with_external_numbering_is_accepted() {
    let temp = TempDir::new().unwrap();
    let dir = canonical(temp.path());
    write_book(&dir, "crossref-numbering: external\n");
    let epub = render(&dir, "epub");
    assert!(!epub_paragraphs(&epub).is_empty());
}
