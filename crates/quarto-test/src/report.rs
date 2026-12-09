/*
 * quarto-test/src/report.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Per-assertion test report types.
 */

//! The structured result of running a document's tests: what each spec
//! rendered and what each assertion decided.

use serde::Serialize;

use crate::assertions::{Assertion, NoErrorsOrWarnings};
use crate::runner::{FailureDetail, SpecOutcome};
use crate::spec::TestSpec;

/// What happened to one assertion of a spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AssertionStatus {
    Passed,
    Failed,
    /// The spec never got to evaluate it (the render failed).
    NotRun,
    /// The assertion kind is not implemented in q2.
    Unsupported,
}

/// The result of one assertion of a spec.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssertionReport {
    pub kind: String,
    pub status: AssertionStatus,
    /// Checks the assertion makes that require something to be present.
    pub positive: usize,
    /// Checks the assertion makes that require something to be absent.
    pub negative: usize,
    /// The default `noErrorsOrWarnings` the runner adds to a spec with no
    /// error assertion.
    pub implicit: bool,
    pub message: Option<String>,
}

/// A failure the runner records outside assertion evaluation: `render`,
/// `render-project`, `tex-gate` or `expect-fail`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpecFailure {
    pub kind: String,
    pub message: String,
}

/// Whether a spec's render succeeded.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RenderReport {
    pub ok: bool,
    pub error: Option<String>,
}

/// Everything one spec produced when it rendered and its assertions ran.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpecRun {
    pub render: RenderReport,
    pub failures: Vec<SpecFailure>,
    pub assertions: Vec<AssertionReport>,
}

impl SpecRun {
    /// The failure lines of the text output: the spec-level failures, then
    /// the failed assertions, in evaluation order.
    pub fn failure_details(&self, format: &str) -> Vec<FailureDetail> {
        let spec_level = self
            .failures
            .iter()
            .map(|f| (f.kind.as_str(), f.message.as_str()));
        let assertion_level = self
            .assertions
            .iter()
            .filter(|a| a.status == AssertionStatus::Failed)
            .map(|a| (a.kind.as_str(), a.message.as_deref().unwrap_or_default()));
        spec_level
            .chain(assertion_level)
            .map(|(kind, message)| FailureDetail {
                format: format.to_string(),
                assertion: kind.to_string(),
                message: message.to_string(),
            })
            .collect()
    }
}

/// The result of one assertion that ran.
pub(crate) fn assertion_report(
    assertion: &dyn Assertion,
    implicit: bool,
    result: anyhow::Result<()>,
) -> AssertionReport {
    let polarity = assertion.polarity();
    let (status, message) = match result {
        Ok(()) => (AssertionStatus::Passed, None),
        Err(e) => (AssertionStatus::Failed, Some(e.to_string())),
    };
    AssertionReport {
        kind: assertion.name().to_string(),
        status,
        positive: polarity.positive,
        negative: polarity.negative,
        implicit,
        message,
    }
}

/// An assertion the spec never got to evaluate.
pub(crate) fn not_run_report(assertion: &dyn Assertion, implicit: bool) -> AssertionReport {
    let polarity = assertion.polarity();
    AssertionReport {
        kind: assertion.name().to_string(),
        status: AssertionStatus::NotRun,
        positive: polarity.positive,
        negative: polarity.negative,
        implicit,
        message: None,
    }
}

/// How a file's tests came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileStatus {
    Passed,
    Failed,
    Skipped,
    ExpectedFailure,
    /// The file could not be set up for testing.
    Error,
}

/// How one format's spec came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpecStatus {
    Passed,
    Failed,
    Skipped,
    ExpectedFailure,
}

/// The report of one format's spec.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpecReport {
    pub format: String,
    pub status: SpecStatus,
    /// Why the spec was skipped, or the `expect-fail` tag.
    pub reason: Option<String>,
    /// `None` when the spec never rendered.
    pub render: Option<RenderReport>,
    pub failures: Vec<SpecFailure>,
    pub assertions: Vec<AssertionReport>,
}

/// The report of one test file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileReport {
    /// The path as given on the command line.
    pub path: String,
    pub status: FileStatus,
    pub reason: Option<String>,
    pub specs: Vec<SpecReport>,
}

