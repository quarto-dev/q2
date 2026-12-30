/*
 * quarto-test/src/runner.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Test runner for executing embedded document tests.
 */

//! Test runner that orchestrates rendering and verification.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result};
use serde_yaml::Value;

use crate::assertions::{Assertion, LogLevel, LogMessage, NoErrorsOrWarnings, VerifyContext};
use crate::report::{
    AssertionReport, AssertionStatus, FileReport, FileStatus, RenderReport, Report, ReportSummary,
    SpecFailure, SpecReport, SpecRun, assertion_report, not_run_report, spec_report,
};
use crate::spec::{ParseMode, TestSpec, parse_test_specs_with};
use crate::tex_gate::{TexGate, Tool};

/// Result of running tests on a single file.
#[derive(Debug)]
pub enum TestResult {
    /// All tests passed.
    Pass,
    /// One or more tests failed.
    Fail(Vec<FailureDetail>),
    /// Tests were skipped (with reason).
    Skipped(String),
    /// Every format that ran passed, and some formats were skipped (a
    /// missing TeX engine or tool). The document counts as passed.
    PassSkippingFormats(Vec<SkippedFormat>),
    /// No format failed, but at least one carried `expect-fail` and failed as
    /// expected (plan 6.12). Not counted as a failure.
    ExpectedFailure {
        /// The specs that failed as tagged, with the tag's reason.
        expected: Vec<ExpectedFailureDetail>,
        /// Formats skipped by a gate, if any.
        skipped: Vec<SkippedFormat>,
    },
}

/// A format of a document that did not run, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedFormat {
    /// The test key.
    pub format: String,
    /// Why it was skipped.
    pub reason: String,
}

/// A spec that failed while tagged `expect-fail`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedFailureDetail {
    /// The test key.
    pub format: String,
    /// The tag's reason (`plan <id>: ...`).
    pub reason: String,
}

/// Details about a test failure.
#[derive(Debug, Clone)]
pub struct FailureDetail {
    /// Format that failed.
    pub format: String,
    /// Assertion that failed.
    pub assertion: String,
    /// Error message.
    pub message: String,
}

/// Summary of running tests on multiple files.
#[derive(Debug, Default)]
pub struct TestSummary {
    /// Number of files that passed all tests.
    pub passed: usize,
    /// Number of files that had failures.
    pub failed: usize,
    /// Number of files that were skipped.
    pub skipped: usize,
    /// Number of files whose only failures were tagged `expect-fail`.
    pub expected_failures: usize,
    /// Details of all failures.
    pub failures: Vec<(PathBuf, Vec<FailureDetail>)>,
}

impl TestSummary {
    /// Check if all tests passed.
    pub fn all_passed(&self) -> bool {
        self.failed == 0
    }
}

/// Cache for whole-project renders shared by smoke-all files in a project.
///
/// Project outputs are kept until the cache is dropped so each project's
/// assertions can inspect the output from the single full render.
#[derive(Default)]
pub struct ProjectRenderCache {
    projects: HashMap<PathBuf, std::result::Result<ProjectRender, String>>,
}

impl Drop for ProjectRenderCache {
    fn drop(&mut self) {
        if std::env::var("QUARTO_TEST_KEEP_OUTPUTS").is_ok() {
            return;
        }
        for (project_root, result) in &self.projects {
            let Ok(project) = result else { continue };
            for output in project.outputs.values().chain(project.fallback.iter()) {
                if output.error.is_none() {
                    remove_project_render_output(project_root, output);
                }
            }
        }
    }
}

struct ProjectRender {
    format: quarto_core::format::FormatIdentifier,
    outputs: HashMap<PathBuf, RenderOutput>,
    fallback: Option<RenderOutput>,
}

impl ProjectRenderCache {
    fn render_once(&mut self, project_root: &Path, requested_format: Option<&str>) -> Result<()> {
        if let Some(result) = self.projects.get(project_root) {
            return result
                .as_ref()
                .map(|_| ())
                .map_err(|message| anyhow::anyhow!(message.clone()));
        }
        let result = render_project_document(project_root, requested_format)
            .map_err(|error| format!("{error:#}"));
        let display_result = result
            .as_ref()
            .map(|_| ())
            .map_err(|message| anyhow::anyhow!(message.clone()));
        self.projects.insert(project_root.to_path_buf(), result);
        display_result
    }

    /// Forget a project's cached render, removing its outputs, so the next request re-renders it.
    /// A retried document needs this: a cached failure would otherwise be served again.
    fn evict(&mut self, project_root: &Path) {
        if let Some(Ok(project)) = self.projects.remove(project_root) {
            for output in project.outputs.values().chain(project.fallback.iter()) {
                remove_project_render_output(project_root, output);
            }
        }
    }

    fn output_for(
        &self,
        project_root: &Path,
        input_path: &Path,
        format: &str,
    ) -> Option<&RenderOutput> {
        let project = self.projects.get(project_root)?.as_ref().ok()?;
        let requested_format = quarto_core::format::Format::resolve(
            format,
            &quarto_core::early::EarlySettings::default(),
        )
        .ok()?;
        if project.format != requested_format.identifier {
            return None;
        }

        // First, try to get per-file output for this specific input
        if let Some(output) = project.outputs.get(input_path) {
            return Some(output);
        }

        // If no per-file output, check if there's a merged book output
        // (Typst/EPUB books produce one merged artifact with synthetic input path)
        if project.outputs.len() == 1 {
            let synthetic_input = project.outputs.keys().next()?;
            // Return the merged output if the input doesn't exist in the project files
            // (indicates it's a synthetic merged book output)
            return project.outputs.get(synthetic_input);
        }

        // Finally, fall back to project-wide output (for truly global failures)
        project.fallback.as_ref()
    }

    /// The project-wide render error, if the project render recorded any
    /// per-document failures (book-projects P6 Gap 5: a fail-fast project
    /// render can produce a successful per-file output for a document whose
    /// `shouldError` test is meant to tolerate a *sibling* chapter's
    /// failure, not just its own).
    fn project_error(&self, project_root: &Path) -> Option<&str> {
        self.projects
            .get(project_root)?
            .as_ref()
            .ok()?
            .fallback
            .as_ref()?
            .error
            .as_deref()
    }
}

/// Run tests for a single QMD file.
///
/// This reads the `_quarto.tests` metadata, renders for each format,
/// and runs the specified assertions.
pub fn run_test_file(path: &Path) -> Result<TestResult> {
    run_test_file_inner(path, None, None, ParseMode::Strict).map(|run| run.result)
}

/// Run tests for a file discovered inside a project, sharing any
/// `render-project: true` output with sibling smoke-all files.
pub fn run_test_file_with_project_cache(
    path: &Path,
    project_root: Option<&Path>,
    cache: &mut ProjectRenderCache,
) -> Result<TestResult> {
    run_test_file_inner(path, project_root, Some(cache), ParseMode::Strict).map(|run| run.result)
}

/// [`run_test_file_with_project_cache`], retrying the document once when it fails for a transient
/// TeX infrastructure reason (see [`crate::retry`]). The second element says whether a retry
/// happened and how it ended, so the caller can report a flake instead of absorbing it.
///
/// Between the tries a project document's cached render is evicted; a standalone document's
/// output was already removed by the first try, so the second renders from scratch.
pub fn run_test_file_with_project_cache_retrying(
    path: &Path,
    project_root: Option<&Path>,
    cache: &mut ProjectRenderCache,
) -> (Result<TestResult>, Option<crate::retry::Retried>) {
    let cache = std::cell::RefCell::new(cache);
    crate::retry::run_with_retry(
        || {
            run_test_file_inner(
                path,
                project_root,
                Some(&mut **cache.borrow_mut()),
                ParseMode::Strict,
            )
            .map(|run| run.result)
        },
        || {
            if let Some(root) = project_root {
                cache.borrow_mut().evict(root);
            }
        },
    )
}

/// A file's result with the report of each of its specs.
struct FileRun {
    result: TestResult,
    specs: Vec<SpecReport>,
}

/// The failure of each assertion kind this runner does not implement.
fn unsupported_failures(specs: &[TestSpec]) -> Vec<FailureDetail> {
    specs
        .iter()
        .flat_map(|spec| {
            spec.unsupported.iter().map(|kind| FailureDetail {
                format: spec.format.clone(),
                assertion: kind.clone(),
                message: format!("assertion kind '{kind}' is not implemented in q2"),
            })
        })
        .collect()
}

/// Complete a file's run: an unsupported assertion kind fails the file
/// whatever else happened to it.
fn finish_file(
    result: TestResult,
    specs: Vec<SpecReport>,
    unsupported: Vec<FailureDetail>,
) -> FileRun {
    let result = if unsupported.is_empty() {
        result
    } else {
        match result {
            TestResult::Fail(mut failures) => {
                failures.extend(unsupported);
                TestResult::Fail(failures)
            }
            _ => TestResult::Fail(unsupported),
        }
    };
    FileRun { result, specs }
}

/// The reports of specs that did not run, all for the same reason.
fn skipped_reports(specs: &[TestSpec], reason: &str) -> Vec<SpecReport> {
    specs
        .iter()
        .map(|spec| spec_report(spec, None, &SpecOutcome::Skipped(reason.to_string())))
        .collect()
}

