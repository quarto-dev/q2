//! Plan 1.5: characterization of `PandocWriteStage::prepare`'s order of side
//! effects and of the generic (hook-free) path, run through
//! `render_pandoc_request`. These pin behavior the per-target hook split must
//! keep byte for byte.

use std::path::Path;

use super::pandoc_request_typst::{render_with, scratch};

fn write_doc(root: &Path, qmd: &str) -> std::path::PathBuf {
    let doc = root.join("doc.qmd");
    std::fs::write(&doc, qmd).unwrap();
    doc
}

fn input_json(request: &quarto_core::pandoc_request::PandocRequest) -> String {
    let file = request
        .files
        .iter()
        .find(|f| f.path.ends_with("pandoc-input.json"))
        .expect("pandoc-input.json is a request file");
    String::from_utf8(file.bytes.clone()).unwrap()
}

/// Section numbering mutates the metadata before the wire-format cut, so the
/// serialized AST the request carries has `section-numbering`; the heading
/// shift is computed from the same document.
#[test]
fn typst_section_numbering_reaches_the_serialized_metadata() {
    let (_guard, root) = scratch();
    let doc = write_doc(
        &root,
        "---\ntitle: T\nnumber-sections: true\n---\n\n## Two\n\nText.\n",
    );
    let out = render_with(&doc, "typst", None);
    assert!(out.error.is_none(), "{:?}", out.error);
    let request = out.request.expect("request");
    assert!(
        input_json(&request).contains("section-numbering"),
        "section-numbering missing from the serialized metadata"
    );
    let i = request
        .argv
        .iter()
        .position(|a| a == "--shift-heading-level-by")
        .expect("shift flag");
    assert_eq!(request.argv[i + 1], "-1");
}

/// The typst citation check aborts `prepare` before a request exists, even
/// when earlier steps (section numbering) already ran: diagnostics, no request.
#[test]
fn typst_citation_check_aborts_before_the_request_is_built() {
    let (_guard, root) = scratch();
    let doc = write_doc(
        &root,
        "---\ntitle: T\nnumber-sections: true\nreferences:\n  - id: smith\n    type: book\n    title: A Book\n    author:\n      - family: Smith\n        given: J\n    issued: 2020\n---\n\n# One\n\nSee @smith.\n",
    );
    let out = render_with(&doc, "typst", None);
    assert!(out.request.is_none(), "a failing document has no request");
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("Q-21-5")),
        "{:?}",
        out.diagnostics
    );
}

/// A target with no hooks (pptx) takes the generic path: no typst template
/// files, no `-citations` writer suffix, no shift flag, the final output path.
#[test]
fn hookless_target_takes_the_generic_path() {
    let (_guard, root) = scratch();
    let doc = write_doc(&root, "---\ntitle: T\n---\n\n# Hi\n\nSome text.\n");
    let out = render_with(&doc, "pptx", None);
    assert!(out.error.is_none(), "{:?}", out.error);
    let request = out.request.expect("request");
    assert_eq!(request.writer, "pptx");
    assert!(
        request.output_path.ends_with("/doc.pptx"),
        "{}",
        request.output_path
    );
    assert!(!request.argv.iter().any(|a| a == "--template"));
    assert!(!request.argv.iter().any(|a| a == "--shift-heading-level-by"));
    assert!(!request.argv.iter().any(|a| a == "--defaults"));
    let names: Vec<_> = request
        .files
        .iter()
        .filter_map(|f| f.path.rsplit('/').next())
        .collect();
    assert!(names.contains(&"pandoc-input.json"), "{names:?}");
    assert!(names.contains(&"pandoc-filter-deps.txt"), "{names:?}");
    assert_eq!(names.len(), 2, "no extra request files: {names:?}");
    assert!(request.typst_available_fonts.is_none());
}
