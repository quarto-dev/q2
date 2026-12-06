/*
 * tests/integration/docx_heading_numbers.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * DOCX book plan 1.2: a docx rendered with `number-sections: true` carries
 * the section numbers in the heading text, as Quarto 1's `sections.lua`
 * writes them (`1. One`, `1.1 Sub`). Appendix wording
 * (`crossref.appendix-title`, `crossref.appendix-delim`) is shared by the
 * docx and HTML headings.
 *
 * Expected strings are hard-coded: no other format numbers headings through
 * the same path today.
 */

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use regex::Regex;
use tempfile::TempDir;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn render(dir: &Path, qmd: &str, format: &str) -> PathBuf {
    let input = dir.join("doc.qmd");
    std::fs::write(&input, qmd).unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    render_document_to_file(
        &input,
        format,
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("render to {format}: {e:?}"))
    .output_path
}

fn zip_entry(path: &Path, name: &str) -> String {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = zip::ZipArchive::new(file).expect("a ZIP archive");
    let mut entry = zip.by_name(name).unwrap_or_else(|_| panic!("no {name}"));
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    text
}

/// The text of each heading paragraph (`Heading1`..`Heading9` style): its
/// `w:t` runs joined, because the writer splits text across runs.
fn docx_headings(path: &Path) -> Vec<String> {
    let xml = zip_entry(path, "word/document.xml");
    let para = Regex::new(r"(?s)<w:p[ >].*?</w:p>").unwrap();
    let style = Regex::new(r#"<w:pStyle w:val="Heading\d""#).unwrap();
    let run = Regex::new(r"(?s)<w:t(?: [^>]*)?>(.*?)</w:t>").unwrap();
    para.find_iter(&xml)
        .filter(|p| style.is_match(p.as_str()))
        .map(|p| {
            run.captures_iter(p.as_str())
                .map(|c| c[1].to_string())
                .collect::<String>()
        })
        .collect()
}

const BODY: &str = "# Intro\n\n## Sub\n\n# Two\n";

fn doc(front: &str, body: &str) -> String {
    format!("---\ntitle: Doc\n{front}---\n\n{body}")
}

#[test]
fn docx_headings_carry_section_numbers() {
    let dir = TempDir::new().unwrap();
    let out = render(dir.path(), &doc("number-sections: true\n", BODY), "docx");
    assert_eq!(docx_headings(&out), ["1. Intro", "1.1 Sub", "2. Two"]);
}

#[test]
fn unnumbered_headings_get_no_number_and_are_not_counted() {
    let dir = TempDir::new().unwrap();
    let body = "# One\n\n# Skipped {.unnumbered}\n\n## Skipped sub {.unnumbered}\n\n# Two\n";
    let out = render(dir.path(), &doc("number-sections: true\n", body), "docx");
    assert_eq!(
        docx_headings(&out),
        ["1. One", "Skipped", "Skipped sub", "2. Two"]
    );
}

#[test]
fn number_depth_limits_numbered_levels() {
    let dir = TempDir::new().unwrap();
    let body = "# One\n\n## Two\n\n### Three\n";
    let out = render(
        dir.path(),
        &doc("number-sections: true\nnumber-depth: 2\n", body),
        "docx",
    );
    assert_eq!(docx_headings(&out), ["1. One", "1.1 Two", "Three"]);
}

/// Guard: passes before the change.
#[test]
fn number_sections_false_adds_nothing() {
    let dir = TempDir::new().unwrap();
    let out = render(dir.path(), &doc("", BODY), "docx");
    assert_eq!(docx_headings(&out), ["Intro", "Sub", "Two"]);
}

/// Guard: nothing stamps docx headings before this plan, and the attribute
/// must not survive after it.
#[test]
fn no_number_attribute_remains_on_docx_headings() {
    let dir = TempDir::new().unwrap();
    let out = render(dir.path(), &doc("number-sections: true\n", BODY), "docx");
    let xml = zip_entry(&out, "word/document.xml");
    assert!(!xml.contains("data-number"), "stray number attribute");
}

// ---------------------------------------------------------------------------
// Appendix wording chain, HTML headings (a single document has no appendix
// state, so these drive a book project; the docx side is covered by unit
// tests in `transforms/docx_heading_numbers.rs`).
// ---------------------------------------------------------------------------

fn write(path: &Path, contents: &str) {
    std::fs::write(path, contents).unwrap();
}

/// Render a one-chapter, one-appendix book to HTML and return the appendix
/// page's `h1.title` text, tags stripped and `&nbsp;` normalized.
fn book_appendix_title(crossref: &str, lang: &str) -> String {
    book_pages(crossref, lang).0
}

/// The appendix page's title text and chapter one's HTML (which references
/// the appendix heading).
fn book_pages(crossref: &str, lang: &str) -> (String, String) {
    use quarto_core::format::Format;
    use quarto_core::project::ProjectContext;
    use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};

    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    write(
        &dir.join("_quarto.yml"),
        &format!(
            "project:\n  type: book\nbook:\n  title: B\n  author: A\n  chapters:\n    - index.qmd\n    - ch1.qmd\n  appendices:\n    - app.qmd\n{lang}{crossref}"
        ),
    );
    write(&dir.join("index.qmd"), "---\ntitle: Home\n---\n\nHi.\n");
    write(&dir.join("ch1.qmd"), "# Chapter One\n\nSee @sec-app.\n");
    write(&dir.join("app.qmd"), "# App One {#sec-app}\n\nBody.\n");
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(&dir, runtime.as_ref()).unwrap();
    let project_type = project_type_for(&project);
    let format = Format::from_format_string("html").unwrap();
    let options = RenderToFileOptions::default();
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        format,
        "html",
        &options,
        runtime,
    );
    let summary = pollster::block_on(pipeline.run_with_book_support())
        .unwrap_or_else(|e| panic!("run_with_book_support failed: {e}"));
    let ch1 = summary
        .outputs
        .iter()
        .find(|o| o.output_path.file_stem().is_some_and(|s| s == "ch1"))
        .expect("ch1.html output");
    let ch1_html = std::fs::read_to_string(&ch1.output_path).unwrap();
    let out = summary
        .outputs
        .iter()
        .find(|o| o.output_path.file_stem().is_some_and(|s| s == "app"))
        .expect("app.html output");
    let html = std::fs::read_to_string(&out.output_path).unwrap();
    let h1 = Regex::new(r#"(?s)<h1 class="title">(.*?)</h1>"#).unwrap();
    let raw = h1.captures(&html).expect("h1.title")[1].to_string();
    let tags = Regex::new(r"<[^>]+>").unwrap();
    let title = tags
        .replace_all(&raw, "")
        .replace("&nbsp;", " ")
        .trim()
        .to_string();
    (title, ch1_html)
}

