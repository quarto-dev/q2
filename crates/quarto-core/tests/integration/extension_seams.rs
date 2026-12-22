/*
 * tests/integration/extension_seams.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 3.4 of the format-extensions epic: a selected format whose bundle lists
 * `revealjs-plugins` warns (Q-16-18), because q2 cannot apply plugins yet.
 */

use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{
    RenderToFileOptions, RenderToFileResult, render_document_to_file,
};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

/// Render `doc.qmd` to `target` in a project with one extension `acme` whose manifest holds
/// `formats` and a plugin file at `_extensions/acme/plug.js`.
fn render(formats: &str, target: &str) -> RenderToFileResult {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    write(
        &root.join("_extensions/acme/_extension.yml"),
        &format!("title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n{formats}"),
    );
    write(&root.join("_extensions/acme/plug.js"), "// plugin\n");
    let doc = root.join("doc.qmd");
    write(&doc, "---\ntitle: T\n---\n\n## Heading\n\nText.\n");
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
    render_document_to_file(
        &doc,
        target,
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some(target),
    )
    .unwrap_or_else(|e| panic!("{e:?}"))
}

fn q16_18(result: &RenderToFileResult) -> Vec<String> {
    result
        .render_output
        .diagnostics
        .iter()
        .filter(|d| d.code.as_deref() == Some("Q-16-18"))
        .map(|d| format!("{d:?}"))
        .collect()
}

#[test]
fn selected_format_with_plugins_warns_once() {
    let result = render(
        "    revealjs:\n      revealjs-plugins:\n        - plug.js\n        - plug.js\n",
        "acme-revealjs",
    );
    let warnings = q16_18(&result);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("acme"), "{}", warnings[0]);
    assert!(warnings[0].contains("plug.js"), "{}", warnings[0]);
}

#[test]
fn bundle_without_plugins_is_silent() {
    let result = render("    revealjs:\n      theme: dark\n", "acme-revealjs");
    assert!(q16_18(&result).is_empty());
}

#[test]
fn non_selected_format_listing_plugins_is_silent() {
    let result = render(
        "    revealjs:\n      theme: dark\n    html:\n      revealjs-plugins:\n        - plug.js\n",
        "acme-revealjs",
    );
    assert!(q16_18(&result).is_empty());
}
