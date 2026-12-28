/*
 * tests/integration/attach_to_dependency.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! `quarto.doc.attach_to_dependency` across filters (GH #1720): the file
//! reaches the dependency's folder when another filter registered the
//! dependency, whichever of the two runs first.

use std::path::Path;
use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_to_file};
use quarto_system_runtime::NativeRuntime;
use tempfile::TempDir;

/// Render a page with `filters`, in order, and check that both files are in
/// the dependency's folder.
fn assert_attached(filters: &[&str]) {
    let temp = TempDir::new().unwrap();
    let write = |name: &str, contents: &str| {
        std::fs::write(temp.path().join(name), contents).unwrap();
    };
    write(
        "register.lua",
        r#"function Pandoc()
  quarto.doc.add_html_dependency({
    name = "demo",
    version = "1.0.0",
    scripts = { "demo.js" },
  })
end
"#,
    );
    write(
        "attach.lua",
        r#"function Pandoc()
  quarto.doc.attach_to_dependency("demo", "data.json")
end
"#,
    );
    write("demo.js", "window.__demo = true;\n");
    write("data.json", "{\"demo\": 1}\n");
    write(
        "index.qmd",
        &format!("---\nfilters: [{}]\n---\n\nHello.\n", filters.join(", ")),
    );

    let options = RenderToFileOptions {
        quiet: true,
        ..Default::default()
    };
    let result = render_to_file(
        &temp.path().join("index.qmd"),
        "html",
        &options,
        Arc::new(NativeRuntime::new()),
    )
    .expect("render failed");

    let libs = result
        .output_path
        .parent()
        .unwrap()
        .join(Path::new("index_files/libs/demo/1.0.0"));
    let read = |name: &str| std::fs::read_to_string(libs.join(name)).ok();
    assert_eq!(
        read("demo.js").as_deref(),
        Some("window.__demo = true;\n"),
        "demo.js, filters: {filters:?}"
    );
    assert_eq!(
        read("data.json").as_deref(),
        Some("{\"demo\": 1}\n"),
        "data.json, filters: {filters:?}"
    );
}

#[test]
fn attaches_to_a_dependency_of_an_earlier_filter() {
    assert_attached(&["register.lua", "attach.lua"]);
}

#[test]
fn attaches_to_a_dependency_of_a_later_filter() {
    assert_attached(&["attach.lua", "register.lua"]);
}
