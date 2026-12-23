/*
 * tests/integration/extension_format_lookup.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 2.1 of the format-extensions epic: one format-key lookup rule, Quarto 1's exact keys.
 */

//! A derived target (variants, modifiers or an extension prefix) reads exactly its own
//! `format:` key at every layer, and an extension bundle is `formats[base+modifiers]`, else
//! `formats[base]`. Each test renders a real document through `render_document_to_file`.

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

/// One fixture: `_quarto.yml`, an optional `acme` extension manifest, an optional
/// `sub/_metadata.yml`, and a document (`doc.qmd`, or `sub/doc.qmd` with a metadata file).
#[derive(Default)]
struct Fixture<'a> {
    project: &'a str,
    extension: Option<&'a str>,
    dir_metadata: Option<&'a str>,
    front_matter: &'a str,
}

/// Render the fixture's document to `target` and return the output text.
fn render(fixture: &Fixture, target: &str) -> String {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        &format!(
            "quarto-required: \"^2\"\nproject:\n  type: default\n{}",
            fixture.project
        ),
    );
    if let Some(ext) = fixture.extension {
        write(&root.join("_extensions/acme/_extension.yml"), ext);
    }
    let doc = if let Some(meta) = fixture.dir_metadata {
        write(&root.join("sub/_metadata.yml"), meta);
        root.join("sub/doc.qmd")
    } else {
        root.join("doc.qmd")
    };
    write(
        &doc,
        &format!(
            "---\ntitle: T\n{}---\n\n## Heading one\n\nText.\n\n## Heading two\n\nMore.\n",
            fixture.front_matter
        ),
    );
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
    let result = render_document_to_file(
        &doc,
        target,
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some(target),
    )
    .unwrap_or_else(|e| panic!("render {target}: {e:?}"));
    std::fs::read_to_string(&result.output_path).unwrap()
}

fn ext(formats: &str) -> String {
    format!("title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n{formats}")
}

// === Question 12: a derived target reads only its own exact key ===

#[test]
fn document_base_key_does_not_apply_to_derived_targets() {
    let fx = Fixture {
        front_matter: "format:\n  html:\n    toc: true\n    toc-title: DOCHTML\n",
        ..Default::default()
    };
    assert!(render(&fx, "html").contains("DOCHTML"));
    for target in ["html+draft", "html-smart"] {
        assert!(
            !render(&fx, target).contains("DOCHTML"),
            "{target} must not read the base `html:` key"
        );
    }
}

#[test]
fn document_exact_derived_key_applies() {
    let fx = Fixture {
        front_matter: "format:\n  html+draft:\n    toc: true\n    toc-title: DOCDRAFT\n",
        ..Default::default()
    };
    assert!(render(&fx, "html+draft").contains("DOCDRAFT"));
}

/// Where the key is declared, for the table below.
#[derive(Clone, Copy, Debug)]
enum Layer {
    Project,
    Directory,
    Document,
}

fn fixture_for(layer: Layer, yaml_key: &str) -> (String, String, String) {
    let body = format!("format:\n  {yaml_key}:\n    toc: true\n    toc-title: MARK\n");
    match layer {
        Layer::Project => (body, String::new(), String::new()),
        Layer::Directory => (String::new(), body, String::new()),
        Layer::Document => (String::new(), String::new(), body),
    }
}

#[test]
fn only_the_exact_key_applies_at_every_layer() {
    for target in ["html+draft", "html-smart"] {
        for layer in [Layer::Project, Layer::Directory, Layer::Document] {
            for (declared, applies) in [("html", false), (target, true), ("html+other", false)] {
                let (project, dir, doc) = fixture_for(layer, declared);
                let fx = Fixture {
                    project: &project,
                    dir_metadata: (!dir.is_empty()).then_some(dir.as_str()),
                    front_matter: &doc,
                    ..Default::default()
                };
                assert_eq!(
                    render(&fx, target).contains("MARK"),
                    applies,
                    "target {target}, key `{declared}` declared in {layer:?}"
                );
            }
        }
    }
}