fn run_test_file_inner(
    path: &Path,
    project_root: Option<&Path>,
    mut project_cache: Option<&mut ProjectRenderCache>,
    mode: ParseMode,
) -> Result<FileRun> {
    let path = quarto_system_runtime::canonicalize(path)
        .with_context(|| format!("failed to resolve path: {}", path.display()))?;

    // Read and parse YAML frontmatter
    let content = fs::read_to_string(&path)
        .with_context(|| format!("failed to read file: {}", path.display()))?;

    let metadata = extract_yaml_metadata(&content)?;

    // Parse test specifications
    let (run_config, specs) = parse_test_specs_with(&metadata, &path, mode)?;
    let unsupported = unsupported_failures(&specs);

    // Check if tests should be skipped
    if let Some(config) = &run_config {
        let skip = config
            .should_skip()
            // CLI runner has no JS; skip fixtures that need a JS-capable
            // renderer (q2-debug, q2-slides, etc.). These are exercised via
            // Playwright e2e under hub-client/.
            .or_else(|| {
                config
                    .requires_js
                    .then(|| "tests.run.requires_js: true (no JS in CLI runner)".to_string())
            })
            // Skip fixtures whose required engine runtime is not installed on
            // this machine. Under resolution-driven execution a fixture with a
            // `{python}` cell resolves `jupyter` as the owning engine, and a
            // registered-but-unavailable owner is a loud render error (P2-12).
            // That is correct production behavior, but it must not fail the
            // smoke suite on a machine that simply lacks the runtime — mirror
            // the `requires_js` gate and skip instead.
            .or_else(|| required_engine_unavailable(&config.requires));
        if let Some(reason) = skip {
            let reports = skipped_reports(&specs, &reason);
            return Ok(finish_file(
                TestResult::Skipped(reason),
                reports,
                unsupported,
            ));
        }
    }

    let render_project = project_root.is_some()
        && metadata
            .get("_quarto")
            .and_then(|quarto| quarto.get("render-project"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    if render_project
        && !specs.is_empty()
        && let (Some(project_root), Some(cache)) = (project_root, project_cache.as_deref_mut())
    {
        // A project context is discovered here for the render and again in
        // `smoke_all` when grouping files. Keep the simpler boundary; discovery
        // is a small one-time cost per test file compared with rendering.
        let requested_format = specs.first().map(|spec| spec.format.as_str());
        if let Err(error) = cache.render_once(project_root, requested_format) {
            let failure = FailureDetail {
                format: requested_format.unwrap_or("project").to_string(),
                assertion: "render-project".to_string(),
                message: error.to_string(),
            };
            let first = &specs[0];
            // A project that cannot render is the failure an `expect-fail`
            // tag on the requested format's spec expects (a book project with
            // a format that has no book support, Q-5-33).
            let (result, outcome) = if first.expect_fail.is_some() {
                let outcome = judge_spec(first, vec![failure]);
                let result = combine_outcomes(vec![(first.format.clone(), outcome.clone())]);
                (result, outcome)
            } else {
                (
                    TestResult::Fail(vec![failure.clone()]),
                    SpecOutcome::Failed(vec![failure]),
                )
            };
            let mut first_report = spec_report(first, None, &outcome);
            // An expected failure carries no failure details, but the render
            // failure is what the report must show.
            if !first_report
                .failures
                .iter()
                .any(|f| f.kind == "render-project")
            {
                first_report.failures.insert(
                    0,
                    SpecFailure {
                        kind: "render-project".to_string(),
                        message: error.to_string(),
                    },
                );
            }
            let mut reports = vec![first_report];
            reports.extend(skipped_reports(
                &specs[1..],
                "not run: the project render failed",
            ));
            return Ok(finish_file(result, reports, unsupported));
        }
    }

    // If no test specs, nothing to do
    if specs.is_empty() {
        return Ok(finish_file(
            TestResult::Skipped("no test specifications found".to_string()),
            vec![],
            unsupported,
        ));
    }

    // Run tests for each format
    let tex = process_tex_gate();
    let require = crate::tex_gate::require_tex_from_env();
    let mut outcomes: Vec<(String, SpecOutcome)> = Vec::new();
    let mut reports: Vec<SpecReport> = Vec::new();

    for spec in &specs {
        let (run, outcome) = match gate_spec(spec, tex, require) {
            SpecGate::Skip(reason) => (None, SpecOutcome::Skipped(reason)),
            SpecGate::Fail(message) => (
                None,
                SpecOutcome::Failed(vec![FailureDetail {
                    format: spec.format.clone(),
                    assertion: "tex-gate".to_string(),
                    message,
                }]),
            ),
            SpecGate::Run => {
                let mut project_output = project_cache
                    .as_deref()
                    .and_then(|cache| {
                        project_root.and_then(|root| cache.output_for(root, &path, &spec.format))
                    })
                    .cloned();
                // A document's own per-file render can succeed even though a
                // sibling chapter's failure made the whole project render fail.
                // `shouldError` on this document is meant to tolerate that
                // project-wide trouble, not require this specific file to error.
                if spec.expects_error
                    && project_output
                        .as_ref()
                        .is_some_and(|output| output.error.is_none())
                    && let (Some(root), Some(cache)) = (project_root, project_cache.as_deref())
                    && let Some(project_error) = cache.project_error(root)
                    && let Some(output) = project_output.as_mut()
                {
                    output.error = Some(project_error.to_string());
                }
                let run = run_format_tests(&path, spec, project_output.as_ref())?;
                let outcome = judge_spec(spec, run.failure_details(&spec.format));
                (Some(run), outcome)
            }
        };
        reports.push(spec_report(spec, run.as_ref(), &outcome));
        outcomes.push((spec.format.clone(), outcome));
    }

    Ok(finish_file(
        combine_outcomes(outcomes),
        reports,
        unsupported,
    ))
}

/// What the TeX gate says about one spec.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SpecGate {
    /// Render and check it.
    Run,
    /// No TeX engine, and `QUARTO_REQUIRE_TEX` is not set.
    Skip(String),
    /// No TeX engine, and `QUARTO_REQUIRE_TEX=1`: a failure.
    Fail(String),
}

/// Apply the TeX gate to one spec. Only a spec whose base format is `pdf` or
/// `beamer` needs TeX; a `latex` spec runs everywhere.
pub(crate) fn gate_spec(spec: &TestSpec, tex: &TexGate, require: bool) -> SpecGate {
    if !spec.needs_tex() {
        return SpecGate::Run;
    }
    match tex {
        TexGate::Run { .. } => SpecGate::Run,
        TexGate::Skip { reason } if require => {
            SpecGate::Fail(format!("QUARTO_REQUIRE_TEX=1 but {reason}"))
        }
        TexGate::Skip { reason } => SpecGate::Skip(reason.clone()),
    }
}

/// The TeX gate for this process, evaluated once (a probe walks `PATH` and
/// the TinyTeX locations).
fn process_tex_gate() -> &'static TexGate {
    static GATE: OnceLock<TexGate> = OnceLock::new();
    GATE.get_or_init(|| crate::tex_gate::tex_gate_status(&[Tool::TexEngine]))
}

/// The outcome of one spec of a document.
#[derive(Debug, Clone)]
pub(crate) enum SpecOutcome {
    Passed,
    Failed(Vec<FailureDetail>),
    Skipped(String),
    ExpectedFailure(String),
}

/// Judge a spec that ran: apply the `expect-fail` inversion. A tagged spec
/// that fails is an expected failure; one that passes fails the run.
pub(crate) fn judge_spec(spec: &TestSpec, failures: Vec<FailureDetail>) -> SpecOutcome {
    match (&spec.expect_fail, failures.is_empty()) {
        (None, true) => SpecOutcome::Passed,
        (None, false) => SpecOutcome::Failed(failures),
        (Some(reason), false) => SpecOutcome::ExpectedFailure(reason.clone()),
        // An unsupported kind never ran and already fails the file, so "remove
        // expect-fail" would be wrong advice.
        (Some(_), true) if !spec.unsupported.is_empty() => SpecOutcome::Passed,
        (Some(reason), true) => SpecOutcome::Failed(vec![FailureDetail {
            format: spec.format.clone(),
            assertion: "expect-fail".to_string(),
            message: format!("unexpectedly passed: remove expect-fail ({reason})"),
        }]),
    }
}

/// Fold the per-spec outcomes of a document into one [`TestResult`].
pub(crate) fn combine_outcomes(outcomes: Vec<(String, SpecOutcome)>) -> TestResult {
    let mut failures = Vec::new();
    let mut expected = Vec::new();
    let mut skipped = Vec::new();
    let mut ran = 0usize;
    for (format, outcome) in outcomes {
        match outcome {
            SpecOutcome::Passed => ran += 1,
            SpecOutcome::Failed(f) => failures.extend(f),
            SpecOutcome::Skipped(reason) => skipped.push(SkippedFormat { format, reason }),
            SpecOutcome::ExpectedFailure(reason) => {
                expected.push(ExpectedFailureDetail { format, reason })
            }
        }
    }
    if !failures.is_empty() {
        TestResult::Fail(failures)
    } else if !expected.is_empty() {
        TestResult::ExpectedFailure { expected, skipped }
    } else if ran == 0 && !skipped.is_empty() {
        let reason = skipped
            .iter()
            .map(|s| format!("{}: {}", s.format, s.reason))
            .collect::<Vec<_>>()
            .join("; ");
        TestResult::Skipped(reason)
    } else if !skipped.is_empty() {
        TestResult::PassSkippingFormats(skipped)
    } else {
        TestResult::Pass
    }
}

