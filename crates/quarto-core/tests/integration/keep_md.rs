//! `keep-md` (plan `claude-notes/plans/2026-11-30-keep-md.md`): when the
//! option is true, the render writes the QMD serialization of the document
//! as it leaves the engine stage to `<stem>.<baseFormat>.md` beside the
//! source, as Quarto 1 does.
//!
//! Driven through `render_to_file` with `FixtureEngine`, so "execution" is
//! deterministic and needs no Python or R. The fixture replaces its
//! ```` ```{fixture-a} ```` cell with a recorded result.

#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::engine::{EngineRegistry, ExecutionPolicy, FixtureEngine};
use quarto_core::glob::RawGlob;
use quarto_core::overlay_runtime::RenderOverlay;
use quarto_core::project::discovery::{
    DiscoveryConfig, RenderableExtensions, discover_project_files,
};
use quarto_core::{RenderToFileOptions, RenderToFileResult, render_to_file};
use quarto_error_reporting::DiagnosticKind;
use quarto_source_map::{By, SourceInfo};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use serde_json::json;

const RESULT_A: &str = "EXECUTED-RESULT-A";
const RESULT_B: &str = "EXECUTED-RESULT-B";

const PLAIN_EXECUTE_FORM: &str =
    "---\ntitle: Plain\nexecute:\n  keep-md: true\n---\n\nNo code here.\n";
const PLAIN_TOP_FORM: &str = "---\ntitle: Plain\nkeep-md: true\n---\n\nNo code here.\n";
const PLAIN_OFF: &str = "---\ntitle: Plain\n---\n\nNo code here.\n";
const ENGINE_DOC: &str = "---\ntitle: Engine doc\nengine: fixture-a\nkeep-md: true\n---\n\nBefore.\n\n```{fixture-a}\nseed-cell-source\n```\n\nAfter.\n";
const TWO_ENGINE_DOC: &str = "---\ntitle: Two\nengine: [fixture-a, fixture-b]\nkeep-md: true\n---\n\n```{fixture-a}\nseed-a-source\n```\n\n```{fixture-b}\nseed-b-source\n```\n";
const ROUND_TRIP_DOC: &str = "---\ntitle: Round trip\nkeep-md: true\n---\n\n```{=latex}\n\\newpage\n```\n\n::: {#my-div .my-class}\nInside the div.\n:::\n\n![A caption](img.png){#fig-a}\n\n```{=html}\n<div class=\"raw-html\">raw</div>\n```\n";
const NOTEBOOK_KEEP_MD: &str = r##"{"cells":[{"cell_type":"markdown","metadata":{},"source":["---\nkeep-md: true\n---\n"]},{"cell_type":"code","execution_count":1,"metadata":{},"outputs":[{"output_type":"stream","name":"stdout","text":["stored output\n"]}],"source":["print('stored output')\n"]}],"metadata":{"kernelspec":{"name":"python3","language":"python"}},"nbformat":4,"nbformat_minor":5}"##;

fn registry() -> Arc<EngineRegistry> {
    let mut registry = EngineRegistry::new();
    registry.register(Arc::new(FixtureEngine::with_results(
        "fixture-a",
        vec![RESULT_A.to_string()],
    )));
    registry.register(Arc::new(FixtureEngine::with_results(
        "fixture-b",
        vec![RESULT_B.to_string()],
    )));
    Arc::new(registry)
}

fn temp_dir() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::TempDir::new().unwrap();
    let dir = quarto_system_runtime::canonicalize(temp.path()).unwrap();
    (temp, dir)
}

fn write(dir: &Path, name: &str, contents: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

fn base_options() -> RenderToFileOptions {
    RenderToFileOptions {
        engine_registry_override: Some(registry()),
        quiet: true,
        ..Default::default()
    }
}

fn render_with(
    input: &Path,
    options: &RenderToFileOptions,
    runtime: Arc<dyn SystemRuntime>,
) -> RenderToFileResult {
    render_to_file(input, "html", options, runtime).expect("render succeeds")
}

fn render(input: &Path) -> RenderToFileResult {
    render_with(input, &base_options(), Arc::new(NativeRuntime::new()))
}

fn html_of(result: &RenderToFileResult) -> String {
    std::fs::read_to_string(&result.output_path).expect("output written")
}

fn keep_md_warnings(result: &RenderToFileResult) -> Vec<String> {
    result
        .render_output
        .diagnostics
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::Warning))
        .filter(|d| d.title.to_lowercase().contains("keep-md"))
        .map(|d| d.title.clone())
        .collect()
}

