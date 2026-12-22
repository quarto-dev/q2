/*
 * tests/integration/format_theme_layering.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 2.3 of the format-extensions epic: `theme` layers through Quarto 1's
 * array rule (decisions 16 and 17).
 */

//! Quarto 1's array merge joins a list with a string (lowest layer first) and drops exact
//! duplicates; two strings replace. q2 applies that rule to a named set of keys that starts
//! with `theme`. Each test renders through `render_document_to_file` and searches the CSS the
//! render wrote for markers from the SCSS layers.

use std::path::{Path, PathBuf};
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

fn scss(marker: &str) -> String {
    format!("/*-- scss:rules --*/\n.{marker} {{ color: red; }}\n")
}

fn css_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            css_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "css") {
            out.push(path);
        }
    }
}

/// Render `doc.qmd` of a project made of `files` to `target`; return the HTML and every CSS file
/// of the output directory, concatenated.
fn render(files: &[(&str, String)], target: &str) -> String {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    for (name, content) in files {
        write(&root.join(name), content);
    }
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
    let result = render_document_to_file(
        &root.join("doc.qmd"),
        target,
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some(target),
    )
    .unwrap_or_else(|e| panic!("render {target}: {e:?}"));
    let mut all = std::fs::read_to_string(&result.output_path).unwrap();
    let mut css = Vec::new();
    css_files(&root, &mut css);
    for path in css {
        all.push_str(&std::fs::read_to_string(path).unwrap());
    }
    all
}

fn ext(theme: &str, base: &str) -> (&'static str, String) {
    (
        "_extensions/acme/_extension.yml",
        format!(
            "title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    {base}:\n      theme: {theme}\n"
        ),
    )
}

fn doc(format: &str, theme: &str) -> (&'static str, String) {
    (
        "doc.qmd",
        format!("---\ntitle: T\nformat:\n  {format}:\n    theme: {theme}\n---\n\nHi\n"),
    )
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

#[test]
fn extension_string_and_document_array_layer() {
    let out = render(
        &[
            ext("ext.scss", "html"),
            ("_extensions/acme/ext.scss", scss("ext-marker")),
            ("doc.scss", scss("doc-marker")),
            doc("acme-html", "[cosmo, doc.scss]"),
        ],
        "acme-html",
    );
    assert!(count(&out, ".ext-marker") > 0, "extension rule absent");
    assert!(count(&out, ".doc-marker") > 0, "document rule absent");
}

#[test]
fn extension_array_and_document_string_all_present() {
    let out = render(
        &[
            ext("[ext.scss, ext2.scss]", "html"),
            ("_extensions/acme/ext.scss", scss("ext-marker")),
            ("_extensions/acme/ext2.scss", scss("ext2-marker")),
            ("doc.scss", scss("doc-marker")),
            doc("acme-html", "doc.scss"),
        ],
        "acme-html",
    );
    for m in [".ext-marker", ".ext2-marker", ".doc-marker"] {
        assert!(count(&out, m) > 0, "{m} absent");
    }
}

#[test]
fn overlapping_lists_render_with_the_shared_entry_once() {
    // `cosmo` is in both lists; the joined list is `[cosmo, ext.scss, doc.scss]`.
    let out = render(
        &[
            ext("[cosmo, ext.scss]", "html"),
            ("_extensions/acme/ext.scss", scss("ext-marker")),
            ("doc.scss", scss("doc-marker")),
            doc("acme-html", "[cosmo, doc.scss]"),
        ],
        "acme-html",
    );
    assert!(count(&out, ".ext-marker") > 0, "extension rule absent");
    assert!(count(&out, ".doc-marker") > 0, "document rule absent");
}

#[test]
fn revealjs_extension_string_and_document_array_layer() {
    let out = render(
        &[
            ext("ext.scss", "revealjs"),
            ("_extensions/acme/ext.scss", scss("ext-marker")),
            ("doc.scss", scss("doc-marker")),
            doc("acme-revealjs", "[simple, doc.scss]"),
        ],
        "acme-revealjs",
    );
    assert!(count(&out, ".ext-marker") > 0, "extension rule absent");
    assert!(count(&out, ".doc-marker") > 0, "document rule absent");
}

#[test]
fn two_strings_replace() {
    let out = render(
        &[
            ext("ext.scss", "html"),
            ("_extensions/acme/ext.scss", scss("ext-marker")),
            ("doc.scss", scss("doc-marker")),
            doc("acme-html", "doc.scss"),
        ],
        "acme-html",
    );
    assert_eq!(count(&out, ".ext-marker"), 0, "document replaces");
    assert!(count(&out, ".doc-marker") > 0);
}

#[test]
fn extension_only_theme_renders() {
    let out = render(
        &[
            ext("ext.scss", "html"),
            ("_extensions/acme/ext.scss", scss("ext-marker")),
            (
                "doc.qmd",
                "---\ntitle: T\nformat: acme-html\n---\n\nHi\n".to_string(),
            ),
        ],
        "acme-html",
    );
    assert!(count(&out, ".ext-marker") > 0);
}

#[test]
fn top_level_theme_and_format_theme_in_one_file_layer() {
    let out = render(
        &[
            ("a.scss", scss("a-marker")),
            ("b.scss", scss("b-marker")),
            (
                "doc.qmd",
                "---\ntitle: T\ntheme: a.scss\nformat:\n  html:\n    theme: [cosmo, b.scss]\n---\n\nHi\n"
                    .to_string(),
            ),
        ],
        "html",
    );
    assert!(count(&out, ".a-marker") > 0, "top-level theme absent");
    assert!(count(&out, ".b-marker") > 0, "format theme absent");
}

#[test]
fn a_documents_own_acme_html_theme_is_honored() {
    let out = render(
        &[
            // The named extension must be installed (plan 2.4).
            (
                "_extensions/acme/_extension.yml",
                "title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    html:\n      toc: false\n"
                    .to_string(),
            ),
            ("doc.scss", scss("doc-marker")),
            (
                "doc.qmd",
                "---\ntitle: T\nformat:\n  acme-html:\n    theme: doc.scss\n---\n\nHi\n"
                    .to_string(),
            ),
        ],
        "acme-html",
    );
    assert!(count(&out, ".doc-marker") > 0);
}