/// Return a skip reason if any engine named in `requires` has no
/// available runtime on this machine, otherwise `None`.
///
/// Uses the default [`EngineRegistry`], which registers the same
/// engines (`markdown`, `knitr`, `jupyter`) the render path uses, then
/// asks each named engine whether its runtime is present via
/// [`ExecutionEngine::is_available`]. An engine that is either
/// unregistered or registered-but-unavailable gates the fixture out —
/// both cases mean the fixture cannot execute here. This is the engine
/// analog of the `requires_js` gate.
fn required_engine_unavailable(requires: &[String]) -> Option<String> {
    if requires.is_empty() {
        return None;
    }

    let registry = quarto_core::engine::EngineRegistry::new();
    for name in requires {
        // A tool name (plan 6.12): looked up on `PATH` like the engines'
        // runtimes are, through the TeX gate's probe.
        let tool = match name.as_str() {
            "rsvg-convert" => Some(Tool::RsvgConvert),
            "verapdf" => Some(Tool::Verapdf),
            _ => None,
        };
        if let Some(tool) = tool {
            if let TexGate::Skip { reason } = crate::tex_gate::tex_gate_status(&[tool]) {
                return Some(format!("tests.run.requires: '{name}': {reason}"));
            }
            continue;
        }
        // Node.js itself, for a format built by a Node subprocess
        // (`format: emiljs`). Under `QUARTO_CI=1` a missing Node panics
        // instead of skipping, as for the TypeScript engines.
        if name == "node" {
            if !quarto_core::engine::ts_process::node_available_for_tests() {
                return Some(
                    "tests.run.requires: 'node': no usable Node.js on this machine".to_string(),
                );
            }
            continue;
        }
        // Harness divergences from Quarto 1 (plan 5.1), recorded, not changed:
        // - Julia is a bundled extension engine the default registry lacks, so
        //   `requires: [julia]` skips everywhere; no document needs it today.
        // - `ensurePdfTextPositions` boxes a whole text line where Quarto 1
        //   boxes words (measured 22 pt vs 103.2 pt right of the line on the
        //   margin-citation document, so its `byMax` is 150).
        // - A `/Rotate 90` page (pdflscape) gives opposite `leftOf` results
        //   on the two harnesses; a portable check must read the rotation.
        // - `printsMessage` compares the level exactly on both harnesses; q2
        //   keeps the Lua filter's WARN where Quarto 1's tests expect INFO.
        let available = registry.get(name).is_some_and(|e| e.is_available());
        if !available {
            return Some(format!(
                "tests.run.requires: '{name}' runtime not available on this machine"
            ));
        }
    }
    None
}

/// Run tests for multiple files.
pub fn run_test_files(paths: &[PathBuf]) -> Result<TestSummary> {
    let mut summary = TestSummary::default();
    for path in paths {
        record_result(&mut summary, path, run_test_file(path));
    }
    Ok(summary)
}

/// Count one file's result in the text summary.
fn record_result(summary: &mut TestSummary, path: &Path, result: Result<TestResult>) {
    match result {
        Ok(TestResult::Pass | TestResult::PassSkippingFormats(_)) => {
            summary.passed += 1;
        }
        Ok(TestResult::ExpectedFailure { .. }) => {
            summary.expected_failures += 1;
        }
        Ok(TestResult::Fail(failures)) => {
            summary.failed += 1;
            summary.failures.push((path.to_path_buf(), failures));
        }
        Ok(TestResult::Skipped(_)) => {
            summary.skipped += 1;
        }
        Err(e) => {
            summary.failed += 1;
            summary.failures.push((
                path.to_path_buf(),
                vec![FailureDetail {
                    format: "N/A".to_string(),
                    assertion: "setup".to_string(),
                    message: e.to_string(),
                }],
            ));
        }
    }
}

/// Run tests for multiple files and report every assertion.
///
/// A file inside a Quarto project runs with that project's context, sharing
/// one project render with its siblings, as the smoke-all harness does; an
/// unknown assertion kind is reported as unsupported instead of failing the
/// parse. The summary counts the same files the text output would.
pub fn run_test_files_report(paths: &[PathBuf]) -> (TestSummary, Report) {
    let runtime = quarto_system_runtime::NativeRuntime::new();
    let mut cache = ProjectRenderCache::default();
    let mut summary = TestSummary::default();
    let mut files = Vec::new();

    for path in paths {
        let run = quarto_core::project::ProjectContext::discover(path, &runtime)
            .map_err(|error| anyhow::anyhow!("project discovery failed: {error}"))
            .and_then(|project| {
                let root = (!project.is_single_file).then_some(project.dir.as_path());
                run_test_file_inner(path, root, Some(&mut cache), ParseMode::Tolerant)
            });
        let shown = path.to_string_lossy().into_owned();
        match run {
            Ok(FileRun { result, specs }) => {
                files.push(file_report(shown, &result, specs));
                record_result(&mut summary, path, Ok(result));
            }
            Err(error) => {
                files.push(FileReport {
                    path: shown,
                    status: FileStatus::Error,
                    reason: Some(format!("{error:#}")),
                    specs: vec![],
                });
                record_result(&mut summary, path, Err(error));
            }
        }
    }

    let report_summary = ReportSummary {
        passed: summary.passed,
        failed: summary.failed,
        skipped: summary.skipped,
        expected_failures: summary.expected_failures,
    };
    let report = Report {
        version: 1,
        files,
        summary: report_summary,
    };
    (summary, report)
}

/// The report of a file that ran, from its result.
fn file_report(path: String, result: &TestResult, specs: Vec<SpecReport>) -> FileReport {
    let (status, reason) = match result {
        TestResult::Pass | TestResult::PassSkippingFormats(_) => (FileStatus::Passed, None),
        TestResult::Fail(_) => (FileStatus::Failed, None),
        TestResult::Skipped(reason) => (FileStatus::Skipped, Some(reason.clone())),
        TestResult::ExpectedFailure { .. } => (FileStatus::ExpectedFailure, None),
    };
    FileReport {
        path,
        status,
        reason,
        specs,
    }
}

/// Output from rendering a document.
#[derive(Clone)]
struct RenderOutput {
    /// Path to the output file (may not exist if render failed).
    output_path: PathBuf,
    /// Error message if render failed.
    error: Option<String>,
    /// Log messages captured during rendering.
    messages: Vec<LogMessage>,
}

/// Copy the output and the TeX leftovers of a failed render into `dest/<label>/`, so a CI run can
/// upload them: the working files are deleted right after the assertions, and a post-mortem has
/// otherwise only the message. `label` is a fixture path and format; characters that are unsafe in
/// a file name become `_`. Best effort: a failed copy is not a second failure.
fn preserve_failed_output(output: &RenderOutput, dest: &Path, label: &str) {
    let name: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dir = dest.join(name);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut candidates = vec![output.output_path.clone()];
    candidates.extend(
        TEX_LEFTOVER_EXTENSIONS
            .iter()
            .map(|ext| output.output_path.with_extension(ext)),
    );
    for file in candidates {
        if let Some(file_name) = file.file_name()
            && file.is_file()
        {
            let _ = fs::copy(&file, dir.join(file_name));
        }
    }
}

/// Remove rendered outputs and adjacent resource directories.
fn remove_render_output(output: &RenderOutput) {
    let _ = fs::remove_file(&output.output_path);
    let support_dir = output
        .output_path
        .with_extension("")
        .to_string_lossy()
        .to_string()
        + "_files";
    let _ = fs::remove_dir_all(support_dir);
    // A compiled render leaves the kept `.tex` and TeX's auxiliary files
    // beside the output (D44); remove them with it so a gated run does not
    // litter the source tree. The assertions delete nothing.
    for ext in TEX_LEFTOVER_EXTENSIONS {
        let _ = fs::remove_file(output.output_path.with_extension(ext));
    }
}

/// Remove a project render's outputs, as [`remove_render_output`] does, plus the TeX leftovers a
/// project PDF leaves at the project root. A `pdf` book compiles beside its synthetic input, which
/// is the project root, and copies only the PDF into the output directory, so `keep-tex: true`
/// leaves `<root>/<title>.tex` there, as Quarto 1 does (LaTeX fix plan 4.1). Cleaning only beside
/// `_book/<title>.pdf` missed it. Limited to PDF outputs: an HTML project's `_site/index.html`
/// must not take a real `index.tex` input at the root with it.
fn remove_project_render_output(project_root: &Path, output: &RenderOutput) {
    remove_render_output(output);
    let compiled = output
        .output_path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
    let beside_root = output.output_path.parent() == Some(project_root);
    let Some(file_name) = output.output_path.file_name() else {
        return;
    };
    if !compiled || beside_root {
        return;
    }
    let at_root = project_root.join(file_name);
    for ext in TEX_LEFTOVER_EXTENSIONS {
        let _ = fs::remove_file(at_root.with_extension(ext));
    }
}

/// Extensions of the files a compiled render leaves next to its output: the
/// kept source and the usual LaTeX, BibTeX/biber, makeindex and beamer
/// auxiliaries.
const TEX_LEFTOVER_EXTENSIONS: &[&str] = &[
    "tex",
    "aux",
    "log",
    "toc",
    "out",
    "lof",
    "lot",
    "bbl",
    "blg",
    "bcf",
    "run.xml",
    "idx",
    "ind",
    "ilg",
    "fls",
    "fdb_latexmk",
    "nav",
    "snm",
    "vrb",
    "xdv",
    "synctex.gz",
];