fn md_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".md"))
        .collect();
    names.sort();
    names
}

// ---- Option reading -------------------------------------------------------

#[test]
fn execute_form_writes_the_kept_file_beside_the_source() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", PLAIN_EXECUTE_FORM);
    render(&input);
    let kept = std::fs::read_to_string(dir.join("doc.html.md")).expect("kept file written");
    assert!(kept.contains("No code here."), "{kept}");
}

#[test]
fn top_level_form_writes_the_kept_file() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", PLAIN_TOP_FORM);
    render(&input);
    let kept = std::fs::read_to_string(dir.join("doc.html.md")).expect("kept file written");
    assert!(kept.contains("No code here."), "{kept}");
}

#[test]
fn runtime_metadata_overlay_reaches_the_option() {
    // `--debug` states `-M keep-md:true` as a runtime overlay, so the
    // overlay must reach `execute.keep-md`.
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", PLAIN_OFF);
    let runtime = Arc::new(RenderOverlay::with_metadata(json!({"keep-md": true})))
        .apply(Arc::new(NativeRuntime::new()));
    render_with(&input, &base_options(), runtime);
    assert!(dir.join("doc.html.md").exists(), "{:?}", md_files(&dir));
}

#[test]
fn without_keep_md_nothing_is_written_and_output_is_identical() {
    let (_t_off, off) = temp_dir();
    let (_t_on, on) = temp_dir();
    let off_html = html_of(&render(&write(&off, "doc.qmd", PLAIN_OFF)));
    let on_html = html_of(&render(&write(&on, "doc.qmd", PLAIN_TOP_FORM)));
    assert_eq!(md_files(&off), Vec::<String>::new());
    assert_eq!(md_files(&on), vec!["doc.html.md".to_string()]);
    assert_eq!(off_html, on_html, "keep-md must not change the output");
}

// ---- Content --------------------------------------------------------------

#[test]
fn two_engines_are_both_presented_in_the_kept_file() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", TWO_ENGINE_DOC);
    render(&input);
    let kept = std::fs::read_to_string(dir.join("doc.html.md")).expect("kept file written");
    assert!(kept.contains(RESULT_A), "{kept}");
    assert!(kept.contains(RESULT_B), "{kept}");
    assert!(!kept.contains("seed-a-source"), "{kept}");
    assert!(!kept.contains("seed-b-source"), "{kept}");
}

#[test]
fn document_without_executable_cells_still_writes_the_file() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", PLAIN_TOP_FORM);
    render(&input);
    assert!(dir.join("doc.html.md").exists());
}

#[test]
fn post_engine_document_round_trips_raw_blocks_divs_figures_and_html() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", ROUND_TRIP_DOC);
    let result = render(&input);
    assert_eq!(keep_md_warnings(&result), Vec::<String>::new());
    let kept = std::fs::read_to_string(dir.join("doc.html.md")).expect("kept file written");
    for needle in [
        "{=latex}",
        "\\newpage",
        "my-div",
        "my-class",
        "fig-a",
        "{=html}",
        "raw-html",
    ] {
        assert!(kept.contains(needle), "missing {needle:?} in:\n{kept}");
    }
}

#[test]
fn kept_file_carries_the_merged_metadata() {
    let (_t, dir) = temp_dir();
    write(&dir, "_metadata.yml", "author: Directory Author\n");
    let input = write(&dir, "doc.qmd", PLAIN_TOP_FORM);
    render(&input);
    let kept = std::fs::read_to_string(dir.join("doc.html.md")).expect("kept file written");
    assert!(kept.contains("Directory Author"), "{kept}");
}

// ---- Gates ----------------------------------------------------------------

#[test]
fn ipynb_input_writes_nothing() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "notebook.ipynb", NOTEBOOK_KEEP_MD);
    let options = RenderToFileOptions {
        execution_policy: ExecutionPolicy::None,
        quiet: true,
        ..Default::default()
    };
    render_with(&input, &options, Arc::new(NativeRuntime::new()));
    assert_eq!(md_files(&dir), Vec::<String>::new());
}

