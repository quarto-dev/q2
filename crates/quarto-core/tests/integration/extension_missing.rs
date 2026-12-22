/*
 * tests/integration/extension_missing.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 2.4 of the format-extensions epic: a format naming a missing extension fails the
 * render (Q-16-14), and an installed extension without the format warns (Q-16-15).
 */

//! Each test renders a real document through `render_document_to_file`.

use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{
    RenderToFileOptions, RenderToFileResult, render_document_to_file,
};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

/// Render `doc.qmd` to `target` in a project holding the given `_extensions/<dir>/` manifests.
fn render(
    extensions: &[(&str, &str)],
    target: &str,
    book: bool,
) -> Result<RenderToFileResult, String> {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let kind = if book { "book" } else { "default" };
    write(
        &root.join("_quarto.yml"),
        &format!("quarto-required: \"^2\"\nproject:\n  type: {kind}\n"),
    );
    for (dir, manifest) in extensions {
        write(
            &root.join("_extensions").join(dir).join("_extension.yml"),
            manifest,
        );
    }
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
    .map_err(|e| format!("{e:?}"))
}

fn manifest(formats: &str) -> String {
    format!("title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n{formats}")
}

fn codes(result: &RenderToFileResult) -> Vec<String> {
    result
        .render_output
        .diagnostics
        .iter()
        .filter_map(|d| d.code.clone())
        .collect()
}

#[test]
fn missing_extension_fails_with_not_installed_wording() {
    let err = render(&[], "nosuch-html", false).expect_err("must fail");
    assert!(err.contains("Q-16-14"), "{err}");
    assert!(
        err.contains("Unable to read the extension 'nosuch'"),
        "{err}"
    );
    assert!(err.contains("is installed"), "{err}");
}

#[test]
fn extension_without_the_format_warns_and_renders_bare() {
    let m = manifest("    pdf:\n      toc: true\n");
    let result = render(&[("acme", &m)], "acme-html", false).expect("renders");
    assert!(
        codes(&result).contains(&"Q-16-15".to_string()),
        "{:?}",
        codes(&result)
    );
    let diag = result
        .render_output
        .diagnostics
        .iter()
        .find(|d| d.code.as_deref() == Some("Q-16-15"))
        .unwrap();
    let text = format!("{diag:?}");
    assert!(text.contains("acme") && text.contains("pdf"), "{text}");
    // The render itself succeeded (bare format), so there is an output path.
    assert!(result.output_path.extension().is_some());
}

#[test]
fn extension_with_the_format_is_silent() {
    let m = manifest("    html:\n      toc: true\n");
    let result = render(&[("acme", &m)], "acme-html", false).expect("renders");
    assert!(!codes(&result).contains(&"Q-16-15".to_string()));
}

#[test]
fn quarto_required_mismatch_reports_failed_to_load() {
    let m = format!(
        "quarto-required: \">=99\"\n{}",
        manifest("    html:\n      toc: true\n")
    );
    let err = render(&[("acme", &m)], "acme-html", false).expect_err("must fail");
    assert!(err.contains("Q-16-14"), "{err}");
    assert!(err.contains("failed to load"), "{err}");
    assert!(err.contains("Q-16-1"), "{err}");
}

#[test]
fn broken_manifest_reports_failed_to_load() {
    let err = render(&[("acme", "title: [unclosed\n")], "acme-html", false).expect_err("must fail");
    assert!(
        err.contains("Q-16-14") && err.contains("failed to load"),
        "{err}"
    );
}

#[test]
fn load_failure_is_not_fatal_when_not_named() {
    let result = render(&[("acme", "title: [unclosed\n")], "html", false).expect("renders");
    // The project pass reports the warning (`config_diagnostics`) and the document pass drops
    // its duplicate (plan 3.1a), so the render result itself no longer carries it; the
    // single-print guarantee is pinned in `extension_discovery_once`.
    assert!(!codes(&result).contains(&"Q-16-14".to_string()));
}

#[test]
fn bare_typst_in_a_book_does_not_trigger_the_check() {
    // The bundled `orange-book` extension serves bare `typst` in a book project.
    let result = render(&[], "typst", true);
    if let Err(e) = result {
        assert!(!e.contains("Q-16-14") && !e.contains("Q-16-15"), "{e}");
    }
}
