/*
 * tests/integration/lua_doc_language.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1569: `quarto.doc.language` in Lua filters.
 */

//! Quarto 1 hands Lua filters the resolved language strings as
//! `quarto.doc.language`; extensions (the bundled orange-book one among
//! them) read localized titles from it. q2 resolves the same table in
//! LanguageResolveStage, before user filters run, so a filter must see it
//! there too.
//!
//! Renders through `render_document_to_file`, the entry point `q2 render`
//! uses, with a real filter file on disk.

use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;

/// The issue's probe, writing into the document instead of stderr so the
/// test can read it from the HTML.
const FILTER: &str = r#"function Pandoc(doc)
  local language = quarto.doc.language
  local value = tostring(language and language['toc-title-document'])
  doc.blocks:insert(pandoc.Para({ pandoc.Str('probe:' .. value) }))
  return doc
end
"#;

fn render(qmd: &str) -> String {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    std::fs::write(dir.join("probe.lua"), FILTER).unwrap();
    let input = dir.join("test.qmd");
    std::fs::write(&input, qmd).unwrap();

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let result = render_document_to_file(
        &input,
        "html",
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .expect("render must succeed");
    std::fs::read_to_string(&result.output_path).unwrap()
}

#[test]
fn filter_sees_resolved_language_terms() {
    let html = render("---\ntitle: Lua\nlang: fr\nfilters: [probe.lua]\n---\n\nText.\n");
    assert!(
        html.contains("probe:Table des matières"),
        "quarto.doc.language must hold the French terms:\n{html}"
    );
}

#[test]
fn filter_sees_english_terms_by_default() {
    let html = render("---\ntitle: Lua\nfilters: [probe.lua]\n---\n\nText.\n");
    assert!(
        html.contains("probe:Table of contents"),
        "quarto.doc.language must hold the English terms:\n{html}"
    );
}