#[test]
fn execution_policy_skip_writes_nothing_and_warns() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", ENGINE_DOC);
    let options = RenderToFileOptions {
        execution_policy: ExecutionPolicy::None,
        ..base_options()
    };
    let result = render_with(&input, &options, Arc::new(NativeRuntime::new()));
    assert!(result.render_output.execution_skipped);
    assert_eq!(md_files(&dir), Vec::<String>::new());
    assert_eq!(keep_md_warnings(&result).len(), 1, "one warning expected");
}

#[test]
fn preview_writes_nothing() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", PLAIN_TOP_FORM);
    let options = RenderToFileOptions {
        tex_preview: true,
        ..base_options()
    };
    render_with(&input, &options, Arc::new(NativeRuntime::new()));
    assert_eq!(md_files(&dir), Vec::<String>::new());
}

#[test]
fn input_already_named_as_a_kept_file_writes_nothing() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.html.md", PLAIN_TOP_FORM);
    render(&input);
    assert_eq!(md_files(&dir), vec!["doc.html.md".to_string()]);
}

#[test]
fn name_collision_with_the_render_output_warns_and_writes_nothing() {
    // The conventional kept path (`doc.gfm.md`) is this render's own output file. The
    // hybrid leg records its output path on the document, which is what the stage compares.
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", PLAIN_TOP_FORM);
    let options = RenderToFileOptions {
        output_path: Some(dir.join("doc.gfm.md")),
        ..base_options()
    };
    let result = render_to_file(&input, "gfm", &options, Arc::new(NativeRuntime::new()))
        .expect("render succeeds");
    assert_eq!(keep_md_warnings(&result).len(), 1, "one warning expected");
    let at_path = std::fs::read_to_string(dir.join("doc.gfm.md")).unwrap();
    assert!(
        !at_path.contains("keep-md"),
        "the path holds the render output, not the kept QMD:\n{at_path}"
    );
}

// ---- Degradation ----------------------------------------------------------

#[test]
fn write_failure_warns_and_does_not_fail_the_render() {
    let (_t, dir) = temp_dir();
    // A directory where the kept file belongs makes the write fail.
    std::fs::create_dir(dir.join("doc.html.md")).unwrap();
    let input = write(&dir, "doc.qmd", PLAIN_TOP_FORM);
    let result = render(&input);
    assert!(html_of(&result).contains("No code here."));
    assert_eq!(keep_md_warnings(&result).len(), 1, "one warning expected");
}

// ---- Discovery ------------------------------------------------------------

fn discover(dir: &Path, patterns: &[&str]) -> Vec<String> {
    let raw: Vec<RawGlob> = patterns
        .iter()
        .map(|p| RawGlob::new(*p, SourceInfo::generated(By::programmatic_config())))
        .collect();
    let output_dir = dir.join("_site");
    let exts = RenderableExtensions::fixed();
    let config = DiscoveryConfig {
        project_dir: dir,
        output_dir: &output_dir,
        render_patterns: &raw,
        renderable_extensions: &exts,
    };
    let files = discover_project_files(&config, &NativeRuntime::new())
        .unwrap()
        .files;
    let mut rels: Vec<String> = files
        .iter()
        .map(|p| {
            p.strip_prefix(dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    rels.sort();
    rels
}

#[test]
fn discovery_drops_a_kept_file_whose_source_is_also_discovered() {
    let (_t, dir) = temp_dir();
    write(&dir, "doc.qmd", PLAIN_OFF);
    write(&dir, "doc.html.md", "kept\n");
    write(&dir, "doc.pdf.md", "kept\n");
    assert_eq!(
        discover(&dir, &["**/*.qmd", "**/*.md"]),
        vec!["doc.qmd".to_string()]
    );
}

#[test]
fn discovery_keeps_a_lone_file_that_looks_like_a_kept_file() {
    let (_t, dir) = temp_dir();
    write(&dir, "doc.qmd", PLAIN_OFF);
    write(&dir, "notes.html.md", "not a kept file\n");
    assert_eq!(
        discover(&dir, &["**/*.qmd", "**/*.md"]),
        vec!["doc.qmd".to_string(), "notes.html.md".to_string()]
    );
}

#[test]
fn a_second_render_does_not_reingest_the_kept_file() {
    let (_t, dir) = temp_dir();
    let input = write(&dir, "doc.qmd", PLAIN_TOP_FORM);
    render(&input);
    assert!(dir.join("doc.html.md").exists());
    assert_eq!(
        discover(&dir, &["**/*.qmd", "**/*.md"]),
        vec!["doc.qmd".to_string()]
    );
}