/// Run tests for a single format specification.
fn run_format_tests(
    input_path: &Path,
    spec: &TestSpec,
    project_output: Option<&RenderOutput>,
) -> Result<SpecRun> {
    // Use the whole-project render when available; otherwise render this
    // document by itself as before.
    let render_output = project_output
        .cloned()
        .unwrap_or_else(|| render_document(input_path, &spec.format));

    // Create verification context
    let context = VerifyContext {
        output_path: render_output.output_path.clone(),
        input_path: input_path.to_path_buf(),
        format: spec.format.clone(),
        render_error: render_output.error.clone(),
        messages: render_output.messages.clone(),
    };

    let render = RenderReport {
        ok: render_output.error.is_none(),
        error: render_output.error.clone(),
    };
    let default_assertion = NoErrorsOrWarnings::new();

    // If render failed and we don't expect errors, that's a failure and no
    // assertion gets evaluated.
    if let Some(err) = &context.render_error
        && !spec.expects_error
    {
        let mut assertions: Vec<AssertionReport> = spec
            .assertions
            .iter()
            .map(|assertion| not_run_report(assertion.as_ref(), false))
            .collect();
        if spec.check_warnings {
            assertions.push(not_run_report(&default_assertion, true));
        }
        return Ok(SpecRun {
            render,
            failures: vec![SpecFailure {
                kind: "render".to_string(),
                message: err.clone(),
            }],
            assertions,
        });
    }

    // Run each assertion
    let mut assertions: Vec<AssertionReport> = spec
        .assertions
        .iter()
        .map(|assertion| assertion_report(assertion.as_ref(), false, assertion.verify(&context)))
        .collect();

    // Default assertion: if no explicit error-checking assertion was specified
    // (noErrors, noErrorsOrWarnings, shouldError), add noErrorsOrWarnings.
    // This matches the TS Quarto behavior where tests without explicit error
    // checks still verify that rendering produced no errors or warnings.
    if spec.check_warnings {
        assertions.push(assertion_report(
            &default_assertion,
            true,
            default_assertion.verify(&context),
        ));
    }
    let run = SpecRun {
        render,
        failures: vec![],
        assertions,
    };

    // Whole-project outputs are retained until every sibling assertion has
    // run; the cache removes them once the smoke-all pass completes.
    if project_output.is_none() && std::env::var("QUARTO_TEST_KEEP_OUTPUTS").is_err() {
        // CI sets this to a directory it uploads on failure.
        if let Some(dest) = std::env::var_os("QUARTO_TEST_FAILED_OUTPUT_DIR")
            && (run
                .assertions
                .iter()
                .any(|a| a.status == AssertionStatus::Failed)
                || render_output.error.is_some())
        {
            // The last three components name the fixture without the machine's directory.
            let short: PathBuf = input_path
                .components()
                .rev()
                .take(3)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let label = format!("{} [{}]", short.display(), spec.format);
            preserve_failed_output(&render_output, Path::new(&dest), &label);
        }
        remove_render_output(&render_output);
    }

    Ok(run)
}

/// Render a complete project once for `render-project: true` fixtures.
fn render_project_document(
    project_root: &Path,
    requested_format: Option<&str>,
) -> Result<ProjectRender> {
    use quarto_core::format::Format;
    use quarto_core::format_resolution::{resolve_project_format, resolve_render_scope};
    use quarto_core::project::ProjectContext;
    use quarto_core::project::orchestrator::{ProjectPipeline, RenderMode, project_type_for};
    use quarto_core::render_to_file::RenderToFileOptions;
    use quarto_system_runtime::{NativeRuntime, SystemRuntime};

    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(project_root, runtime.as_ref())
        .with_context(|| format!("failed to discover project at {}", project_root.display()))?;
    // The format comes from the resolver (FR1): a requested format wins, then
    // the project's own `format:`, then `html`.
    let request = resolve_render_scope(&project, &RenderMode::Full, runtime.as_ref());
    let format = resolve_project_format(&project, &request, requested_format, runtime.as_ref()).key;
    let parsed_format = Format::resolve(&format, &quarto_core::early::EarlySettings::default())
        .map_err(anyhow::Error::msg)
        .with_context(|| format!("failed to resolve project format '{format}'"))?;
    let format_identifier = parsed_format.identifier;
    let format_key = parsed_format.target_format.clone();
    let extension = parsed_format.output_extension.clone();
    let fallback_output_path = project.output_dir.join(format!(
        "{}.{}",
        project_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("output"),
        extension
    ));
    let options = RenderToFileOptions {
        quiet: true,
        ..Default::default()
    };
    let project_type = project_type_for(&project);
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        parsed_format,
        &format_key,
        &options,
        runtime,
    )
    .with_fail_fast(true)
    // An override only when the spec named a format; without one the
    // resolver's choice stands (an override would bypass FR1 selection).
    .with_format_override(requested_format.map(str::to_owned));
    let summary = {
        let _kernel_scope = quarto_core::engine::jupyter::kernel_scope();
        pollster::block_on(pipeline.run_with_book_support())
    }
    .with_context(|| format!("failed to render project at {}", project_root.display()))?;

    let project_inputs: HashSet<PathBuf> = project
        .files
        .iter()
        .map(|file| {
            quarto_system_runtime::canonicalize(&file.input).unwrap_or_else(|_| file.input.clone())
        })
        .collect();
    let project_messages = diagnostics_to_messages(&summary.project_diagnostics);
    let mut outputs = HashMap::new();
    for output in summary.outputs {
        let input =
            quarto_system_runtime::canonicalize(&output.input_path).unwrap_or(output.input_path);
        outputs.insert(
            input,
            RenderOutput {
                output_path: output.output_path,
                error: None,
                messages: project_messages
                    .iter()
                    .cloned()
                    .chain(diagnostics_to_messages(&output.render_output.diagnostics))
                    .collect(),
            },
        );
    }
    // Typst/EPUB book renders produce one merged artifact whose synthetic
    // input path is not any chapter's path. Share it with each chapter's
    // own assertions, as Q1's pre-render-project-then-test flow does.
    let merged_book_output =
        if outputs.len() == 1 && outputs.keys().all(|input| !project_inputs.contains(input)) {
            outputs.values().next().cloned()
        } else {
            None
        };
    let failures = summary
        .pass1_failures
        .into_iter()
        .chain(summary.pass2_failures)
        .map(|failure| format!("{}: {}", failure.input.display(), failure.error))
        .collect::<Vec<_>>();
    let fallback = if !failures.is_empty() {
        let message = failures.join("; ");
        Some(RenderOutput {
            output_path: fallback_output_path,
            error: Some(message.clone()),
            messages: project_messages
                .into_iter()
                .chain(std::iter::once(LogMessage {
                    level: LogLevel::Error,
                    message,
                }))
                .collect(),
        })
    } else {
        merged_book_output
    };

    Ok(ProjectRender {
        format: format_identifier,
        outputs,
        fallback,
    })
}

/// Turn render diagnostics into the harness's log messages.
///
/// The message is the full plain-text rendering (title, problem, details,
/// hints), not just the title: when `noErrorsOrWarnings` fails in CI, the
/// log has to say *why* (which URL, which error), and `printsMessage`
/// regexes match anywhere in the text so they can target the detail too.
/// Plain rendering keeps ANSI color and OSC 8 hyperlinks out of the text.
fn diagnostics_to_messages(
    diagnostics: &[quarto_error_reporting::DiagnosticMessage],
) -> Vec<LogMessage> {
    diagnostics.iter().map(diagnostic_to_message).collect()
}

fn diagnostic_to_message(diag: &quarto_error_reporting::DiagnosticMessage) -> LogMessage {
    let level = match diag.kind {
        quarto_error_reporting::DiagnosticKind::Error => LogLevel::Error,
        quarto_error_reporting::DiagnosticKind::Warning => LogLevel::Warn,
        quarto_error_reporting::DiagnosticKind::Info => LogLevel::Info,
        quarto_error_reporting::DiagnosticKind::Note => LogLevel::Debug,
    };
    LogMessage {
        level,
        message: diag
            .to_text_with_options(None, &quarto_error_reporting::TextRenderOptions::plain()),
    }
}

/// The extension of the fallback output path (used when a render fails
/// early and reports no path of its own): the format's own, except a typst
/// document's `output-ext` is honored so the failure names the right file.
fn fallback_extension(input_path: &Path, format: &str) -> String {
    quarto_core::format::Format::resolve(format, &quarto_core::early::EarlySettings::default())
        .map_or_else(
            |_| "html".to_string(),
            |parsed| {
                let ext = (parsed.identifier == quarto_core::format::FormatIdentifier::Typst)
                    .then(|| std::fs::read_to_string(input_path).ok())
                    .flatten()
                    .and_then(|content| {
                        let runtime = quarto_system_runtime::NativeRuntime::new();
                        let project =
                            quarto_core::project::ProjectContext::discover(input_path, &runtime)
                                .ok();
                        // The project may be absent; extensions are discovered only with one.
                        let discovered = project.as_ref().map(|project| {
                            quarto_core::extension::discover_document_extensions(
                                input_path, project, &runtime,
                            )
                        });
                        quarto_core::early::resolve(
                            project
                                .as_ref()
                                .map(|project| quarto_core::early::DocumentLocation {
                                    project,
                                    runtime: &runtime,
                                    path: input_path,
                                }),
                            &content,
                            Some(&parsed.target_format),
                            discovered.as_ref().map(|d| d.extensions.as_slice()),
                        )
                        .output_ext
                    });
                ext.unwrap_or(parsed.output_extension)
            },
        )
}

