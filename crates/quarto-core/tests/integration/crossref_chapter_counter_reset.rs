/*
 * tests/integration/crossref_chapter_counter_reset.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * DOCX book plan 1.1: in `crossref: {chapters: true}` mode every numbered
 * level-1 heading starts a new chapter, so the per-type counters restart
 * (Quarto 1: `crossref/index.lua` `indexNextChapter`). Caption text and
 * reference text must agree in docx, EPUB, and HTML single documents.
 *
 * These tests drive `render_document_to_file`, the entry `q2 render` uses.
 */

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use regex::Regex;
use tempfile::TempDir;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// A 1x1 transparent PNG, so `![cap](a.png)` renders as a real figure.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xff, 0xff, 0x3f,
    0x00, 0x05, 0xfe, 0x02, 0xfe, 0xa7, 0x35, 0x81, 0x84, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

const SOURCE: &str = "---
title: Doc
crossref:
  chapters: true
---

# One

![First](a.png){#fig-a}

![Second](a.png){#fig-a2}

Refs: @fig-a and @fig-a2.

# Two

![Third](a.png){#fig-b}

Ref: @fig-b.
";

fn render(dir: &Path, format: &str) -> PathBuf {
    std::fs::write(dir.join("a.png"), PNG).unwrap();
    let input = dir.join("doc.qmd");
    std::fs::write(&input, SOURCE).unwrap();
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

/// Visible text of each `<w:p>` paragraph: its `<w:t>` runs joined.
fn docx_paragraphs(path: &Path) -> Vec<String> {
    let xml = zip_entry(path, "word/document.xml");
    let para = Regex::new(r"(?s)<w:p[ >].*?</w:p>").unwrap();
    let run = Regex::new(r"(?s)<w:t(?: [^>]*)?>(.*?)</w:t>").unwrap();
    para.find_iter(&xml)
        .map(|p| {
            run.captures_iter(p.as_str())
                .map(|c| c[1].to_string())
                .collect::<String>()
        })
        .map(|t| t.replace('\u{a0}', " "))
        .collect()
}

fn strip_tags(html: &str) -> String {
    Regex::new(r"(?s)<[^>]*>")
        .unwrap()
        .replace_all(html, "")
        .replace("&#160;", " ")
        .replace("&nbsp;", " ")
        .replace('\u{a0}', " ")
}

fn lines_with<'a>(lines: &'a [String], needle: &str) -> Vec<&'a String> {
    lines.iter().filter(|l| l.contains(needle)).collect()
}

#[test]
fn docx_chapters_mode_numbers_floats_per_chapter() {
    let dir = TempDir::new().unwrap();
    let out = render(dir.path(), "docx");
    let paras = docx_paragraphs(&out);
    let joined = paras.join("\n");
    for caption in [
        "Figure 1.1: First",
        "Figure 1.2: Second",
        "Figure 2.1: Third",
    ] {
        assert!(
            joined.contains(caption),
            "missing caption {caption:?} in:\n{joined}"
        );
    }
    assert_eq!(
        lines_with(&paras, "Refs: ").first().map(|s| s.as_str()),
        Some("Refs: Figure 1.1 and Figure 1.2."),
        "paragraphs:\n{joined}"
    );
    assert_eq!(
        lines_with(&paras, "Ref: ").first().map(|s| s.as_str()),
        Some("Ref: Figure 2.1."),
        "paragraphs:\n{joined}"
    );
}

#[test]
fn epub_caption_and_reference_text_agree() {
    let dir = TempDir::new().unwrap();
    let out = render(dir.path(), "epub");
    let file = std::fs::File::open(&out).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let names: Vec<String> = zip
        .file_names()
        .map(|n| n.unwrap().to_string())
        .filter(|n| n.ends_with(".xhtml") && !n.contains("nav"))
        .collect();
    let mut text = String::new();
    for n in names {
        let mut e = zip.by_name(&n).unwrap();
        let mut s = String::new();
        e.read_to_string(&mut s).unwrap();
        text.push_str(&strip_tags(&s));
        text.push('\n');
    }
    assert!(text.contains("Figure 2.1: Third"), "captions:\n{text}");
    assert!(
        text.contains("Ref: Figure 2.1."),
        "reference text must equal its caption:\n{text}"
    );
    assert!(
        text.contains("Refs: Figure 1.1 and Figure 1.2."),
        "references:\n{text}"
    );
}

#[test]
fn html_chapters_mode_shows_live_chapter_number() {
    let dir = TempDir::new().unwrap();
    let out = render(dir.path(), "html");
    let text = strip_tags(&std::fs::read_to_string(out).unwrap());
    for s in [
        "Figure 1.1: First",
        "Figure 1.2: Second",
        "Figure 2.1: Third",
        "Refs: Figure 1.1 and Figure 1.2.",
        "Ref: Figure 2.1.",
    ] {
        assert!(text.contains(s), "missing {s:?} in:\n{text}");
    }
}
