/*
 * tests/integration/docx_custom_properties.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1650: Pandoc's docx writer turns every metadata key it doesn't map to
 * a core property into a custom document property (`docProps/custom.xml`).
 * The keys Quarto sets for its own use must not reach it; the user's own
 * front-matter keys must.
 */

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use regex::Regex;
use tempfile::TempDir;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// The `name` of every custom property in the rendered docx (empty when the
/// archive has no `docProps/custom.xml`).
fn custom_property_names(qmd: &str) -> Vec<String> {
    let temp = TempDir::new().unwrap();
    let input = temp.path().join("doc.qmd");
    std::fs::write(&input, qmd).unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let output = render_document_to_file(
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
    custom_xml_names(&output)
}

fn custom_xml_names(docx: &Path) -> Vec<String> {
    let file = std::fs::File::open(docx).unwrap();
    let mut zip = zip::ZipArchive::new(file).expect("a ZIP archive");
    let Ok(mut entry) = zip.by_name("docProps/custom.xml") else {
        return Vec::new();
    };
    let mut xml = String::new();
    entry.read_to_string(&mut xml).unwrap();
    let name = Regex::new(r#"<property [^>]*\bname="([^"]*)""#).unwrap();
    let mut names: Vec<String> = name.captures_iter(&xml).map(|c| c[1].to_string()).collect();
    names.sort();
    names
}

/// The keys q2 and the vendored filters set for their own use (the list in
/// GH #1650).
const INTERNAL_KEYS: &[&str] = &[
    "biblio-config",
    "format",
    "header-includes",
    "include-after",
    "include-before",
    "labels",
    "listing-item",
    "pagetitle",
    "quarto",
    "quarto-template-params",
    "rendered",
];

#[test]
fn docx_custom_properties_omit_internal_metadata() {
    let names = custom_property_names("---\ntitle: t\nformat: docx\n---\n\nBody.\n");
    for key in INTERNAL_KEYS {
        assert!(
            !names.iter().any(|n| n == key),
            "internal key `{key}` is a custom property: {names:?}"
        );
    }
}

#[test]
fn docx_custom_properties_keep_user_metadata() {
    let names =
        custom_property_names("---\ntitle: t\nformat: docx\nsource-commit: abc123\n---\n\nBody.\n");
    assert_eq!(names, vec!["source-commit".to_string()]);
}