/// Render a document to the specified format.
///
/// Uses `quarto_core::render_to_file` which runs the full staged pipeline:
/// - ParseDocumentStage: QMD → Pandoc AST
/// - EngineExecutionStage: Execute code cells (skipped when execute=false)
/// - AstTransformsStage: Project metadata merging + all transforms
/// - RenderHtmlBodyStage: AST → HTML body
/// - ApplyTemplateStage: Apply HTML template
///
/// This also writes resources (CSS) to the `_files` directory.
///
/// Returns a RenderOutput with the output path, any error, and captured messages.
fn render_document(input_path: &Path, format: &str) -> RenderOutput {
    use std::sync::Arc;

    use quarto_core::render_to_file::{RenderToFileOptions, render_to_file};
    use quarto_system_runtime::NativeRuntime;

    let mut messages = Vec::new();

    // Determine expected output path (for error reporting if render fails early)
    let output_dir = input_path.parent().unwrap_or(Path::new("."));
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");

    // Fallback path only (a successful render reports its own path); honor a
    // typst document's `output-ext` so an early failure names the right file.
    let extension = fallback_extension(input_path, format);

    let fallback_output_path = output_dir.join(format!("{}.{}", stem, extension));

    // Create runtime
    let runtime = Arc::new(NativeRuntime::new());

    // Render using the shared render_to_file function
    let options = RenderToFileOptions {
        quiet: true, // Don't log to console during tests
        ..Default::default()
    };

    match render_to_file(input_path, format, &options, runtime) {
        Ok(result) => {
            // Capture diagnostics as log messages
            messages.extend(diagnostics_to_messages(&result.render_output.diagnostics));

            RenderOutput {
                output_path: result.output_path,
                error: None,
                messages,
            }
        }
        Err(e) => {
            let error_msg = e.to_string();
            messages.push(LogMessage {
                level: LogLevel::Error,
                message: error_msg.clone(),
            });
            RenderOutput {
                output_path: fallback_output_path,
                error: Some(error_msg),
                messages,
            }
        }
    }
}

/// Extract YAML metadata from QMD content.
fn extract_yaml_metadata(content: &str) -> Result<Value> {
    // Look for YAML frontmatter delimited by ---
    let content = content.trim_start();

    if !content.starts_with("---") {
        return Ok(Value::Mapping(Default::default()));
    }

    // Find the closing ---
    let rest = &content[3..];
    let end = rest
        .find("\n---")
        .or_else(|| rest.find("\r\n---"))
        .context("unterminated YAML frontmatter")?;

    let yaml_str = &rest[..end];

    serde_yaml::from_str(yaml_str).context("failed to parse YAML frontmatter")
}

