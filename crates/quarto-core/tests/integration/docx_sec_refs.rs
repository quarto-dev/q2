/*
 * tests/integration/docx_sec_refs.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * DOCX book plan 1.3: `@sec-` references in a docx read `Section 1`,
 * `Section 1.1`, `Chapter N` as Quarto 1 does (oracle run 2026-12-05),
 * whether or not `number-sections` is on. The expected strings are
 * hard-coded from that oracle.
 */

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use regex::Regex;
use tempfile::TempDir;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn render_docx(dir: &Path, qmd: &str) -> PathBuf {
    let input = dir.join("doc.qmd");
    std::fs::write(&input, qmd).unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    render_document_to_file(
        &input,
        "docx",
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("render to docx: {e:?}"))
    .output_path
}

fn document_xml(path: &Path) -> String {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = zip::ZipArchive::new(file).expect("a ZIP archive");
    let mut entry = zip.by_name("word/document.xml").expect("document.xml");
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    text
}

/// Text of every paragraph that is not a heading, runs joined, with
/// non-breaking spaces normalized to plain spaces.
fn body_paragraphs(path: &Path) -> Vec<String> {
    let xml = document_xml(path);
    let para = Regex::new(r"(?s)<w:p[ >].*?</w:p>").unwrap();
    let heading = Regex::new(r#"<w:pStyle w:val="Heading\d""#).unwrap();
    let run = Regex::new(r"(?s)<w:t(?: [^>]*)?>(.*?)</w:t>").unwrap();
    para.find_iter(&xml)
        .filter(|p| !heading.is_match(p.as_str()))
        .map(|p| {
            run.captures_iter(p.as_str())
                .map(|c| c[1].to_string())
                .collect::<String>()
                .replace('\u{a0}', " ")
        })
        .collect()
}

fn doc(front: &str) -> String {
    format!(
        "---\ntitle: Doc\n{front}---\n\n\
         # A {{#sec-a}}\n\nText.\n\n## C {{#sec-c}}\n\nText.\n\n\
         # B {{#sec-b}}\n\nText.\n\n## D {{#sec-d}}\n\nText.\n\n\
         REFS @sec-a | @sec-c | @sec-b | @sec-d END\n"
    )
}

fn refs_paragraph(path: &Path) -> String {
    body_paragraphs(path)
        .into_iter()
        .find(|p| p.starts_with("REFS"))
        .expect("the references paragraph")
}

const EXPECTED: &str = "REFS Section 1 | Section 1.1 | Section 2 | Section 2.1 END";

#[test]
fn sec_refs_read_section_numbers_with_number_sections_on() {
    let dir = TempDir::new().unwrap();
    let out = render_docx(dir.path(), &doc("number-sections: true\n"));
    assert_eq!(refs_paragraph(&out), EXPECTED);
}

#[test]
fn sec_refs_read_section_numbers_with_number_sections_off() {
    let dir = TempDir::new().unwrap();
    let out = render_docx(dir.path(), &doc("number-sections: false\n"));
    assert_eq!(refs_paragraph(&out), EXPECTED);
}

/// Guard: chapters mode already reads correctly before plan 1.3 (observed
/// 2026-12-05); it must keep doing so.
#[test]
fn sec_refs_in_chapters_mode_read_chapter_and_section() {
    let dir = TempDir::new().unwrap();
    let out = render_docx(
        dir.path(),
        &doc("number-sections: true\ncrossref:\n  chapters: true\n"),
    );
    assert_eq!(
        refs_paragraph(&out),
        "REFS Chapter 1 | Section 1.1 | Chapter 2 | Section 2.1 END"
    );
}

/// A heading left bare by `number-depth: 2` still resolves to its number
/// (Quarto 1, run 2026-12-05).
#[test]
fn sec_ref_to_heading_below_number_depth_still_reads_a_number() {
    let dir = TempDir::new().unwrap();
    let qmd = "---\ntitle: Doc\nnumber-sections: true\nnumber-depth: 2\n---\n\n\
               # A\n\n## B\n\n### C {#sec-c}\n\nText.\n\nSee @sec-c.\n";
    let out = render_docx(dir.path(), qmd);
    let p = body_paragraphs(&out)
        .into_iter()
        .find(|p| p.starts_with("See"))
        .unwrap();
    assert_eq!(p, "See Section 1.1.1.");
}
