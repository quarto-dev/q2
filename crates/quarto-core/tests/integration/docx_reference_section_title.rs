/*
 * tests/integration/docx_reference_section_title.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Issue #1674: `reference-section-title` heads the bibliography in a docx
 * with no `#refs` div, as Pandoc's citeproc does. (Issue #1314 covers the
 * authored `#refs` div, which keeps its own heading.)
 */

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use regex::Regex;
use tempfile::TempDir;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// Render `front` + `body` to docx and return each paragraph as
/// `<style>: <text>`.
fn docx_paragraphs(dir: &Path, front: &str, body: &str) -> Vec<String> {
    std::fs::write(
        dir.join("refs.bib"),
        "@book{doe2020,author={Doe, Jane},title={Sample},year={2020}}\n",
    )
    .unwrap();
    let input = dir.join("doc.qmd");
    std::fs::write(
        &input,
        format!("---\nbibliography: refs.bib\n{front}---\n\n{body}"),
    )
    .unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let out = render_document_to_file(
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
    .output_path;

    let mut zip = zip::ZipArchive::new(std::fs::File::open(out).unwrap()).expect("a ZIP archive");
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .expect("document.xml")
        .read_to_string(&mut xml)
        .unwrap();

    let para = Regex::new(r"(?s)<w:p[ >].*?</w:p>").unwrap();
    let style = Regex::new(r#"<w:pStyle w:val="([^"]*)""#).unwrap();
    let run = Regex::new(r"(?s)<w:t(?: [^>]*)?>(.*?)</w:t>").unwrap();
    para.find_iter(&xml)
        .map(|p| {
            let style = style
                .captures(p.as_str())
                .map_or("", |c| c.get(1).unwrap().as_str());
            let text: String = run
                .captures_iter(p.as_str())
                .map(|c| c[1].to_string())
                .collect();
            format!("{style}: {text}")
        })
        .collect()
}

#[test]
fn title_heads_the_appended_bibliography() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        docx_paragraphs(
            dir.path(),
            "reference-section-title: Sources\nnumber-sections: true\n",
            "# Intro\n\nText [@doe2020].\n"
        ),
        [
            "Heading1: 1. Intro",
            "FirstParagraph: Text (Doe 2020).",
            "Heading1: Sources",
            "Bibliography: Doe, Jane. 2020. Sample.",
        ]
    );
}

#[test]
fn authored_refs_div_gets_no_second_heading() {
    let dir = TempDir::new().unwrap();
    assert_eq!(
        docx_paragraphs(
            dir.path(),
            "reference-section-title: Sources\n",
            "Text [@doe2020].\n\n# Mine\n\n::: {#refs}\n:::\n"
        ),
        [
            "FirstParagraph: Text (Doe 2020).",
            "Heading1: Mine",
            "Bibliography: Doe, Jane. 2020. Sample.",
        ]
    );
}
