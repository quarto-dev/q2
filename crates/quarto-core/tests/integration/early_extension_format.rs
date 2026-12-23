/*
 * tests/integration/early_extension_format.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 3.2 of the format-extensions epic: early resolution reads the extension's format layer.
 */

//! `output-ext`, `pdf-engine` and `latex-auto-mk` set under an extension's format take effect in
//! early resolution, with Quarto 1's precedence (writer default, extension, user).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::early::{DocumentLocation, EarlySettings, resolve};
use quarto_core::extension::discover_document_extensions;
use quarto_core::project::ProjectContext;
use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;

fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn manifest(formats: &str) -> String {
    format!("title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n{formats}")
}

fn project(extensions: &[(&str, &str)], doc: &str, doc_text: &str) -> (TempDir, PathBuf, PathBuf) {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    for (dir, formats) in extensions {
        write(
            &root.join(dir).join("_extensions/acme/_extension.yml"),
            &manifest(formats),
        );
    }
    let doc = root.join(doc);
    write(&doc, doc_text);
    (temp, root, doc)
}

fn early(root: &Path, doc: &Path, text: &str, key: &str) -> EarlySettings {
    let runtime = NativeRuntime::new();
    let project = ProjectContext::discover(root, &runtime).unwrap();
    let found = discover_document_extensions(doc, &project, &runtime);
    resolve(
        Some(DocumentLocation {
            project: &project,
            runtime: &runtime,
            path: doc,
        }),
        text,
        Some(key),
        Some(&found.extensions),
    )
}

const HTM: &str = "    html:\n      output-ext: htm\n";
const PLAIN_DOC: &str = "---\ntitle: T\n---\n\nText.\n";

fn render(root: &Path, doc: &Path, format: &str) -> PathBuf {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(root, runtime.as_ref()).unwrap();
    render_document_to_file(
        doc,
        format,
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some(format),
    )
    .expect("renders")
    .output_path
}

#[test]
fn extension_html_output_ext_names_the_output_file() {
    let (_t, root, doc) = project(&[(".", HTM)], "d.qmd", PLAIN_DOC);
    let out = render(&root, &doc, "acme-html");
    assert_eq!(out.file_name().unwrap(), "d.htm", "{out:?}");
    assert!(out.exists());
}

#[test]
fn the_documents_output_ext_wins_over_the_extensions() {
    let text = "---\ntitle: T\nformat:\n  acme-html:\n    output-ext: html\n---\n\nText.\n";
    let (_t, root, doc) = project(&[(".", HTM)], "d.qmd", text);
    assert_eq!(
        early(&root, &doc, text, "acme-html").output_ext.as_deref(),
        Some("html")
    );
}

#[test]
fn extension_typst_output_ext_is_read_early() {
    let formats = "    typst:\n      output-ext: typ\n";
    let (_t, root, doc) = project(&[(".", formats)], "d.qmd", PLAIN_DOC);
    assert_eq!(
        early(&root, &doc, PLAIN_DOC, "acme-typst")
            .output_ext
            .as_deref(),
        Some("typ")
    );
}

#[test]
fn extension_pdf_engine_is_read_early_and_the_user_wins() {
    let formats = "    pdf:\n      pdf-engine: xelatex\n      latex-auto-mk: false\n";
    let (_t, root, doc) = project(&[(".", formats)], "d.qmd", PLAIN_DOC);
    let e = early(&root, &doc, PLAIN_DOC, "acme-pdf");
    assert_eq!(e.pdf_engine.as_deref(), Some("xelatex"));
    assert_eq!(e.latex_auto_mk, Some(false));

    let user = "---\ntitle: T\nformat:\n  acme-pdf:\n    pdf-engine: lualatex\n---\n\nText.\n";
    write(&doc, user);
    assert_eq!(
        early(&root, &doc, user, "acme-pdf").pdf_engine.as_deref(),
        Some("lualatex")
    );
}

#[test]
fn the_extension_format_is_not_read_for_the_plain_format() {
    let (_t, root, doc) = project(&[(".", HTM)], "d.qmd", PLAIN_DOC);
    assert_eq!(early(&root, &doc, PLAIN_DOC, "html").output_ext, None);
}

#[test]
fn a_subdirectory_extension_sets_pdf_engine_for_its_documents() {
    let formats = "    pdf:\n      pdf-engine: xelatex\n";
    let (_t, root, doc) = project(&[("sub", formats)], "sub/d.qmd", PLAIN_DOC);
    assert_eq!(
        early(&root, &doc, PLAIN_DOC, "acme-pdf")
            .pdf_engine
            .as_deref(),
        Some("xelatex")
    );
}

/// `metadata-files` under an extension's format: the merged metadata carries its values.
#[test]
fn extension_format_metadata_files_are_merged() {
    let formats = "    html:\n      metadata-files:\n        - extra.yml\n";
    let (_t, root, doc) = project(&[(".", formats)], "d.qmd", PLAIN_DOC);
    write(&root.join("_extensions/acme/extra.yml"), "lang: fr\n");
    let out = render(&root, &doc, "acme-html");
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.contains("lang=\"fr\""), "{html}");
}

/// The helper the wasm entries and the pandoc request builder share: it discovers the
/// document's extensions itself, so a host that has no extension list gets the extension format's early fields.
#[test]
fn resolve_discovering_reads_the_documents_own_extensions() {
    let formats = "    typst:\n      output-ext: typ\n";
    let (_t, root, doc) = project(&[(".", formats)], "d.qmd", PLAIN_DOC);
    let runtime = NativeRuntime::new();
    let project = ProjectContext::discover(&root, &runtime).unwrap();
    let early =
        quarto_core::early::resolve_discovering(&project, &runtime, &doc, PLAIN_DOC, "acme-typst");
    assert_eq!(early.output_ext.as_deref(), Some("typ"));
}

/// The extension-free callers (selection and record paths, FR5) never pass an extension list.
#[test]
fn selection_and_record_callers_stay_extension_free() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for (file, needle) in [
        ("format_resolution.rs", "EarlyMetadata::build(\n"),
        ("record/source_key.rs", "EarlyMetadata::build(\n"),
    ] {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        let production = text.split("#[cfg(test)]").next().unwrap();
        let mut calls = 0;
        for chunk in production.split(needle).skip(1) {
            // The argument list ends at the first line that is only a closing parenthesis.
            let args: Vec<&str> = chunk
                .lines()
                .map(str::trim)
                .take_while(|l| !matches!(*l, ")" | ")," | ");"))
                .collect();
            assert_eq!(
                args[args.len() - 2..],
                ["None,", "None,"],
                "{file}: {args:?}"
            );
            calls += 1;
        }
        assert!(calls > 0, "{file} has no call to {needle}");
    }
}