/// File counts, as in the text summary (an `error` file counts as failed).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ReportSummary {
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub expected_failures: usize,
}

/// The per-file, per-spec, per-assertion result of a test run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub version: u32,
    pub files: Vec<FileReport>,
    pub summary: ReportSummary,
}

/// Build the report of one spec from what happened to it: its run (absent
/// when it never rendered) and how it was judged. A spec with an unsupported
/// kind is `failed` whatever else happened, and lists each such kind last.
pub(crate) fn spec_report(
    spec: &TestSpec,
    run: Option<&SpecRun>,
    outcome: &SpecOutcome,
) -> SpecReport {
    let mut assertions = match run {
        Some(run) => run.assertions.clone(),
        None => {
            let mut not_run: Vec<AssertionReport> = spec
                .assertions
                .iter()
                .map(|assertion| not_run_report(assertion.as_ref(), false))
                .collect();
            if spec.check_warnings {
                not_run.push(not_run_report(&NoErrorsOrWarnings::new(), true));
            }
            not_run
        }
    };
    assertions.extend(spec.unsupported.iter().map(|kind| AssertionReport {
        kind: kind.clone(),
        status: AssertionStatus::Unsupported,
        positive: 0,
        negative: 0,
        implicit: false,
        message: Some(format!("assertion kind '{kind}' is not implemented in q2")),
    }));

    let mut failures = run.map(|run| run.failures.clone()).unwrap_or_default();
    if let SpecOutcome::Failed(details) = outcome {
        failures.extend(
            details
                .iter()
                .filter(|d| run.is_none() || d.assertion == "expect-fail")
                .map(|d| SpecFailure {
                    kind: d.assertion.clone(),
                    message: d.message.clone(),
                }),
        );
    }

    let (status, reason) = match outcome {
        SpecOutcome::Passed => (SpecStatus::Passed, None),
        SpecOutcome::Failed(_) => (SpecStatus::Failed, None),
        SpecOutcome::Skipped(reason) => (SpecStatus::Skipped, Some(reason.clone())),
        SpecOutcome::ExpectedFailure(reason) => (SpecStatus::ExpectedFailure, Some(reason.clone())),
    };
    let status = if spec.unsupported.is_empty() {
        status
    } else {
        SpecStatus::Failed
    };
    SpecReport {
        format: spec.format.clone(),
        status,
        reason,
        render: run.map(|run| run.render.clone()),
        failures,
        assertions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assertions::{NoErrors, PathDoesNotExist};
    use serde_json::json;

    fn spec(expect_fail: Option<&str>, unsupported: &[&str]) -> TestSpec {
        TestSpec {
            format: "html".to_string(),
            assertions: vec![
                Box::new(NoErrors::new()),
                Box::new(PathDoesNotExist::new("x".into())),
            ],
            check_warnings: false,
            expects_error: false,
            dom_parity: false,
            expect_fail: expect_fail.map(str::to_string),
            unsupported: unsupported.iter().map(|k| k.to_string()).collect(),
        }
    }

    fn statuses(report: &SpecReport) -> Vec<(&str, AssertionStatus)> {
        report
            .assertions
            .iter()
            .map(|a| (a.kind.as_str(), a.status))
            .collect()
    }

    #[test]
    fn a_tex_gate_failure_never_rendered_and_runs_no_assertion() {
        let outcome = SpecOutcome::Failed(vec![FailureDetail {
            format: "html".into(),
            assertion: "tex-gate".into(),
            message: "QUARTO_REQUIRE_TEX=1 but no engine".into(),
        }]);
        let report = spec_report(&spec(None, &[]), None, &outcome);
        assert_eq!(report.status, SpecStatus::Failed);
        assert_eq!(report.render, None);
        assert_eq!(
            report.failures,
            vec![SpecFailure {
                kind: "tex-gate".into(),
                message: "QUARTO_REQUIRE_TEX=1 but no engine".into()
            }]
        );
        assert_eq!(
            statuses(&report),
            vec![
                ("noErrors", AssertionStatus::NotRun),
                ("pathDoesNotExist", AssertionStatus::NotRun)
            ]
        );
    }

    #[test]
    fn a_tagged_spec_that_passed_fails_with_an_expect_fail_failure() {
        let run = SpecRun {
            render: RenderReport {
                ok: true,
                error: None,
            },
            failures: vec![],
            assertions: vec![assertion_report(&NoErrors::new(), false, Ok(()))],
        };
        let outcome = SpecOutcome::Failed(vec![FailureDetail {
            format: "html".into(),
            assertion: "expect-fail".into(),
            message: "unexpectedly passed: remove expect-fail (plan x: y)".into(),
        }]);
        let report = spec_report(&spec(Some("plan x: y"), &[]), Some(&run), &outcome);
        assert_eq!(report.status, SpecStatus::Failed);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].kind, "expect-fail");
        assert_eq!(report.assertions[0].status, AssertionStatus::Passed);
    }

    #[test]
    fn a_skipped_spec_keeps_its_reason_and_has_no_render() {
        let outcome = SpecOutcome::Skipped("no TeX".into());
        let report = spec_report(&spec(None, &[]), None, &outcome);
        assert_eq!(report.status, SpecStatus::Skipped);
        assert_eq!(report.reason.as_deref(), Some("no TeX"));
        assert_eq!(report.render, None);
        assert!(report.failures.is_empty());
    }

    #[test]
    fn an_expected_failure_carries_the_tag_as_its_reason() {
        let outcome = SpecOutcome::ExpectedFailure("plan x: y".into());
        let report = spec_report(&spec(Some("plan x: y"), &[]), None, &outcome);
        assert_eq!(report.status, SpecStatus::ExpectedFailure);
        assert_eq!(report.reason.as_deref(), Some("plan x: y"));
    }

    #[test]
    fn an_unsupported_kind_comes_last_and_fails_the_spec() {
        let report = spec_report(
            &spec(None, &["ensureDocxXpath"]),
            None,
            &SpecOutcome::Passed,
        );
        assert_eq!(report.status, SpecStatus::Failed);
        let last = report.assertions.last().unwrap();
        assert_eq!(last.kind, "ensureDocxXpath");
        assert_eq!(last.status, AssertionStatus::Unsupported);
        assert_eq!(
            last.message.as_deref(),
            Some("assertion kind 'ensureDocxXpath' is not implemented in q2")
        );
        assert_eq!((last.positive, last.negative, last.implicit), (0, 0, false));
    }

    #[test]
    fn report_serializes_to_the_documented_shape() {
        let report = Report {
            version: 1,
            files: vec![FileReport {
                path: "a.qmd".into(),
                status: FileStatus::ExpectedFailure,
                reason: None,
                specs: vec![SpecReport {
                    format: "html".into(),
                    status: SpecStatus::ExpectedFailure,
                    reason: Some("plan x: y".into()),
                    render: Some(RenderReport {
                        ok: false,
                        error: Some("boom".into()),
                    }),
                    failures: vec![SpecFailure {
                        kind: "render".into(),
                        message: "boom".into(),
                    }],
                    assertions: vec![AssertionReport {
                        kind: "ensureHtmlElements".into(),
                        status: AssertionStatus::NotRun,
                        positive: 0,
                        negative: 1,
                        implicit: false,
                        message: None,
                    }],
                }],
            }],
            summary: ReportSummary {
                passed: 0,
                failed: 0,
                skipped: 0,
                expected_failures: 1,
            },
        };
        assert_eq!(
            serde_json::to_value(&report).unwrap(),
            json!({
                "version": 1,
                "files": [{
                    "path": "a.qmd",
                    "status": "expected-failure",
                    "reason": null,
                    "specs": [{
                        "format": "html",
                        "status": "expected-failure",
                        "reason": "plan x: y",
                        "render": { "ok": false, "error": "boom" },
                        "failures": [{ "kind": "render", "message": "boom" }],
                        "assertions": [{
                            "kind": "ensureHtmlElements",
                            "status": "not-run",
                            "positive": 0,
                            "negative": 1,
                            "implicit": false,
                            "message": null
                        }]
                    }]
                }],
                "summary": { "passed": 0, "failed": 0, "skipped": 0, "expected_failures": 1 }
            })
        );
    }
}
