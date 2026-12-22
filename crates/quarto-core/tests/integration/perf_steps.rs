/*
 * tests/integration/perf_steps.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * A website render reports the wall time of each head and tail step
 * (bd-static-first-page-rgtdljr8, Phase 0).
 *
 * Design: claude-notes/plans/2026-12-22-preview-static-first-page-latency.md
 */

//! The steps named here are the ones the static preview's latency work
//! reasons about: which of them a page needs before it can be served
//! (artifact flush, listing substitution, resource copy) and which it
//! does not (sitemap, llms.txt, search). A step that disappears from the
//! report silently would make a later measurement lie, so the names are
//! pinned.

use std::path::Path;
use std::sync::Arc;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::project::perf_steps::{StepStat, step_stats};
use quarto_core::render_to_file::RenderToFileOptions;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn render_website(project_dir: &Path) {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(project_dir, runtime.as_ref()).unwrap();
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
    let summary = pollster::block_on(pipeline.run()).expect("render succeeds");
    assert!(
        summary.pass1_failures.is_empty() && summary.pass2_failures.is_empty(),
        "unexpected failures: pass1={:?} pass2={:?}",
        summary.pass1_failures,
        summary.pass2_failures
    );
}

fn website_fixture() -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().unwrap();
    write(
        &dir.path().join("_quarto.yml"),
        "project:\n  type: website\nwebsite:\n  title: Steps\n",
    );
    write(
        &dir.path().join("index.qmd"),
        "---\ntitle: Home\n---\n\nHello.\n",
    );
    write(
        &dir.path().join("about.qmd"),
        "---\ntitle: About\n---\n\nAbout.\n",
    );
    dir
}

#[test]
fn website_render_reports_each_head_and_tail_step_once_in_pipeline_order() {
    let dir = website_fixture();
    render_website(dir.path());

    let stats: Vec<StepStat> = step_stats();
    let names: Vec<&str> = stats.iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        vec![
            "pass1",
            "pre_render",
            "pass2",
            "post_render.flush_artifacts",
            "post_render.site_assets",
            "post_render.sitemap",
            "post_render.aliases",
            "post_render.listings",
            "post_render.feeds",
            "post_render.index_redirect",
            "resources.copy",
            "manifest",
            "post_resources.llms",
            "post_resources.search_plan",
            "post_resources.search",
        ],
        "step names, in pipeline order"
    );
    for stat in &stats {
        assert_eq!(stat.calls, 1, "{} ran once", stat.name);
    }
}

#[test]
fn a_second_render_accumulates_into_the_same_steps() {
    let dir = website_fixture();
    render_website(dir.path());
    let first = step_stats();
    render_website(dir.path());
    let second = step_stats();

    assert!(!first.is_empty(), "the first render recorded steps");
    assert_eq!(
        first.iter().map(|s| s.name).collect::<Vec<_>>(),
        second.iter().map(|s| s.name).collect::<Vec<_>>(),
        "no step appears or disappears on a re-render"
    );
    for (a, b) in first.iter().zip(&second) {
        assert_eq!(b.calls, 2, "{} ran twice", b.name);
        assert!(b.wall_nanos >= a.wall_nanos, "{} is cumulative", b.name);
    }
}
