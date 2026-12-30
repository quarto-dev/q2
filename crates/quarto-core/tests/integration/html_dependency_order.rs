/*
 * tests/integration/html_dependency_order.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! The scripts and stylesheets of `quarto.doc.add_html_dependency` load in
//! the order they are added, after Quarto's own scripts and the theme
//! (GH #1820). The names are chosen so that alphabetical order is wrong.

use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_to_file};
use quarto_system_runtime::NativeRuntime;
use tempfile::TempDir;

/// Render `front_matter` to `format` with each of `filters` (the body of its
/// `Pandoc` handler) in order, and return the HTML.
fn render(format: &str, front_matter: &str, filters: &[&str]) -> String {
    let temp = TempDir::new().unwrap();
    let write = |name: &str, contents: &str| {
        std::fs::write(temp.path().join(name), contents).unwrap();
    };
    for name in ["zebra", "mango", "apple"] {
        write(&format!("{name}.js"), &format!("window.{name} = 1;\n"));
        write(&format!("{name}.css"), &format!(".{name} {{ top: 0 }}\n"));
    }
    let mut names = Vec::new();
    for (i, body) in filters.iter().enumerate() {
        let name = format!("filter-{i}.lua");
        write(&name, &format!("function Pandoc()\n{body}\nend\n"));
        names.push(name);
    }
    write(
        "index.qmd",
        &format!(
            "---\ntitle: Order\nfilters: [{}]\n{front_matter}---\n\n## Heading\n\nHello.\n",
            names.join(", ")
        ),
    );

    let options = RenderToFileOptions {
        quiet: true,
        ..Default::default()
    };
    let result = render_to_file(
        &temp.path().join("index.qmd"),
        format,
        &options,
        Arc::new(NativeRuntime::new()),
    )
    .expect("render failed");
    std::fs::read_to_string(result.output_path).unwrap()
}

/// Base names of the local files that the page's `tag`s load through `attr`,
/// in document order, without the `?v=` content version.
fn loaded(html: &str, tag: &str, attr: &str, extension: &str) -> Vec<String> {
    html.split(&format!("<{tag} "))
        .skip(1)
        .filter_map(|rest| {
            let rest = &rest[..rest.find('>')?];
            let (_, value) = rest.split_once(&format!("{attr}=\""))?;
            let url = value.split(['"', '?']).next()?;
            let name = url.rsplit('/').next()?;
            name.ends_with(extension).then(|| name.to_string())
        })
        .collect()
}

fn scripts(html: &str) -> Vec<String> {
    loaded(html, "script", "src", ".js")
}

fn stylesheets(html: &str) -> Vec<String> {
    loaded(html, "link", "href", ".css")
}

/// The files end with `expected`, and Quarto's own files come before them.
fn assert_last(files: &[String], expected: &[&str]) {
    assert!(files.len() > expected.len(), "no Quarto files: {files:?}");
    assert_eq!(
        files[files.len() - expected.len()..],
        *expected,
        "{files:?}"
    );
}

#[test]
fn scripts_of_one_dependency_keep_their_order() {
    let html = render(
        "html",
        "",
        &[
            r#"quarto.doc.add_html_dependency({ name = "demo", scripts = { "zebra.js", "apple.js" } })"#,
        ],
    );
    assert_last(&scripts(&html), &["zebra.js", "apple.js"]);
}

#[test]
fn dependencies_keep_their_order_across_filters() {
    let html = render(
        "html",
        "",
        &[
            r#"quarto.doc.add_html_dependency({ name = "zebra", scripts = { "zebra.js" }, stylesheets = { "zebra.css" } })
quarto.doc.add_html_dependency({ name = "mango", scripts = { "mango.js" }, stylesheets = { "mango.css" } })"#,
            r#"quarto.doc.add_html_dependency({ name = "apple", scripts = { "apple.js" }, stylesheets = { "apple.css" } })"#,
        ],
    );
    assert_last(&scripts(&html), &["zebra.js", "mango.js", "apple.js"]);
    assert_last(
        &stylesheets(&html),
        &["zebra.css", "mango.css", "apple.css"],
    );
}

#[test]
fn stylesheets_follow_a_light_and_dark_theme() {
    let html = render(
        "html",
        "theme:\n  light: flatly\n  dark: darkly\n",
        &[
            r#"quarto.doc.add_html_dependency({ name = "zebra", stylesheets = { "zebra.css" } })
quarto.doc.add_html_dependency({ name = "apple", stylesheets = { "apple.css" } })"#,
        ],
    );
    assert_last(&stylesheets(&html), &["zebra.css", "apple.css"]);
}

#[test]
fn dashboard_scripts_come_first() {
    let html = render(
        "dashboard",
        "",
        &[
            r#"quarto.doc.add_html_dependency({ name = "demo", scripts = { "zebra.js", "apple.js" } })"#,
        ],
    );
    assert_last(&scripts(&html), &["zebra.js", "apple.js"]);
}

/// A deck keeps its own rule: dependency stylesheets come before the deck
/// theme. Their order among themselves is still the order they are added.
#[test]
fn a_deck_loads_dependency_stylesheets_first_in_order() {
    let html = render(
        "revealjs",
        "",
        &[
            r#"quarto.doc.add_html_dependency({ name = "zebra", stylesheets = { "zebra.css" } })
quarto.doc.add_html_dependency({ name = "apple", stylesheets = { "apple.css" } })"#,
        ],
    );
    let files = stylesheets(&html);
    assert!(files.len() > 2, "no deck stylesheets: {files:?}");
    assert_eq!(files[..2], ["zebra.css", "apple.css"], "{files:?}");
}
