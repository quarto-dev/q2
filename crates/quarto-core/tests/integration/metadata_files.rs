/*
 * tests/integration/metadata_files.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 3.2 of the format-extensions epic: `metadata-files` includes (bd-spb7mobo).
 */

//! `metadata-files` and `metadata-file` through a real render. `lang` is the probe: it lands
//! on `<html lang="...">`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;

fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

/// A project at a temp root with `_quarto.yml` = `quarto_yml` (after the project header).
fn project(quarto_yml: &str) -> (TempDir, PathBuf) {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        &format!("quarto-required: \"^2\"\nproject:\n  type: default\n{quarto_yml}"),
    );
    (temp, root)
}

/// Render `doc` (relative to `root`) to HTML and return the `lang` of `<html>`, if any.
fn lang_of(root: &Path, doc: &str, format: &str) -> Option<String> {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(root, runtime.as_ref()).unwrap();
    let out = render_document_to_file(
        &root.join(doc),
        format,
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some(format),
    )
    .expect("renders")
    .output_path;
    let html = std::fs::read_to_string(out).unwrap();
    let tag = &html[html.find("<html").unwrap()..];
    let tag = &tag[..tag.find('>').unwrap()];
    let at = tag.find("lang=\"")? + 6;
    Some(tag[at..].split('"').next().unwrap().to_string())
}

fn doc_with(front: &str) -> String {
    format!("---\ntitle: T\n{front}---\n\nText.\n")
}

#[test]
fn a_documents_metadata_files_are_merged() {
    let (_t, root) = project("");
    write(&root.join("extra.yml"), "lang: fr\n");
    write(
        &root.join("d.qmd"),
        &doc_with("metadata-files:\n  - extra.yml\n"),
    );
    assert_eq!(lang_of(&root, "d.qmd", "html").as_deref(), Some("fr"));
}

#[test]
fn a_later_file_beats_an_earlier_one() {
    let (_t, root) = project("");
    write(&root.join("a.yml"), "lang: fr\n");
    write(&root.join("b.yml"), "lang: de\n");
    write(
        &root.join("d.qmd"),
        &doc_with("metadata-files:\n  - a.yml\n  - b.yml\n"),
    );
    assert_eq!(lang_of(&root, "d.qmd", "html").as_deref(), Some("de"));
}

#[test]
fn the_documents_own_value_beats_an_included_one() {
    let (_t, root) = project("");
    write(&root.join("extra.yml"), "lang: fr\n");
    write(
        &root.join("d.qmd"),
        &doc_with("lang: es\nmetadata-files:\n  - extra.yml\n"),
    );
    assert_eq!(lang_of(&root, "d.qmd", "html").as_deref(), Some("es"));
}

#[test]
fn the_singular_metadata_file_is_read_before_the_list() {
    let (_t, root) = project("");
    write(&root.join("one.yml"), "lang: fr\n");
    write(&root.join("two.yml"), "lang: de\n");
    write(
        &root.join("d.qmd"),
        &doc_with("metadata-file: one.yml\nmetadata-files:\n  - two.yml\n"),
    );
    assert_eq!(lang_of(&root, "d.qmd", "html").as_deref(), Some("de"));
}

#[test]
fn a_missing_file_is_skipped() {
    let (_t, root) = project("");
    write(&root.join("extra.yml"), "lang: fr\n");
    write(
        &root.join("d.qmd"),
        &doc_with("metadata-files:\n  - nope.yml\n  - extra.yml\n"),
    );
    assert_eq!(lang_of(&root, "d.qmd", "html").as_deref(), Some("fr"));
}

#[test]
fn a_path_is_relative_to_the_declaring_file_and_a_leading_slash_is_the_project_root() {
    let (_t, root) = project("");
    write(&root.join("sub/extra.yml"), "lang: fr\n");
    write(&root.join("shared.yml"), "lang: de\n");
    write(
        &root.join("sub/d.qmd"),
        &doc_with("metadata-files:\n  - extra.yml\n"),
    );
    write(
        &root.join("sub/e.qmd"),
        &doc_with("metadata-files:\n  - /shared.yml\n"),
    );
    assert_eq!(lang_of(&root, "sub/d.qmd", "html").as_deref(), Some("fr"));
    assert_eq!(lang_of(&root, "sub/e.qmd", "html").as_deref(), Some("de"));
}

#[test]
fn an_include_does_not_follow_its_own_includes() {
    let (_t, root) = project("");
    write(&root.join("outer.yml"), "metadata-files:\n  - inner.yml\n");
    write(&root.join("inner.yml"), "lang: fr\n");
    write(
        &root.join("d.qmd"),
        &doc_with("metadata-files:\n  - outer.yml\n"),
    );
    assert_eq!(lang_of(&root, "d.qmd", "html"), None);
}

#[test]
fn the_project_and_a_metadata_yml_can_include() {
    let (_t, root) = project("metadata-files:\n  - proj.yml\n");
    write(&root.join("proj.yml"), "lang: fr\n");
    write(&root.join("d.qmd"), &doc_with(""));
    assert_eq!(lang_of(&root, "d.qmd", "html").as_deref(), Some("fr"));

    write(
        &root.join("sub/_metadata.yml"),
        "metadata-files:\n  - dir.yml\n",
    );
    write(&root.join("sub/dir.yml"), "lang: de\n");
    write(&root.join("sub/d.qmd"), &doc_with(""));
    assert_eq!(lang_of(&root, "sub/d.qmd", "html").as_deref(), Some("de"));
}

#[test]
fn an_extension_formats_include_resolves_against_the_extension_directory() {
    let (_t, root) = project("");
    write(
        &root.join("_extensions/acme/_extension.yml"),
        "title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    html:\n      metadata-files:\n        - extra.yml\n",
    );
    write(&root.join("_extensions/acme/extra.yml"), "lang: fr\n");
    write(&root.join("d.qmd"), &doc_with(""));
    assert_eq!(lang_of(&root, "d.qmd", "acme-html").as_deref(), Some("fr"));
    // The user's document still wins over the extension's include.
    write(&root.join("e.qmd"), &doc_with("lang: es\n"));
    assert_eq!(lang_of(&root, "e.qmd", "acme-html").as_deref(), Some("es"));
}