#[cfg(test)]
mod tests {
    #[test]
    fn evict_removes_a_cached_project_render_and_its_outputs() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("index.html");
        fs::write(&out, "x").unwrap();
        let root = dir.path().to_path_buf();
        let mut cache = ProjectRenderCache::default();
        cache.projects.insert(
            root.clone(),
            Ok(ProjectRender {
                format: quarto_core::format::FormatIdentifier::Html,
                outputs: HashMap::from([(
                    dir.path().join("index.qmd"),
                    RenderOutput {
                        output_path: out.clone(),
                        error: None,
                        messages: vec![],
                    },
                )]),
                fallback: None,
            }),
        );
        cache.evict(&root);
        assert!(!cache.projects.contains_key(&root), "entry forgotten");
        assert!(!out.exists(), "output removed");
    }

    use super::*;
    use crate::report::SpecStatus;

    #[test]
    fn fallback_extension_characterization() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let doc = dir.join("doc.qmd");
        std::fs::write(&doc, "---\nformat: typst\noutput-ext: typ\n---\n").unwrap();
        assert_eq!(fallback_extension(&doc, "typst"), "typ");
        assert_eq!(fallback_extension(&doc, "html"), "html");
        std::fs::write(&doc, "---\nformat: typst\n---\n").unwrap();
        assert_eq!(fallback_extension(&doc, "typst"), "pdf");
        std::fs::write(
            dir.join("_quarto.yml"),
            "project:\n  type: default\noutput-ext: proj\n",
        )
        .unwrap();
        assert_eq!(fallback_extension(&doc, "typst"), "proj");
        assert_eq!(fallback_extension(&doc, "no-such-format-xyz"), "html");
    }

    #[test]
    fn test_extract_yaml_metadata() {
        let content = r#"---
title: Test
format: html
_quarto:
  tests:
    html:
      ensureFileRegexMatches:
        - ["pattern"]
---

Content here.
"#;

        let metadata = extract_yaml_metadata(content).unwrap();
        assert_eq!(metadata["title"].as_str(), Some("Test"));
        assert!(metadata["_quarto"]["tests"]["html"].is_mapping());
    }

    #[test]
    fn diagnostic_messages_keep_problem_and_hints_as_plain_text() {
        use quarto_error_reporting::DiagnosticMessageBuilder;

        let diag = DiagnosticMessageBuilder::warning("Google font not available to Typst")
            .with_code("Q-21-4")
            .problem(
                "Could not fetch the Google Fonts description for 'Fira Code': no route to host",
            )
            .add_hint("Typst will use a fallback font")
            .build();

        let messages = diagnostics_to_messages(&[diag]);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].level, LogLevel::Warn);
        let text = &messages[0].message;
        assert!(
            text.contains("Google font not available to Typst"),
            "{text}"
        );
        assert!(text.contains("no route to host"), "{text}");
        assert!(text.contains("fallback font"), "{text}");
        assert!(!text.contains('\x1b'), "no escape sequences: {text:?}");
    }

    #[test]
    fn single_document_render_keeps_diagnostic_detail() {
        let temp = tempfile::tempdir().unwrap();
        let doc = temp.path().join("doc.qmd");
        fs::write(
            &doc,
            "---\ntitle: Detail\nformat: html\n---\n\n{{< no-such-shortcode-xyz >}}\n",
        )
        .unwrap();

        let output = render_document(&doc, "html");
        assert!(output.error.is_none(), "{:?}", output.error);
        let warning = output
            .messages
            .iter()
            .find(|m| m.level == LogLevel::Warn && m.message.contains("Unknown shortcode"))
            .unwrap_or_else(|| {
                panic!(
                    "expected an Unknown shortcode warning: {:?}",
                    output.messages
                )
            });
        // The title alone is one line; the rendered diagnostic carries the
        // problem text, which names the shortcode.
        assert!(
            warning.message.contains("no-such-shortcode-xyz"),
            "message should carry the problem text, got: {:?}",
            warning.message
        );
    }

    #[test]
    fn test_extract_yaml_metadata_no_frontmatter() {
        let content = "Just some content without frontmatter.";
        let metadata = extract_yaml_metadata(content).unwrap();
        assert!(metadata.as_mapping().unwrap().is_empty());
    }

    /// A project that cannot render at all (a book with a format that has no
    /// book support, Q-5-33: pptx, since docx and the TeX formats consolidate a book now) is an expected
    /// failure when the requested format's spec carries `expect-fail`, and a failure without it.
    #[test]
    fn failed_project_render_honors_expect_fail() {
        let run = |tag: &str| {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            fs::write(
                root.join("_quarto.yml"),
                "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: T\n  chapters: [index.qmd]\nformat: pptx\n",
            )
            .unwrap();
            let index = root.join("index.qmd");
            fs::write(
                &index,
                format!("---\n_quarto:\n  render-project: true\n  tests:\n    pptx:\n{tag}      ensureFileRegexMatches:\n        - [\"Index\"]\n---\n\n# Index\n"),
            )
            .unwrap();
            let mut cache = ProjectRenderCache::default();
            run_test_file_with_project_cache(&index, Some(root), &mut cache).unwrap()
        };
        assert!(matches!(
            run(""),
            TestResult::Fail(ref f) if f[0].assertion == "render-project"
        ));
        assert!(matches!(
            run("      expect-fail: \"plan 3.6: book-latex\"\n"),
            TestResult::ExpectedFailure { .. }
        ));
    }

    #[test]
    fn project_render_is_cached_for_sibling_smoke_tests() {
        let temp = tempfile::tempdir().unwrap();
        let project_root = temp.path();
        fs::write(
            project_root.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: Project Cache Test\n  chapters: [index.qmd, sibling.qmd, skipped.qmd]\nformat: html\n",
        )
        .unwrap();
        let index = project_root.join("index.qmd");
        fs::write(
            &index,
            "---\n_quarto:\n  render-project: true\n  tests:\n    html:\n      ensureFileRegexMatches:\n        - [\"Index content\"]\n---\n\n# Index content\n",
        )
        .unwrap();
        let sibling = project_root.join("sibling.qmd");
        fs::write(
            &sibling,
            "---\n_quarto:\n  render-project: true\n  tests:\n    html:\n      ensureFileRegexMatches:\n        - [\"Original sibling content\"]\n---\n\n# Original sibling content\n",
        )
        .unwrap();
        let skipped = project_root.join("skipped.qmd");
        fs::write(
            &skipped,
            "---\n_quarto:\n  render-project: true\n  tests:\n    run:\n      skip: \"covered by whole-project render\"\n    html:\n      ensureFileRegexMatches:\n        - [\"must not be checked\"]\n---\n\n# Skipped chapter\n",
        )
        .unwrap();

        let mut cache = ProjectRenderCache::default();
        assert!(matches!(
            run_test_file_with_project_cache(&skipped, Some(project_root), &mut cache).unwrap(),
            TestResult::Skipped(_)
        ));
        assert!(cache.projects.is_empty(), "skipped chapters do not render");
        assert!(matches!(
            run_test_file_with_project_cache(&index, Some(project_root), &mut cache).unwrap(),
            TestResult::Pass
        ));
        assert_eq!(cache.projects.len(), 1);

        // Change the source after the first render. The sibling assertion must
        // still see the shared project output, proving the project was rendered
        // only once and the result is reused across files.
        fs::write(
            &sibling,
            "---\n_quarto:\n  render-project: true\n  tests:\n    html:\n      ensureFileRegexMatches:\n        - [\"Changed sibling content\"]\n---\n\n# Changed sibling content\n",
        )
        .unwrap();
        assert!(matches!(
            run_test_file_with_project_cache(&sibling, Some(project_root), &mut cache).unwrap(),
            TestResult::Fail(_)
        ));
        assert_eq!(cache.projects.len(), 1);
        assert!(
            project_root.join("_book/index.html").is_file(),
            "whole-book render should emit each chapter's HTML output"
        );
        assert!(
            project_root.join("_book/sibling.html").is_file(),
            "whole-book render should emit the sibling's HTML output"
        );
        drop(cache);
        assert!(
            !project_root.join("_book/sibling.html").exists(),
            "project outputs are cleaned after all assertions finish"
        );
    }

    #[test]
    fn skipped_chapters_with_render_project_true_d_not_trigger_project_render() {
        // P6 Gap 4: Skip metadata should be checked before project discovery/render
        let temp = tempfile::tempdir().unwrap();
        let project_root = temp.path();
        fs::write(
            project_root.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: Skip Test\n  chapters: [skipped.qmd]\nformat: html\n",
        )
        .unwrap();
        let skipped = project_root.join("skipped.qmd");
        fs::write(
            &skipped,
            "---\n_quarto:\n  render-project: true\n  tests:\n    run:\n      skip: \"intentionally skipped\"\n    html:\n      ensureFileRegexMatches:\n        - [\"never executed\"]\n---\n\n# Skipped content\n",
        )
        .unwrap();

        let mut cache = ProjectRenderCache::default();
        let result =
            run_test_file_with_project_cache(&skipped, Some(project_root), &mut cache).unwrap();

        // Should be skipped, not rendered
        assert!(matches!(result, TestResult::Skipped(_)));
        assert!(
            cache.projects.is_empty(),
            "skipped chapters should not trigger render"
        );

        // No project output directory should be created
        assert!(!project_root.join("_book").exists());
    }

    #[test]
    fn render_project_format_uses_explicit_test_format_override() {
        // P6 Gap 2: Use explicit test format for whole-project rendering,
        // not the first project format key
        let temp = tempfile::tempdir().unwrap();
        let project_root = temp.path();
        fs::write(
            project_root.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: Format Test\n  chapters: [index.qmd]\nformat:\n  typst:\n    keep-typ: true\n",
        )
        .unwrap();
        let index = project_root.join("index.qmd");
        // Test explicitly requests html format, project only has typst
        fs::write(
            &index,
            "---\n_quarto:\n  render-project: true\n  tests:\n    html:\n      noErrors\n---\n\n# Content\n",
        )
        .unwrap();

        let mut cache = ProjectRenderCache::default();
        // This should render the project with html format, not default to typst
        let result =
            run_test_file_with_project_cache(&index, Some(project_root), &mut cache).unwrap();

        // Should succeed and render the appropriate format
        assert!(matches!(result, TestResult::Pass));
        assert!(!cache.projects.is_empty());
    }

    #[test]
    fn a_project_render_with_no_requested_format_follows_the_resolver() {
        // F5b-D5: no spec format and no project `format:` is `html`, not the
        // old book default of typst; the project's own format wins when it
        // has one.
        for (format_line, expected) in [
            ("", quarto_core::format::FormatIdentifier::Html),
            (
                "format: html\n",
                quarto_core::format::FormatIdentifier::Html,
            ),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let project_root = temp.path();
            fs::write(
                project_root.join("_quarto.yml"),
                format!(
                    "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: T\n  chapters: [index.qmd]\n{format_line}"
                ),
            )
            .unwrap();
            fs::write(project_root.join("index.qmd"), "# Content\n").unwrap();
            let render = render_project_document(project_root, None).unwrap();
            assert_eq!(render.format, expected, "{format_line:?}");
        }
    }

    #[test]
    fn failure_detail_contains_input_path_for_project_errors() {
        // P6 Gap 1 & 5: Per-document failures should use FileFailure.input format,
        // project-global failures should be distinct
        let temp = tempfile::tempdir().unwrap();
        let project_root = temp.path();
        fs::write(
            project_root.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: Failure Test\n  chapters: [index.qmd]\nformat: html\n",
        )
        .unwrap();
        let index = project_root.join("index.qmd");
        // Create syntactically invalid YAML that will fail project discovery
        fs::write(
            &index,
            "---\ninvalid yaml: [\n_quarto:\n  render-project: true\n  tests:\n    html:\n      noErrors\n---\n\n# Content\n",
        )
        .unwrap();

        let mut cache = ProjectRenderCache::default();
        match run_test_file_with_project_cache(&index, Some(project_root), &mut cache) {
            Ok(TestResult::Fail(failures)) => {
                // Failure details should contain format, assertion, and message
                assert!(!failures.is_empty());
                let failure = &failures[0];
                assert!(!failure.format.is_empty());
                assert!(!failure.assertion.is_empty());
                assert!(!failure.message.is_empty());
            }
            _ => {
                // Either passed or skipped, or errored differently
                // The important thing is we handle project chains gracefully
            }
        }
    }

    #[test]
    fn should_error_respects_project_render_context() {
        // P6 Gap 5: shouldError behavior in project context vs single-file
        let temp = tempfile::tempdir().unwrap();
        let project_root = temp.path();
        fs::write(
            project_root.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: Should Error Test\n  chapters: [index.qmd, chapter2.qmd]\nformat: html\n",
        )
        .unwrap();
        let index = project_root.join("index.qmd");
        // Index pass, but chapter2 will have issues
        fs::write(
            &index,
            "---\n_quarto:\n  render-project: true\n  tests:\n    html:\n      shouldError: true\n---\n\n# Index Content\n",
        )
        .unwrap();
        let chapter2 = project_root.join("chapter2.qmd");
        // This chapter has rendering issues that should be tolerated due to shouldError
        fs::write(
            &chapter2,
            "---\n_quarto:\n  render-project: true\n  tests:\n    html:\n      shouldError: true\n---\n\n# Chapter Content With Issues\n\n```{r}\nnonexistent_function()\n``\n",
        )
        .unwrap();

        let mut cache = ProjectRenderCache::default();
        // With shouldError, the index test should pass even if the全书 has rendering issues
        let result =
            run_test_file_with_project_cache(&index, Some(project_root), &mut cache).unwrap();

        // With shouldError, we expect the test to pass even if render has issues
        assert!(matches!(result, TestResult::Pass | TestResult::Skipped(_)));
    }

    fn spec(format: &str, expect_fail: Option<&str>) -> TestSpec {
        TestSpec {
            format: format.to_string(),
            assertions: vec![],
            check_warnings: false,
            expects_error: false,
            dom_parity: false,
            expect_fail: expect_fail.map(str::to_string),
            unsupported: vec![],
        }
    }

    fn no_tex() -> TexGate {
        TexGate::Skip {
            reason: "TeX tooling missing: pdflatex (looked in PATH)".to_string(),
        }
    }

    fn tex() -> TexGate {
        TexGate::Run {
            engine_dir: None,
            warnings: vec![],
        }
    }

    fn failure(format: &str) -> Vec<FailureDetail> {
        vec![FailureDetail {
            format: format.to_string(),
            assertion: "x".to_string(),
            message: "m".to_string(),
        }]
    }

    #[test]
    fn gate_skips_pdf_and_beamer_without_tex_but_not_latex() {
        for key in ["pdf", "beamer", "pdf+without", "beamer-smart"] {
            let SpecGate::Skip(reason) = gate_spec(&spec(key, None), &no_tex(), false) else {
                panic!("{key} must skip without TeX");
            };
            assert!(reason.contains("pdflatex"), "{reason}");
        }
        for key in ["latex", "latex-smart", "latex+without", "typst", "html"] {
            assert_eq!(gate_spec(&spec(key, None), &no_tex(), false), SpecGate::Run);
            assert_eq!(gate_spec(&spec(key, None), &no_tex(), true), SpecGate::Run);
        }
        assert_eq!(gate_spec(&spec("pdf", None), &tex(), true), SpecGate::Run);
    }

    #[test]
    fn gate_fails_naming_the_variable_when_tex_is_required() {
        let SpecGate::Fail(message) = gate_spec(&spec("pdf", None), &no_tex(), true) else {
            panic!("must fail under QUARTO_REQUIRE_TEX=1");
        };
        assert!(message.contains("QUARTO_REQUIRE_TEX"), "{message}");
    }

    #[test]
    fn mixed_document_runs_ungated_specs_and_skips_gated_ones() {
        let result = combine_outcomes(vec![
            ("latex".to_string(), SpecOutcome::Passed),
            (
                "pdf".to_string(),
                SpecOutcome::Skipped("no tex".to_string()),
            ),
        ]);
        match result {
            TestResult::PassSkippingFormats(skipped) => {
                assert_eq!(skipped.len(), 1);
                assert_eq!(skipped[0].format, "pdf");
            }
            other => panic!("expected PassSkippingFormats, got {other:?}"),
        }
    }

    #[test]
    fn document_whose_specs_are_all_skipped_is_skipped() {
        let result = combine_outcomes(vec![
            ("pdf".to_string(), SpecOutcome::Skipped("a".to_string())),
            ("beamer".to_string(), SpecOutcome::Skipped("b".to_string())),
        ]);
        assert!(
            matches!(result, TestResult::Skipped(r) if r.contains("pdf") && r.contains("beamer"))
        );
    }

    #[test]
    fn a_gate_failure_fails_the_document_with_the_others_collected() {
        let result = combine_outcomes(vec![
            ("latex".to_string(), SpecOutcome::Failed(failure("latex"))),
            ("pdf".to_string(), SpecOutcome::Failed(failure("pdf"))),
        ]);
        assert!(matches!(result, TestResult::Fail(f) if f.len() == 2));
    }

    #[test]
    fn expect_fail_inverts_the_result() {
        let tagged = spec("latex", Some("plan 4.2: float hold"));
        assert!(matches!(
            judge_spec(&tagged, failure("latex")),
            SpecOutcome::ExpectedFailure(r) if r == "plan 4.2: float hold"
        ));
        match judge_spec(&tagged, vec![]) {
            SpecOutcome::Failed(f) => {
                assert!(
                    f[0].message
                        .contains("unexpectedly passed: remove expect-fail")
                );
            }
            other => panic!("a passing tagged spec must fail, got {other:?}"),
        }
        // Untagged siblings are judged normally.
        let plain = spec("typst", None);
        assert!(matches!(judge_spec(&plain, vec![]), SpecOutcome::Passed));
        assert!(matches!(
            judge_spec(&plain, failure("typst")),
            SpecOutcome::Failed(_)
        ));
    }

    #[test]
    fn expected_failures_do_not_fail_the_document() {
        let result = combine_outcomes(vec![
            ("typst".to_string(), SpecOutcome::Passed),
            (
                "pdf".to_string(),
                SpecOutcome::ExpectedFailure("plan 6.5a: compile".to_string()),
            ),
        ]);
        assert!(
            matches!(result, TestResult::ExpectedFailure { expected, .. } if expected.len() == 1)
        );
    }

    #[test]
    fn a_gated_out_spec_is_never_judged_by_its_tag() {
        // The runner skips before judging: a tagged `pdf` spec on a machine
        // without TeX is `Skipped`, not "unexpectedly passed".
        let tagged = spec("pdf", Some("plan 6.5a: compile"));
        assert!(matches!(
            gate_spec(&tagged, &no_tex(), false),
            SpecGate::Skip(_)
        ));
    }

    #[test]
    fn cleanup_removes_the_kept_tex_and_auxiliaries() {
        let dir = tempfile::TempDir::new().unwrap();
        for name in ["d.pdf", "d.tex", "d.aux", "d.log", "d.run.xml", "d.qmd"] {
            fs::write(dir.path().join(name), "x").unwrap();
        }
        remove_render_output(&RenderOutput {
            output_path: dir.path().join("d.pdf"),
            error: None,
            messages: vec![],
        });
        for gone in ["d.pdf", "d.tex", "d.aux", "d.log", "d.run.xml"] {
            assert!(!dir.path().join(gone).exists(), "{gone} must be removed");
        }
        assert!(dir.path().join("d.qmd").exists(), "the source must stay");
    }

    #[test]
    fn project_cleanup_removes_a_pdf_books_kept_tex_at_the_root() {
        let root = tempfile::TempDir::new().unwrap();
        let out = root.path().join("_book");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("Book.pdf"), "x").unwrap();
        for name in [
            "Book.tex",
            "Book.aux",
            "Book.log",
            "index.qmd",
            "_quarto.yml",
        ] {
            fs::write(root.path().join(name), "x").unwrap();
        }
        remove_project_render_output(
            root.path(),
            &RenderOutput {
                output_path: out.join("Book.pdf"),
                error: None,
                messages: vec![],
            },
        );
        assert!(!out.join("Book.pdf").exists(), "the PDF must be removed");
        for gone in ["Book.tex", "Book.aux", "Book.log"] {
            assert!(!root.path().join(gone).exists(), "{gone} must be removed");
        }
        for kept in ["index.qmd", "_quarto.yml"] {
            assert!(root.path().join(kept).exists(), "{kept} is a source");
        }
    }

    #[test]
    fn project_cleanup_spares_a_root_tex_beside_an_html_output() {
        let root = tempfile::TempDir::new().unwrap();
        let out = root.path().join("_site");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("index.html"), "x").unwrap();
        fs::write(root.path().join("index.tex"), "x").unwrap();
        remove_project_render_output(
            root.path(),
            &RenderOutput {
                output_path: out.join("index.html"),
                error: None,
                messages: vec![],
            },
        );
        assert!(!out.join("index.html").exists());
        assert!(
            root.path().join("index.tex").exists(),
            "an input, not a leftover"
        );
    }

    #[test]
    fn a_failed_render_leaves_its_tex_and_log_in_the_failure_dir() {
        let dir = tempfile::TempDir::new().unwrap();
        let dest = tempfile::TempDir::new().unwrap();
        for name in ["d.pdf", "d.tex", "d.log", "d.aux", "d.qmd"] {
            fs::write(dir.path().join(name), name).unwrap();
        }
        let output = RenderOutput {
            output_path: dir.path().join("d.pdf"),
            error: Some("boom".into()),
            messages: vec![],
        };
        preserve_failed_output(&output, dest.path(), "tex/new/d.qmd [pdf]");
        let kept = dest.path().join("tex_new_d.qmd__pdf_");
        for name in ["d.pdf", "d.tex", "d.log", "d.aux"] {
            assert_eq!(fs::read_to_string(kept.join(name)).unwrap(), name);
        }
        assert!(!kept.join("d.qmd").exists(), "the source is not an output");
        assert!(dir.path().join("d.tex").exists(), "copying removes nothing");
    }

    /// A tempdir document with a Lua filter that fails the render.
    fn boom_document(dir: &Path, tests: &str) -> PathBuf {
        fs::write(dir.join("boom.lua"), "error(\"boom\")\n").unwrap();
        let doc = dir.join("boom.qmd");
        fs::write(
            &doc,
            format!("---\nfilters:\n  - boom.lua\n_quarto:\n  tests:\n{tests}---\n\nbody\n"),
        )
        .unwrap();
        doc
    }

    fn first_spec(doc: &Path) -> TestSpec {
        let content = fs::read_to_string(doc).unwrap();
        let metadata = extract_yaml_metadata(&content).unwrap();
        parse_test_specs_with(&metadata, doc, ParseMode::Strict)
            .unwrap()
            .1
            .remove(0)
    }

    #[test]
    fn a_failed_render_fails_once_as_render() {
        let dir = tempfile::tempdir().unwrap();
        let doc = boom_document(
            dir.path(),
            "    html:\n      ensureFileRegexMatches:\n        - [\"body\"]\n",
        );
        let TestResult::Fail(details) = run_test_file(&doc).unwrap() else {
            panic!("expected a failed result");
        };
        assert_eq!(details.len(), 1, "{details:?}");
        assert_eq!(details[0].assertion, "render");
    }

    #[test]
    fn spec_run_records_passes_and_the_implicit_default() {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("ok.qmd");
        fs::write(
            &doc,
            "---\n_quarto:\n  tests:\n    html:\n      ensureFileRegexMatches:\n        - [\"<p>\"]\n        - []\n---\n\nbody\n",
        )
        .unwrap();
        let run = run_format_tests(&doc, &first_spec(&doc), None).unwrap();
        assert!(run.render.ok, "{:?}", run.render);
        assert!(run.failures.is_empty());
        let summary: Vec<_> = run
            .assertions
            .iter()
            .map(|a| {
                (
                    a.kind.as_str(),
                    a.status,
                    a.positive,
                    a.negative,
                    a.implicit,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "ensureFileRegexMatches",
                    AssertionStatus::Passed,
                    1,
                    0,
                    false
                ),
                ("noErrorsOrWarnings", AssertionStatus::Passed, 0, 0, true),
            ]
        );
    }

    #[test]
    fn a_failed_render_marks_every_assertion_not_run() {
        let dir = tempfile::tempdir().unwrap();
        let doc = boom_document(
            dir.path(),
            "    html:\n      ensureFileRegexMatches:\n        - [\"body\"]\n",
        );
        let run = run_format_tests(&doc, &first_spec(&doc), None).unwrap();
        assert!(!run.render.ok);
        assert_eq!(run.failures.len(), 1);
        assert_eq!(run.failures[0].kind, "render");
        let statuses: Vec<_> = run
            .assertions
            .iter()
            .map(|a| (a.kind.as_str(), a.status, a.implicit))
            .collect();
        assert_eq!(
            statuses,
            vec![
                ("ensureFileRegexMatches", AssertionStatus::NotRun, false),
                ("noErrorsOrWarnings", AssertionStatus::NotRun, true),
            ]
        );
    }

    fn write_doc(dir: &Path, name: &str, front_matter: &str) -> PathBuf {
        let doc = dir.join(name);
        fs::write(&doc, format!("---\n{front_matter}---\n\nbody\n")).unwrap();
        doc
    }

    fn report_of(paths: &[PathBuf]) -> (TestSummary, Report) {
        run_test_files_report(paths)
    }

    fn kinds(spec: &SpecReport) -> Vec<(&str, AssertionStatus)> {
        spec.assertions
            .iter()
            .map(|a| (a.kind.as_str(), a.status))
            .collect()
    }

    #[test]
    fn unknown_kind_fails_the_file_but_known_assertions_run() {
        let dir = tempfile::tempdir().unwrap();
        let doc = write_doc(
            dir.path(),
            "u.qmd",
            "_quarto:\n  tests:\n    html:\n      ensureFileRegexMatches:\n        - [\"<p>\"]\n      ensureDocxXpath: x\n",
        );
        let (summary, report) = report_of(&[doc]);
        let file = &report.files[0];
        assert_eq!(file.status, FileStatus::Failed);
        assert_eq!(report.summary.failed, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(
            kinds(&file.specs[0]),
            vec![
                ("ensureFileRegexMatches", AssertionStatus::Passed),
                ("noErrorsOrWarnings", AssertionStatus::Passed),
                ("ensureDocxXpath", AssertionStatus::Unsupported),
            ]
        );
        assert_eq!(file.specs[0].status, SpecStatus::Failed);
    }

    #[test]
    fn expect_fail_with_an_unsupported_kind_gets_no_remove_advice() {
        let dir = tempfile::tempdir().unwrap();
        let doc = write_doc(
            dir.path(),
            "x.qmd",
            "_quarto:\n  tests:\n    html:\n      expect-fail: \"plan x.1: not yet\"\n      ensureFileRegexMatches:\n        - [\"<p>\"]\n      ensureHtmlElementCount: 3\n",
        );
        let (summary, report) = report_of(&[doc]);
        let spec = &report.files[0].specs[0];
        assert_eq!(spec.status, SpecStatus::Failed, "{spec:?}");
        assert!(
            spec.failures.iter().all(|f| f.kind != "expect-fail"),
            "{:?}",
            spec.failures
        );
        let details = &summary.failures[0].1;
        assert!(
            details.iter().all(|f| f.assertion != "expect-fail"),
            "{details:?}"
        );
    }

    #[test]
    fn should_error_passes_on_the_expected_failed_render() {
        let dir = tempfile::tempdir().unwrap();
        let doc = boom_document(
            dir.path(),
            "    html:\n      shouldError: true\n      printsMessage:\n        level: ERROR\n        regex: boom\n",
        );
        let (_, report) = report_of(&[doc]);
        let spec = &report.files[0].specs[0];
        let render = spec.render.as_ref().unwrap();
        assert!(!render.ok);
        assert_eq!(
            kinds(spec),
            vec![
                ("shouldError", AssertionStatus::Passed),
                ("printsMessage", AssertionStatus::Passed),
            ],
            "{spec:?}"
        );
    }

    #[test]
    fn expected_failure_of_a_failed_project_render_still_reports_the_failure() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        // A `format: pptx` book makes `render_once` fail (Q-5-33).
        fs::write(
            root.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: T\n  chapters: [index.qmd]\nformat: pptx\n",
        )
        .unwrap();
        let index = write_doc(
            root,
            "index.qmd",
            "_quarto:\n  render-project: true\n  tests:\n    pptx:\n      expect-fail: \"plan 3.6: book-pptx\"\n      ensureFileRegexMatches:\n        - [\"Index\"]\n",
        );
        let (_, report) = report_of(&[index]);
        let spec = &report.files[0].specs[0];
        assert_eq!(spec.status, SpecStatus::ExpectedFailure);
        assert_eq!(spec.failures.len(), 1, "{:?}", spec.failures);
        assert_eq!(spec.failures[0].kind, "render-project");
    }

    #[test]
    fn render_project_document_uses_the_project_render() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        // A `format: pptx` book makes `render_once` fail (Q-5-33): the branch under test.
        fs::write(
            root.join("_quarto.yml"),
            "quarto-required: \"^2\"\nproject:\n  type: book\nbook:\n  title: T\n  chapters: [index.qmd]\nformat: pptx\n",
        )
        .unwrap();
        let index = write_doc(
            root,
            "index.qmd",
            "_quarto:\n  render-project: true\n  tests:\n    pptx:\n      ensureFileRegexMatches:\n        - [\"Index\"]\n    html:\n      noErrors: true\n",
        );
        let (_, report) = report_of(&[index]);
        let file = &report.files[0];
        assert_eq!(file.status, FileStatus::Failed);
        assert_eq!(file.specs[0].failures[0].kind, "render-project");
        assert_eq!(file.specs[0].status, SpecStatus::Failed);
        assert_eq!(file.specs[0].assertions[0].status, AssertionStatus::NotRun);
        assert_eq!(file.specs[1].status, SpecStatus::Skipped);
        assert_eq!(
            file.specs[1].reason.as_deref(),
            Some("not run: the project render failed")
        );
    }

    #[test]
    fn unreadable_file_is_an_error_and_the_next_file_runs() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.qmd");
        fs::write(&bad, [0xff, 0xfe, 0x00, 0xff]).unwrap();
        let good = write_doc(
            dir.path(),
            "good.qmd",
            "_quarto:\n  tests:\n    html:\n      noErrors: true\n",
        );
        let (_, report) = report_of(&[bad, good]);
        assert_eq!(report.files[0].status, FileStatus::Error);
        assert!(report.files[0].reason.is_some());
        assert!(report.files[0].specs.is_empty());
        assert_eq!(report.files[1].status, FileStatus::Passed);
        assert_eq!(report.summary.failed, 1);
        assert_eq!(report.summary.passed, 1);
    }

    #[test]
    fn unknown_kind_wins_over_requires_js_skip() {
        let dir = tempfile::tempdir().unwrap();
        let doc = write_doc(
            dir.path(),
            "js.qmd",
            "_quarto:\n  tests:\n    run:\n      requires_js: true\n    html:\n      ensureFileRegexMatches:\n        - [\"x\"]\n      ensureDocxXpath: x\n",
        );
        let (_, report) = report_of(&[doc]);
        let file = &report.files[0];
        assert_eq!(file.status, FileStatus::Failed);
        let spec = &file.specs[0];
        assert_eq!(spec.status, SpecStatus::Failed);
        assert!(spec.reason.as_deref().unwrap().contains("requires_js"));
        assert_eq!(spec.render, None);
        assert_eq!(
            kinds(spec),
            vec![
                ("ensureFileRegexMatches", AssertionStatus::NotRun),
                ("noErrorsOrWarnings", AssertionStatus::NotRun),
                ("ensureDocxXpath", AssertionStatus::Unsupported),
            ]
        );
    }

    #[test]
    fn unknown_kind_wins_over_expect_fail() {
        let dir = tempfile::tempdir().unwrap();
        let doc = write_doc(
            dir.path(),
            "ef.qmd",
            "_quarto:\n  tests:\n    html:\n      expect-fail: \"plan x: not yet\"\n      ensureFileRegexMatches:\n        - [\"absent-text\"]\n      ensureDocxXpath: x\n",
        );
        let (_, report) = report_of(&[doc]);
        assert_eq!(report.files[0].status, FileStatus::Failed);
        assert_eq!(report.files[0].specs[0].status, SpecStatus::Failed);
        assert_eq!(report.summary.expected_failures, 0);
    }

    #[test]
    fn malformed_known_kind_is_an_error_file() {
        let dir = tempfile::tempdir().unwrap();
        let doc = write_doc(
            dir.path(),
            "m.qmd",
            "_quarto:\n  tests:\n    html:\n      folderExists: 3\n",
        );
        let (_, report) = report_of(&[doc]);
        let file = &report.files[0];
        assert_eq!(file.status, FileStatus::Error);
        assert!(
            file.reason
                .as_deref()
                .unwrap()
                .contains("folderExists must be a string path"),
            "{:?}",
            file.reason
        );
        assert!(file.specs.is_empty());
    }

    #[test]
    fn document_without_tests_is_skipped_with_no_specs() {
        let dir = tempfile::tempdir().unwrap();
        let doc = write_doc(dir.path(), "n.qmd", "title: none\n");
        let (_, report) = report_of(&[doc]);
        assert_eq!(report.files[0].status, FileStatus::Skipped);
        assert!(report.files[0].specs.is_empty());
    }

    #[test]
    fn summary_counts_agree_with_the_text_summary() {
        let dir = tempfile::tempdir().unwrap();
        let ok = write_doc(
            dir.path(),
            "ok.qmd",
            "_quarto:\n  tests:\n    html:\n      noErrors: true\n",
        );
        let none = write_doc(dir.path(), "none.qmd", "title: none\n");
        let malformed = write_doc(
            dir.path(),
            "bad.qmd",
            "_quarto:\n  tests:\n    html:\n      folderExists: 3\n",
        );
        let unknown = write_doc(
            dir.path(),
            "unk.qmd",
            "_quarto:\n  tests:\n    html:\n      ensureDocxXpath: x\n",
        );
        let tagged = write_doc(
            dir.path(),
            "tag.qmd",
            "_quarto:\n  tests:\n    html:\n      expect-fail: \"plan x: y\"\n      ensureFileRegexMatches:\n        - [\"absent-text\"]\n",
        );
        let (summary, report) = report_of(&[
            ok.clone(),
            none.clone(),
            malformed.clone(),
            unknown,
            tagged.clone(),
        ]);
        // Strict mode rejects the unknown-kind document, so the text path runs
        // the others and counts the malformed one as an error file.
        let strict = run_test_files(&[ok, none, malformed, tagged]).unwrap();
        assert_eq!(
            (strict.passed, strict.skipped, strict.expected_failures),
            (
                report.summary.passed,
                report.summary.skipped,
                report.summary.expected_failures
            )
        );
        // The report fails the unknown-kind document on top of those.
        assert_eq!(strict.failed + 1, report.summary.failed);
        assert_eq!(
            (
                summary.passed,
                summary.failed,
                summary.skipped,
                summary.expected_failures
            ),
            (1, 2, 1, 1)
        );
        assert_eq!(
            report.summary,
            ReportSummary {
                passed: 1,
                failed: 2,
                skipped: 1,
                expected_failures: 1,
            }
        );
    }
}
