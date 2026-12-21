/*
 * tests/integration/path_key_tables.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Format-extensions plan 1.4 (G20 part a): an extension format's
 * path-valued keys (here `csl`) are rebased from the extension directory
 * to the document, so the extension's bundled file is found.
 */

//! `csl` set by an extension format renders from a document elsewhere.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::render_to_file::RenderToFileOptions;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

/// A numeric CSL style: in-text `[<citation-number>]`. The default style
/// is author-date, so `[1]` in the output proves this file was loaded.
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

const REFS_JSON: &str = r#"[
  {
    "id": "knuth1984",
    "type": "book",
    "author": [{ "family": "Knuth", "given": "Donald E." }],
    "title": "The TeXbook",
    "issued": { "date-parts": [[1984]] },
    "publisher": "Addison-Wesley"
  }
]
"#;

#[test]
fn extension_format_csl_renders_from_a_document_elsewhere() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    write(
        &project_dir.join("_extensions/acme/_extension.yml"),
        "title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    html:\n      csl: style.csl\n",
    );
    write(&project_dir.join("_extensions/acme/style.csl"), NUMERIC_CSL);
    write(&project_dir.join("docs/nested/refs.json"), REFS_JSON);
    let input_path = project_dir.join("docs/nested/paper.qmd");
    write(
        &input_path,
        "---\ntitle: Paper\nformat: acme-html\nbibliography: refs.json\nfilters:\n  - citeproc\n---\n\nA citation [@knuth1984].\n",
    );

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let result = quarto_core::render_to_file::render_document_to_file(
        &input_path,
        "acme-html",
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .expect("an extension csl must resolve from the extension directory");

    let html = std::fs::read_to_string(&result.output_path)
        .unwrap_or_else(|e| panic!("expected {}: {e}", result.output_path.display()));
    assert!(
        html.contains("[1]"),
        "the extension's numeric CSL must style the citation: {html}"
    );
}
