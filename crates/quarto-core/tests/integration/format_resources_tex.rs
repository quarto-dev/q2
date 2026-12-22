/*
 * tests/integration/format_resources_tex.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 5.1 of the format-extensions epic: an extension's `format-resources` reach the TeX
 * compile, the routes that cannot apply them warn (Q-16-17), and a missing file fails every
 * format (Q-16-16).
 */

//! Each test renders a real document through `render_document_to_file`. The fixture is
//! `tests/fixtures/extensions/format-resources-cls`: a `.cls` (`fresclass`, which TinyTeX does
//! not ship) listed under `format-resources` of the extension's `pdf` format.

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

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/extensions/format-resources-cls")
}

/// A project holding a copy of the fixture's extension. `formats` replaces the manifest's
/// `contributes.formats` block (indented under `formats:`) when given; `doc_meta` is extra
/// front matter.
fn project(formats: Option<&str>, doc_meta: &str) -> (TempDir, PathBuf) {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    let ext = root.join("_extensions/fres");
    let src = fixture_dir().join("_extensions/fres");
    for name in ["_extension.yml", "fresclass.cls"] {
        write(
            &ext.join(name),
            &std::fs::read_to_string(src.join(name)).unwrap(),
        );
    }
    if let Some(formats) = formats {
        write(
            &ext.join("_extension.yml"),
            &format!("title: Fres\nversion: 1.0.0\ncontributes:\n  formats:\n{formats}"),
        );
    }
    let doc = root.join("doc.qmd");
    write(
        &doc,
        &format!("---\ntitle: T\n{doc_meta}---\n\nBody text.\n"),
    );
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

/// Formats for every target: each lists a resource that does not exist.
fn missing_formats(resource: &str) -> String {
    ["html", "typst", "pdf"]
        .iter()
        .map(|f| format!("    {f}:\n      format-resources:\n        - {resource}\n"))
        .collect()
}

// (b) A missing file is an error for every format, with Quarto 1's wording.
#[test]
fn a_missing_resource_fails_html_typst_and_pdf() {
    let formats = missing_formats("res/missing.txt");
    for target in ["fres-html", "fres-typst", "fres-pdf"] {
        let (_t, root) = project(Some(&formats), "");
        let err = render(&root, target).expect_err(target);
        assert!(err.contains("Q-16-16"), "{target}: {err}");
        assert!(
            err.contains("The referenced format resource 'res/missing.txt' does not exist."),
            "{target}: {err}"
        );
    }
}

#[test]
fn a_glob_that_matches_nothing_fails_with_the_raw_string() {
    let formats = missing_formats("res/*.zzz");
    let (_t, root) = project(Some(&formats), "");
    let err = render(&root, "fres-html").expect_err("must fail");
    assert!(err.contains("'res/*.zzz'"), "{err}");
}

// (d) html cannot apply the key: a warning that names the files, and the render succeeds.
#[test]
fn html_warns_that_format_resources_are_not_applied() {
    let formats = "    html:\n      format-resources:\n        - fresclass.cls\n";
    let (_t, root) = project(Some(formats), "");
    let result = render(&root, "fres-html").expect("renders");
    assert_eq!(count(&result, "Q-16-17"), 1);
    assert_eq!(count(&result, "Q-16-16"), 0);
}

#[test]
fn html_without_the_key_is_silent() {
    let formats = "    html:\n      toc: false\n";
    let (_t, root) = project(Some(formats), "");
    let result = render(&root, "fres-html").expect("renders");
    assert_eq!(count(&result, "Q-16-17"), 0);
}

#[test]
fn typst_applies_the_key_and_does_not_warn() {
    let formats = "    typst:\n      format-resources:\n        - fresclass.cls\n";
    let (_t, root) = project(Some(formats), "");
    let result = render(&root, "fres-typst").expect("renders");
    assert_eq!(count(&result, "Q-16-17"), 0);
    assert_eq!(count(&result, "Q-16-16"), 0);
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
        // SAFETY: nextest runs each test in its own process, so no other thread reads the
        // environment.
        unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
    }
    true
}

// (e) The `.cls` under `format-resources` compiles (it fails on `main`: `fresclass.cls` not found).
#[test]
fn a_class_under_format_resources_compiles_to_pdf() {
    if !tex_or_skip() {
        return;
    }
    let (_t, root) = project(None, "");
    let result = render(&root, "fres-pdf").expect("the class is found");
    assert!(result.output_path.extension().is_some_and(|e| e == "pdf"));
    assert!(result.output_path.is_file());
    assert_eq!(
        count(&result, "Q-16-17"),
        0,
        "the main TeX route applies the key"
    );
}

// (d) The Pandoc-built route cannot apply the key. The listed file is not a class, so the
// build itself succeeds and the diagnostics are readable.
#[test]
fn the_pandoc_built_route_warns() {
    if !tex_or_skip() {
        return;
    }
    let formats = "    pdf:\n      format-resources:\n        - fresclass.cls\n";
    let (_t, root) = project(Some(formats), "latex-auto-mk: false\n");
    let result = render(&root, "fres-pdf").expect("Pandoc builds the PDF");
    assert_eq!(count(&result, "Q-16-17"), 1);
}