// === G19: a document's own extension key, and the extension's bundle versus the base key ===

#[test]
fn document_base_key_does_not_override_an_extension_format() {
    let fx = Fixture {
        extension: Some(&ext("    html:\n      toc: false\n")),
        front_matter: "format:\n  html:\n    toc: true\n    toc-title: DOCHTML\n",
        ..Default::default()
    };
    let out = render(&fx, "acme-html");
    assert!(!out.contains("DOCHTML"), "base key leaked into acme-html");
    assert!(!out.contains("id=\"TOC\""), "acme-html must have no TOC");
}

#[test]
fn document_own_extension_key_applies() {
    let fx = Fixture {
        extension: Some(&ext("    html:\n      toc: false\n")),
        front_matter: "format:\n  acme-html:\n    toc: true\n    toc-title: DOCEXT\n",
        ..Default::default()
    };
    assert!(render(&fx, "acme-html").contains("DOCEXT"));
}

#[test]
fn project_own_extension_key_applies_over_the_bundle() {
    let fx = Fixture {
        project: "format:\n  acme-html:\n    toc: true\n    toc-title: PROJEXT\n",
        extension: Some(&ext("    html:\n      toc: true\n      toc-title: BASE\n")),
        ..Default::default()
    };
    let out = render(&fx, "acme-html");
    assert!(out.contains("PROJEXT"));
    assert!(!out.contains("BASE"));
}

// === G10: the extension's own lookup ===

#[test]
fn modifier_key_in_the_extension_replaces_the_base_key() {
    let fx = Fixture {
        extension: Some(&ext(
            "    html:\n      toc: true\n      toc-title: BASE\n    html+draft:\n      toc-title: DRAFT\n",
        )),
        ..Default::default()
    };
    let out = render(&fx, "acme-html+draft");
    assert!(
        out.contains("<!-- -->") || !out.contains("BASE"),
        "base leaked"
    );
    assert!(!out.contains("BASE"), "`html+draft` must replace `html`");
    assert!(
        !out.contains("id=\"TOC\""),
        "no TOC: the replacing entry does not set toc"
    );
}

#[test]
fn document_modifier_key_wins_for_a_modifier_target() {
    let fx = Fixture {
        extension: Some(&ext("    html:\n      toc: true\n")),
        front_matter: "format:\n  acme-html:\n    toc-title: DOCEXT\n  acme-html+draft:\n    toc: true\n    toc-title: DOCEXTDRAFT\n",
        ..Default::default()
    };
    let out = render(&fx, "acme-html+draft");
    assert!(out.contains("DOCEXTDRAFT"));
    assert!(!out.contains("DOCEXT<"));
}

#[test]
fn an_extension_prefixed_key_inside_the_extension_is_ignored() {
    let fx = Fixture {
        extension: Some(&ext(
            "    html:\n      toc: true\n      toc-title: BASE\n    acme-html:\n      toc-title: PREFIXED\n",
        )),
        ..Default::default()
    };
    let out = render(&fx, "acme-html");
    assert!(out.contains("BASE"));
    assert!(!out.contains("PREFIXED"));
}

// === The project css check follows the same rule ===

#[test]
fn missing_project_css_check_reads_the_targets_own_key() {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        "project:\n  type: default\nformat:\n  html:\n    css: missing-base.css\n  html+draft:\n    css: missing-draft.css\n",
    );
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
    let check = |target: &str| {
        quarto_core::project::format_paths::missing_project_css_diagnostics(
            &project,
            "html",
            target,
            runtime.as_ref(),
        )
        .iter()
        .map(|d| format!("{d:?}"))
        .collect::<String>()
    };
    let base = check("html");
    assert!(base.contains("missing-base.css") && !base.contains("missing-draft.css"));
    let draft = check("html+draft");
    assert!(draft.contains("missing-draft.css") && !draft.contains("missing-base.css"));
    assert!(
        !check("html-smart").contains("missing-base.css"),
        "html-smart declares no key of its own"
    );
}
