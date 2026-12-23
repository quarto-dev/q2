/*
 * tests/integration/typst_extension_packages.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.1 of the format-extensions epic: the native Typst compile stages the packages
 * that extensions ship under `typst/packages`, with the network closed.
 */

//! A format extension's own Typst packages (`<ext>/typst/packages/<namespace>/<name>/<version>`)
//! must be staged into the compile's package cache, including the `@local` namespace and
//! transitive `@preview` dependencies, following Quarto 1's collect, analyze, stage, fallback
//! sequence. The packages below are synthetic (`zz-*`): no registry has them, so a render that
//! succeeds can only have found them in the extension.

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

/// Write one synthetic package under an extension's `typst/packages`.
fn package(ext_dir: &Path, ns: &str, name: &str, version: &str, lib: &str) {
    let dir = ext_dir
        .join("typst/packages")
        .join(ns)
        .join(name)
        .join(version);
    write(
        &dir.join("typst.toml"),
        &format!(
            "[package]\nname = \"{name}\"\nversion = \"{version}\"\nentrypoint = \"lib.typ\"\n"
        ),
    );
    write(&dir.join("lib.typ"), lib);
}

/// Render `doc.qmd` (raw Typst `body`) to `acme-typst` in a project whose `acme` extension is
/// populated by `setup`; returns the render result.
fn render_acme_typst(
    setup: impl FnOnce(&Path),
    body: &str,
) -> Result<quarto_core::render_to_file::RenderToFileResult, quarto_core::QuartoError> {
    let temp = TempDir::new().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write(
        &root.join("_quarto.yml"),
        "quarto-required: \"^2\"\nproject:\n  type: default\n",
    );
    let ext_dir = root.join("_extensions/acme");
    write(
        &ext_dir.join("_extension.yml"),
        "title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    typst:\n      toc: false\n",
    );
    setup(&ext_dir);
    let doc = root.join("doc.qmd");
    write(
        &doc,
        &format!("---\ntitle: T\n---\n\n```{{=typst}}\n{body}\n```\n"),
    );
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let project = ProjectContext::discover(&root, runtime.as_ref()).unwrap();
    let result = render_document_to_file(
        &doc,
        "acme-typst",
        &RenderToFileOptions::default(),
        Some(&project),
        runtime,
        None,
        None,
        Some("acme-typst"),
    );
    // Keep the temp dir alive until the render is done, then inspect the PDF before dropping.
    if let Ok(r) = &result {
        let bytes = std::fs::read(&r.output_path).unwrap();
        assert!(bytes.starts_with(b"%PDF"), "output is not a PDF");
    }
    result
}

#[test]
fn extension_shipped_preview_package_renders_offline() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    render_acme_typst(
        |ext| {
            package(
                ext,
                "preview",
                "zz-nonexistent-pkg",
                "0.0.1",
                "#let zzmark() = [ZZ-MARKER]\n",
            )
        },
        "#import \"@preview/zz-nonexistent-pkg:0.0.1\": zzmark\n#zzmark()",
    )
    .expect("an extension's own @preview package must be staged, not downloaded");
}

#[test]
fn transitive_dependency_between_shipped_packages_is_staged() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    render_acme_typst(
        |ext| {
            package(
                ext,
                "preview",
                "zz-outer",
                "0.0.1",
                "#import \"@preview/zz-inner:0.0.2\": inner\n#let outer() = inner()\n",
            );
            package(
                ext,
                "preview",
                "zz-inner",
                "0.0.2",
                "#let inner() = [ZZ-INNER]\n",
            );
        },
        "#import \"@preview/zz-outer:0.0.1\": outer\n#outer()",
    )
    .expect("a package the shipped package imports must be staged too");
}

#[test]
fn extension_shipped_local_package_renders() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let result = render_acme_typst(
        |ext| {
            package(
                ext,
                "local",
                "zzloc",
                "0.1.0",
                "#let zzloc() = [ZZ-LOCAL]\n",
            )
        },
        "#import \"@local/zzloc:0.1.0\": zzloc\n#zzloc()",
    )
    .expect("an extension's @local package must be staged and resolved");
    assert!(
        !result
            .render_output
            .diagnostics
            .iter()
            .any(|d| d.title.contains("Unsupported @local")),
        "no Unsupported @local warning for a staged namespace: {:?}",
        result.render_output.diagnostics
    );
}