#[test]
fn appendix_default_wording() {
    assert_eq!(book_appendix_title("", ""), "Appendix A — App One");
}

#[test]
fn appendix_custom_title_and_delim_in_project_config() {
    let title = book_appendix_title(
        "crossref:\n  appendix-title: Annex\n  appendix-delim: \":\"\n",
        "",
    );
    assert_eq!(title, "Annex A: App One");
}

#[test]
fn appendix_title_markup_survives_in_project_config() {
    let title = book_appendix_title("crossref:\n  appendix-title: \"*Annex*\"\n", "");
    assert_eq!(title, "Annex A — App One");
}

#[test]
fn appendix_term_is_localized_without_options() {
    let title = book_appendix_title("", "lang: de\n");
    assert!(!title.starts_with("Appendix"), "got {title}");
}

/// Quarto 1: `appendix-title` changes the heading, not the reference text.
#[test]
fn appendix_options_leave_sec_references_alone() {
    let (title, ch1) = book_pages("crossref:\n  appendix-title: Annex\n", "");
    assert_eq!(title, "Annex A — App One");
    let tags = Regex::new(r"<[^>]+>").unwrap();
    let text = tags.replace_all(&ch1, "").replace('\u{a0}', " ");
    assert!(text.contains("See Appendix A"), "reference text: {text}");
}
