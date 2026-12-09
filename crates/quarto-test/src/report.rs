/*
 * quarto-test/src/report.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Per-assertion test report types.
 */

//! The structured result of running a document's tests: what each spec
//! rendered and what each assertion decided.

use serde::Serialize;

use crate::runner::FailureDetail;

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
