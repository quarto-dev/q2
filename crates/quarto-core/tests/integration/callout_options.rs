/*
 * callout_options.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * `callout-appearance` / `callout-icon` from a project's `_quarto.yml`
 * and from a document's front matter.
 */

//! End-to-end coverage for the `callout-appearance` and `callout-icon`
//! options.
//!
//! Quarto 1.10 applies both to every callout that doesn't set its own
//! `appearance=` / `icon=` attribute. A document's option wins over the
//! project's, at either level (top level or under `format: html:`), and
//! within one file the `format: html:` key wins over the top-level one.
//! Each test renders a temp project through the real CLI pipeline and
//! reads the classes on the callout's outer `<div>`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::render_to_file::RenderToFileOptions;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

/// Render `doc.qmd` (with `front_matter` and `body`) in a default
/// project whose `_quarto.yml` is `project_yml`, and return the rendered
/// HTML.
fn render(project_yml: &str, front_matter: &str, body: &str) -> String {
    let temp = TempDir::new().unwrap();
    let project_dir = temp
        .path()
        .canonicalize()
        .unwrap_or_else(|_| temp.path().to_path_buf());

    write(&project_dir.join("_quarto.yml"), project_yml);
    write(
        &project_dir.join("doc.qmd"),
        &format!("---\ntitle: Doc\n{front_matter}---\n\n{body}"),
    );

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(&project_dir, runtime.as_ref()).expect("discover");
    let options = RenderToFileOptions::default();
    let project_type = project_type_for(&project);
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        Format::html(),
        "html",
        &options,
        runtime.clone(),
    );

    let summary = pollster::block_on(pipeline.run()).expect("pipeline run");
    assert!(summary.pass1_failures.is_empty(), "pass1 failures");
    assert!(summary.pass2_failures.is_empty(), "pass2 failures");

    let out: PathBuf = project.output_dir.clone();
    std::fs::read_to_string(out.join("doc.html")).expect("rendered doc.html")
}

/// The `class` of each callout's outer `<div>`, in document order.
fn callout_classes(html: &str) -> Vec<String> {
    html.match_indices("<div class=\"callout ")
        .map(|(start, _)| {
            let rest = &html[start + "<div class=\"".len()..];
            rest[..rest.find('"').unwrap()].to_string()
        })
        .collect()
}

const PLAIN_CALLOUT: &str = "::: {.callout-warning}\nBody.\n:::\n";

#[test]
fn project_format_option_applies_to_callouts() {
    let html = render(
        "project:\n  type: default\nformat:\n  html:\n    callout-appearance: minimal\n",
        "",
        PLAIN_CALLOUT,
    );
    assert_eq!(
        callout_classes(&html),
        vec!["callout callout-style-simple callout-warning no-icon"]
    );
}

#[test]
fn project_top_level_option_applies_to_callouts() {
    let html = render(
        "project:\n  type: default\ncallout-appearance: simple\ncallout-icon: false\n",
        "",
        PLAIN_CALLOUT,
    );
    assert_eq!(
        callout_classes(&html),
        vec!["callout callout-style-simple callout-warning no-icon"]
    );
}

#[test]
fn document_option_wins_over_project_format_option() {
    let html = render(
        "project:\n  type: default\nformat:\n  html:\n    callout-appearance: minimal\n",
        "callout-appearance: default\n",
        PLAIN_CALLOUT,
    );
    assert_eq!(
        callout_classes(&html),
        vec!["callout callout-style-default callout-warning callout-titled"]
    );
}

#[test]
fn document_format_option_wins_over_its_top_level_option() {
    let html = render(
        "project:\n  type: default\n",
        "callout-appearance: minimal\nformat:\n  html:\n    callout-appearance: simple\n",
        PLAIN_CALLOUT,
    );
    assert_eq!(
        callout_classes(&html),
        vec!["callout callout-style-simple callout-warning"]
    );
}

#[test]
fn callout_attributes_win_over_options() {
    let html = render(
        "project:\n  type: default\nformat:\n  html:\n    callout-appearance: minimal\n",
        "callout-icon: false\n",
        "::: {.callout-warning appearance=\"default\" icon=\"true\"}\nBody.\n:::\n",
    );
    assert_eq!(
        callout_classes(&html),
        vec!["callout callout-style-default callout-warning callout-titled"]
    );
}
