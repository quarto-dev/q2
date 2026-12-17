/*
 * tests/integration/pandoc_typst_bibliography_output_dir.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1011: a Typst render of a project with an `output-dir` must find
 * the `bibliography:` file that `typst compile` reads.
 */

//! With `citeproc: false` the `.typ` carries `#bibliography(...)`, which
//! `typst compile` resolves relative to the `.typ` file, that is, in the
//! output directory. The resource collector queues image copies from the
//! AST; the `bibliography:` value sits in the metadata, so it needs its
//! own copy. Like `pandoc_typst_resource_copy.rs`, this needs a real
//! `ProjectPipeline` render: a bare single-file render writes beside the
//! source, where the file already is.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, ProjectRenderSummary, project_type_for};
use quarto_core::render_to_file::{RenderToFileOptions, render_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

const BIB: &str = "@book{a, title={A}, author={B}, year={2000}}\n";

fn render_project(fixture: impl FnOnce(&Path)) -> (TempDir, PathBuf, ProjectRenderSummary) {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    fixture(&project_dir);

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(&project_dir, runtime.as_ref()).unwrap();

    let options = RenderToFileOptions::default();
    let project_type = project_type_for(&project);
    let format = Format::from_format_string("typst").unwrap();
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        format,
        "typst",
        &options,
        runtime.clone(),
    );
    let summary = pollster::block_on(pipeline.run()).unwrap_or_else(|e| panic!("pipeline: {e}"));
    (temp, project_dir, summary)
}

fn assert_compiled_pdf(summary: &ProjectRenderSummary) {
    assert!(
        summary.pass1_failures.is_empty() && summary.pass2_failures.is_empty(),
        "expected a clean render: pass1={:?} pass2={:?}",
        summary.pass1_failures,
        summary.pass2_failures
    );
    assert_eq!(summary.outputs.len(), 1, "{summary:?}");
    let output_path = &summary.outputs[0].output_path;
    let bytes = std::fs::read(output_path)
        .unwrap_or_else(|e| panic!("expected {} to exist: {e}", output_path.display()));
    assert!(
        bytes.starts_with(b"%PDF-"),
        "expected a PDF at {}",
        output_path.display()
    );
}

/// The issue's reproduction: `output-dir: _site`, front-matter
/// `bibliography:` beside the document, `citeproc: false`.
#[test]
fn typst_output_dir_render_finds_front_matter_bibliography() {
    let (_temp, project_dir, summary) = render_project(|dir| {
        write(&dir.join("_quarto.yml"), "project:\n  output-dir: _site\n");
        write(
            &dir.join("index.qmd"),
            "---\nformat: typst\nbibliography: references.bib\nciteproc: false\n---\n\n[@a]\n",
        );
        write(&dir.join("references.bib"), BIB);
    });
    assert_compiled_pdf(&summary);
    assert_eq!(
        summary.outputs[0].output_path,
        project_dir.join("_site/index.pdf")
    );
    assert!(project_dir.join("_site/references.bib").is_file());
}

/// A document in a subdirectory, with the bibliography declared in
/// `_quarto.yml` (so it resolves against the project root, not the
/// document's directory).
#[test]
fn typst_output_dir_render_finds_project_bibliography_from_subdir() {
    let (_temp, project_dir, summary) = render_project(|dir| {
        write(
            &dir.join("_quarto.yml"),
            "project:\n  output-dir: _site\nbibliography: refs/references.bib\n",
        );
        write(
            &dir.join("chapters/doc.qmd"),
            "---\nformat: typst\nciteproc: false\n---\n\n[@a]\n",
        );
        write(&dir.join("refs/references.bib"), BIB);
    });
    assert_compiled_pdf(&summary);
    assert_eq!(
        summary.outputs[0].output_path,
        project_dir.join("_site/chapters/doc.pdf")
    );
    // The `.typ` spells the path as written, relative to itself.
    assert!(
        project_dir
            .join("_site/chapters/refs/references.bib")
            .is_file()
    );
}

