/*
 * tests/integration/crossref_sec_ref_docx.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1475: `@sec-` references in docx output dropped the top section
 * number ("Section , Section 1 and Section 1.1" instead of "Section 2,
 * Section 2.1 and Section 2.1.1").
 */

//! `@sec-` reference text on the docx (Pandoc-hybrid) leg.
//!
//! The shim formats a resolved `sec` reference with Quarto 1's
//! `sectionNumber`, which only renders the top component when
//! `crossref.maxHeading == 1`. Quarto 1 lowers `maxHeading` to the
//! shallowest heading level in `normalize/flags.lua`, but that pass runs
//! after the shim, so the shim needs Q2's own value (the document's
//! `CrossrefIndex::max_heading`). These tests drive the real entry point
//! (`render_document_to_file` to docx) and read the reference text back
//! out of the docx; the expected strings are what Q2's HTML leg renders
//! for the same sources.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::pandoc_filters::harness::assert_pandoc_available;
use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// The GH #1475 reproduction body: H1-led, refs to an H1, an H2 and an H3.
const H1_BODY: &str = "# One {#sec-one}\n\n\
See @sec-two, @sec-two-a and @sec-deep.\n\n\
# Two {#sec-two}\n\n\
## Two A {#sec-two-a}\n\n\
### Deep {#sec-deep}\n\n\
Text.\n";

fn project(source: &str) -> (TempDir, PathBuf) {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    std::fs::write(dir.join("doc.qmd"), source).unwrap();
    (temp, dir)
}

/// Converts a docx file back to plain text via a real `pandoc` subprocess.
fn docx_to_plain(docx_path: &Path) -> String {
    let output = std::process::Command::new("pandoc")
        .args(["-f", "docx", "-t", "plain", "--wrap=none"])
        .arg(docx_path)
        .output()
        .expect("failed to execute pandoc for docx->plain conversion");
    assert!(
        output.status.success(),
        "docx->plain conversion should succeed, stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Renders `source` to docx through `render_document_to_file` and returns
/// the paragraph that starts with "See ", with NBSPs folded to spaces.
fn render_docx_see_line(source: &str) -> String {
    assert_pandoc_available();
    let (_temp, dir) = project(source);
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let result = render_document_to_file(
        &dir.join("doc.qmd"),
        "docx",
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .expect("docx render");
    let plain = docx_to_plain(&result.output_path);
    plain
        .lines()
        .find(|l| l.starts_with("See "))
        .unwrap_or_else(|| panic!("no \"See \" line in docx text:\n{plain}"))
        .replace('\u{a0}', " ")
}

#[test]
fn h1_led_document_keeps_top_section_number() {
    assert_eq!(
        render_docx_see_line(H1_BODY),
        "See Section 2, Section 2.1 and Section 2.1.1."
    );
}

#[test]
fn h1_led_document_with_number_sections_keeps_top_section_number() {
    let source = format!("---\nnumber-sections: true\n---\n\n{H1_BODY}");
    assert_eq!(
        render_docx_see_line(&source),
        "See Section 2, Section 2.1 and Section 2.1.1."
    );
}

/// `crossref.chapters` already worked (Quarto 1's `options.lua` forces
/// `maxHeading = 1`); guards it against regressing.
#[test]
fn chapters_mode_uses_chapter_prefix_and_full_numbers() {
    let source = format!("---\ncrossref:\n  chapters: true\n---\n\n{H1_BODY}");
    assert_eq!(
        render_docx_see_line(&source),
        "See Chapter 2, Section 2.1 and Section 2.1.1."
    );
}

/// An H2-led document (`max_heading == 2`): the always-zero H1 component
/// must stay hidden ("2", not "0.2").
#[test]
fn h2_led_document_omits_the_empty_top_component() {
    let source = "## One {#sec-one}\n\n\
See @sec-two and @sec-two-a.\n\n\
## Two {#sec-two}\n\n\
### Two A {#sec-two-a}\n\n\
Text.\n";
    assert_eq!(
        render_docx_see_line(source),
        "See Section 2 and Section 2.1."
    );
}
