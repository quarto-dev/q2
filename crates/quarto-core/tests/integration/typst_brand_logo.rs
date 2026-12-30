/*
 * tests/integration/typst_brand_logo.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1834: the page-background brand logo loads wherever the `.typ` is written.
 */

//! Typst reads a leading `/` as the `typst compile --root`, which is the project root. The
//! page-background logo is written that way, so its path must be relative to the project root.
//! The `brand-logo` dictionary that templates read stays relative to the `.typ` file.

use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

/// Render `page` in a project whose brand names `logo.svg` beside the brand file. Checks that
/// the PDF compiles, and returns the kept `.typ`.
fn render_typ(quarto_yml: &str, brand_dir: &str, page: &str) -> String {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(&root.join("_quarto.yml"), quarto_yml);
    let brand_dir = root.join(brand_dir);
    write(
        &brand_dir.join("_brand.yml"),
        "logo:\n  images:\n    main: logo.svg\n  medium: main\n",
    );
    write(
        &brand_dir.join("logo.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"><rect width=\"20\" height=\"20\" fill=\"#b22222\"/></svg>\n",
    );
    write(&root.join(page), "---\nkeep-typ: true\n---\n\nHello.\n");

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
    let result = render_document_to_file(
        &root.join(page),
        "typst",
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some("typst"),
    )
    .unwrap_or_else(|e| panic!("{page} must compile: {e}"));
    assert!(
        std::fs::read(&result.output_path)
            .unwrap()
            .starts_with(b"%PDF")
    );
    std::fs::read_to_string(result.output_path.with_extension("typ")).unwrap()
}

#[track_caller]
fn assert_logo_paths(typ: &str, background: &str, brand_logo: &str) {
    assert!(
        typ.contains(&format!("image(\"{background}\"")),
        "expected the page background to load {background:?}, got:\n{typ}"
    );
    assert!(
        typ.contains(&format!("path: \"{brand_logo}\"")),
        "expected brand-logo to stay relative to the .typ ({brand_logo:?}), got:\n{typ}"
    );
}

#[test]
fn page_in_a_subfolder() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let typ = render_typ(
        "project:\n  type: default\nbrand: _brand.yml\n",
        "",
        "sub/page.qmd",
    );
    assert_logo_paths(&typ, "/logo.svg", "../logo.svg");
}

#[test]
fn project_with_an_output_dir() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let typ = render_typ(
        "project:\n  type: default\n  output-dir: out\nbrand: _brand.yml\n",
        "",
        "page.qmd",
    );
    assert_logo_paths(&typ, "/logo.svg", "../logo.svg");
}

#[test]
fn website_page_with_the_brand_in_its_own_folder() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let typ = render_typ(
        "project:\n  type: website\nbrand: _brand/_brand.yml\n",
        "_brand",
        "sub/page.qmd",
    );
    assert_logo_paths(&typ, "/_brand/logo.svg", "../../_brand/logo.svg");
}