/// Render `doc` as `q2 preview` does: into a request directory under the
/// project's `.quarto/preview-out/`.
///
/// Besides the render succeeding, each of `expected` (as the `.typ` spells
/// it) must now sit beside the compiled PDF (the `.typ` is removed after
/// compiling, so the PDF marks where it was).
fn render_into_request_dir(files: &[(&str, &str)], doc: &str, expected: &[&str]) {
    let temp = TempDir::new().unwrap();
    let root = canonical(temp.path());
    for (path, contents) in files {
        write(&root.join(path), contents);
    }
    let options = RenderToFileOptions {
        output_dir: Some(root.join(".quarto/preview-out/t")),
        quiet: true,
        ..Default::default()
    };
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    render_to_file(&root.join(doc), "typst", &options, runtime)
        .unwrap_or_else(|e| panic!("render into the request directory: {e}"));
    let request_dir = root.join(".quarto/preview-out/t");
    let pdf = walk(&request_dir)
        .into_iter()
        .find(|p| p.extension().is_some_and(|e| e == "pdf"))
        .unwrap_or_else(|| panic!("no PDF under {}", request_dir.display()));
    for rel in expected {
        let copied = pdf.parent().unwrap().join(rel);
        assert!(copied.is_file(), "{} was not copied", copied.display());
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

const CITING: &str = "---\nformat: typst\nbibliography: references.bib\n---\n\n[@a]\n";

/// `q2 preview` of a document without a project.
#[test]
fn typst_request_dir_render_finds_bibliography_without_a_project() {
    render_into_request_dir(
        &[("index.qmd", CITING), ("references.bib", BIB)],
        "index.qmd",
        &["references.bib"],
    );
}

/// `q2 preview` of a document in a default project.
#[test]
fn typst_request_dir_render_finds_bibliography_in_a_project() {
    render_into_request_dir(
        &[
            ("_quarto.yml", "project:\n  title: x\n"),
            ("index.qmd", CITING),
            ("references.bib", BIB),
        ],
        "index.qmd",
        &["references.bib"],
    );
}

/// `q2 preview` in a project whose `output-dir` the request directory is
/// not inside.
#[test]
fn typst_request_dir_render_finds_bibliography_with_an_output_dir() {
    render_into_request_dir(
        &[
            ("_quarto.yml", "project:\n  output-dir: _site\n"),
            ("index.qmd", CITING),
            ("references.bib", BIB),
        ],
        "index.qmd",
        &["references.bib"],
    );
}

/// A document in a subdirectory, with `bibliography:` and `csl:` declared
/// in `_quarto.yml`, previewed.
#[test]
fn typst_request_dir_render_finds_project_bibliography_and_csl_from_subdir() {
    let csl = r#"<?xml version="1.0" encoding="utf-8"?>
<style xmlns="http://purl.org/net/xbiblio/csl" class="in-text" version="1.0">
  <info><title>t</title><id>t</id><updated>2024-01-01T00:00:00+00:00</updated></info>
  <citation><layout><text variable="title"/></layout></citation>
  <bibliography><layout><text variable="title"/></layout></bibliography>
</style>
"#;
    render_into_request_dir(
        &[
            (
                "_quarto.yml",
                "project:\n  title: x\nbibliography: refs/references.bib\ncsl: refs/style.csl\n",
            ),
            ("chapters/doc.qmd", "---\nformat: typst\n---\n\n[@a]\n"),
            ("refs/references.bib", BIB),
            ("refs/style.csl", csl),
        ],
        "chapters/doc.qmd",
        &["refs/references.bib", "refs/style.csl"],
    );
}

/// GH #1627: a document in a subdirectory, no `output-dir`, with a
/// front-matter `bibliography:` beside it. The `.typ` sits in `sub/`, and
/// `typst compile --root <project>` must find the file there: the `.typ`
/// spells it root-relative (`/sub/refs.bib`), not project-relative
/// (`sub/refs.bib`, which Typst read as `sub/sub/refs.bib`).
#[test]
fn typst_render_finds_front_matter_bibliography_from_subdir() {
    let (_temp, project_dir, summary) = render_project(|dir| {
        write(&dir.join("_quarto.yml"), "project:\n  type: default\n");
        write(
            &dir.join("sub/doc.qmd"),
            "---\nformat:\n  typst:\n    keep-typ: true\nbibliography: refs.bib\n---\n\n[@a]\n",
        );
        write(&dir.join("sub/refs.bib"), BIB);
    });
    assert_compiled_pdf(&summary);
    assert_eq!(
        summary.outputs[0].output_path,
        project_dir.join("sub/doc.pdf")
    );
    let typ = std::fs::read_to_string(project_dir.join("sub/doc.typ")).unwrap();
    assert!(
        typ.contains(r#"#bibliography(("/sub/refs.bib"))"#),
        "expected a root-relative bibliography path in the .typ"
    );
}
