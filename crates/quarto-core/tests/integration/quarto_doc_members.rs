/*
 * tests/integration/quarto_doc_members.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 5.4 of the format-extensions epic: `quarto.doc.add_format_resource` and
 * `quarto.doc.include_file`, called from an extension's Lua filter.
 */

//! Each test renders a real document through `render_document_to_file`. The extension `qdm`
//! contributes `html` and `pdf` formats whose filter calls the two members.

use std::path::{Path, PathBuf};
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

fn fixture_cls() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/extensions/format-resources-cls/_extensions/fres/fresclass.cls");
    std::fs::read_to_string(p).unwrap()
}

/// A project with extension `qdm`: its filter registers `fresclass.cls` (kept in the
/// extension's `tex/` directory) and includes `head.html` in the header.
fn project() -> (TempDir, PathBuf) {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    let ext = root.join("_extensions/qdm");
    write(
        &ext.join("_extension.yml"),
        "title: Qdm\nversion: 1.0.0\ncontributes:\n  formats:\n    html:\n      filters:\n        - members.lua\n    pdf:\n      documentclass: fresclass\n      filters:\n        - members.lua\n",
    );
    write(
        &ext.join("members.lua"),
        "quarto.doc.add_format_resource('tex/fresclass.cls')\nif quarto.doc.is_format('html') then quarto.doc.include_file('in-header', 'head.html') end\nfunction Pandoc(d) return d end\n",
    );
    write(&ext.join("tex/fresclass.cls"), &fixture_cls());
    write(
        &ext.join("head.html"),
        "<meta name=\"qdm-marker\" content=\"1\">\n",
    );
    write(&root.join("doc.qmd"), "---\ntitle: T\n---\n\nBody text.\n");
    (temp, root)
}

fn render(root: &Path, target: &str) -> Result<RenderToFileResult, String> {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(root, runtime.as_ref()).unwrap();
    render_document_to_file(
        &root.join("doc.qmd"),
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

fn count(result: &RenderToFileResult, code: &str) -> usize {
    result
        .render_output
        .diagnostics
        .iter()
        .filter(|d| d.code.as_deref() == Some(code))
        .count()
}

// `include_file` puts the file's contents in the output, as `include_text` does.
#[test]
fn include_file_reaches_the_html_header() {
    let (_t, root) = project();
    let result = render(&root, "qdm-html").expect("renders");
    let html = std::fs::read_to_string(&result.output_path).unwrap();
    assert!(html.contains("qdm-marker"), "{html}");
}

// A filter-registered resource on a route that cannot apply it warns (Q-16-17), not silence.
#[test]
fn html_warns_that_a_filter_registered_resource_is_not_applied() {
    let (_t, root) = project();
    let result = render(&root, "qdm-html").expect("renders");
    assert_eq!(count(&result, "Q-16-17"), 1);
}

/// Put the TeX engine's directory on `PATH` for this process, or skip the test.
fn tex_or_skip() -> bool {
    use quarto_test::Tool;
    let Some(engine_dir) = quarto_test::tex_gate_or_skip(&[Tool::TexEngine]) else {
        return false;
    };
    if let Some(dir) = engine_dir {
        let mut paths = vec![dir];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        // SAFETY: nextest runs each test in its own process.
        unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
    }
    true
}

// The filter's `add_format_resource` puts the class's directory on the TeX search path.
#[test]
fn a_filter_registered_class_compiles_to_pdf() {
    if !tex_or_skip() {
        return;
    }
    let (_t, root) = project();
    let result = render(&root, "qdm-pdf").expect("the class is found");
    assert!(result.output_path.is_file());
    assert_eq!(count(&result, "Q-16-17"), 0);
}
