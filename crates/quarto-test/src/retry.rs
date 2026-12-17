//! Per-document retry for the smoke-all harness.
//!
//! `smoke_all` renders every fixture in one test, so a nextest whole-test retry reruns the entire
//! corpus (20 minutes) for one flaky document. This module decides which single failed document
//! deserves one more try, and runs it.
//!
//! The rule is deliberately narrow: a render failure whose message carries a signature of TeX
//! infrastructure trouble, not of the document. A deterministic bug fails both tries, so the
//! document still fails; a document that passes only on the second try is reported in
//! [`Retried`], never absorbed.
//!
//! The signatures come from CI history (see `claude-notes/plans/2026-12-08-smoke-all-per-document-retry.qmd`):
//! every `smoke_all` flake in the sampled window was one of these.

use anyhow::Result;

use crate::runner::{FailureDetail, TestResult};

/// Why a failed document is retried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryReason {
    /// `Q-28-11`: a TeX package repository served a corrupt file or could not be reached
    /// (`tlmgr` mirror download failures).
    TexRepositoryUnreachable,
    /// `Q-28-6` with "Could not undump": the engine read a format or font-cache file that was
    /// absent or half written.
    TexFormatUndump,
}

impl RetryReason {
    /// A short label for the log line.
    pub fn label(self) -> &'static str {
        match self {
            RetryReason::TexRepositoryUnreachable => "TeX package repository unreachable (Q-28-11)",
            RetryReason::TexFormatUndump => "TeX format file could not be read (Q-28-6 undump)",
        }
    }
}

/// Whether a failed document should be retried: `Some(reason)` when a render failure carries a
/// transient signature. Assertion failures never retry: the output rendered, and it was wrong.
pub fn retry_reason(failures: &[FailureDetail]) -> Option<RetryReason> {
    failures
        .iter()
        .filter(|f| f.assertion == "render")
        .find_map(|f| {
            if f.message.contains("[Q-28-11]") {
                Some(RetryReason::TexRepositoryUnreachable)
            } else if f.message.contains("[Q-28-6]") && f.message.contains("Could not undump") {
                Some(RetryReason::TexFormatUndump)
            } else {
                None
            }
        })
}

/// What a retried document did.
#[derive(Debug)]
pub struct Retried {
    /// Why it was retried.
    pub reason: RetryReason,
    /// The first try's failure, as the harness would have reported it.
    pub first_failure: String,
    /// Whether the second try passed (a flake) or failed too.
    pub recovered: bool,
}

/// Run a document, and once more if it fails for a reason [`retry_reason`] accepts.
///
/// `run` runs the document once. `reset` runs between the tries and must undo whatever the first
/// try cached (a project render that failed would otherwise be served again). Only a [`TestResult::Fail`] is
/// retried: a setup error (`Err`) is deterministic.
pub fn run_with_retry(
    mut run: impl FnMut() -> Result<TestResult>,
    mut reset: impl FnMut(),
) -> (Result<TestResult>, Option<Retried>) {
    let first = run();
    let Ok(TestResult::Fail(failures)) = &first else {
        return (first, None);
    };
    let Some(reason) = retry_reason(failures) else {
        return (first, None);
    };
    let first_failure = failures
        .iter()
        .map(|f| format!("{} [{}]: {}", f.format, f.assertion, f.message))
        .collect::<Vec<_>>()
        .join("\n");
    reset();
    let second = run();
    let recovered = !matches!(second, Ok(TestResult::Fail(_)) | Err(_));
    (
        second,
        Some(Retried {
            reason,
            first_failure,
            recovered,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_failure(message: &str) -> FailureDetail {
        FailureDetail {
            format: "pdf".into(),
            assertion: "render".into(),
            message: message.into(),
        }
    }

    #[test]
    fn package_download_failure_is_retried() {
        let f = render_failure(
            "Error [Q-28-11]: LaTeX package installation failed\n could not install `tcolorbox`",
        );
        assert_eq!(
            retry_reason(&[f]),
            Some(RetryReason::TexRepositoryUnreachable)
        );
    }

    #[test]
    fn undump_is_retried_but_other_compile_failures_are_not() {
        let undump = render_failure(
            "Error [Q-28-6]: LaTeX compilation failed\nCould not undump 1 4-byte item(s)",
        );
        assert_eq!(retry_reason(&[undump]), Some(RetryReason::TexFormatUndump));
        let real = render_failure(
            "Error [Q-28-6]: LaTeX compilation failed\n! Undefined control sequence.",
        );
        assert_eq!(retry_reason(&[real]), None);
    }

    #[test]
    fn an_assertion_failure_is_never_retried() {
        let f = FailureDetail {
            format: "pdf".into(),
            assertion: "ensureFileRegexMatches".into(),
            message: "mentions [Q-28-11] in the output".into(),
        };
        assert_eq!(retry_reason(&[f]), None);
    }

    #[test]
    fn other_render_errors_are_not_retried() {
        assert_eq!(
            retry_reason(&[render_failure("Error [Q-1-1]: bad yaml")]),
            None
        );
    }

    #[test]
    fn a_flaky_document_is_retried_once_and_reported() {
        let mut tries = 0;
        let mut resets = 0;
        let (result, retried) = run_with_retry(
            || {
                tries += 1;
                if tries == 1 {
                    Ok(TestResult::Fail(vec![render_failure("[Q-28-11] download")]))
                } else {
                    Ok(TestResult::Pass)
                }
            },
            || resets += 1,
        );
        assert!(matches!(result, Ok(TestResult::Pass)));
        let retried = retried.expect("retried");
        assert!(retried.recovered);
        assert!(retried.first_failure.contains("[Q-28-11]"));
        assert_eq!((tries, resets), (2, 1));
    }

    #[test]
    fn a_persistent_failure_fails_after_exactly_one_retry() {
        let mut tries = 0;
        let (result, retried) = run_with_retry(
            || {
                tries += 1;
                Ok(TestResult::Fail(vec![render_failure("[Q-28-11] download")]))
            },
            || {},
        );
        assert!(matches!(result, Ok(TestResult::Fail(_))));
        assert!(!retried.expect("retried").recovered);
        assert_eq!(tries, 2);
    }

    #[test]
    fn a_non_retryable_failure_runs_once() {
        let mut tries = 0;
        let (result, retried) = run_with_retry(
            || {
                tries += 1;
                Ok(TestResult::Fail(vec![render_failure("Error [Q-1-1]")]))
            },
            || panic!("reset must not run"),
        );
        assert!(matches!(result, Ok(TestResult::Fail(_))));
        assert!(retried.is_none());
        assert_eq!(tries, 1);
    }

    #[test]
    fn a_setup_error_is_not_retried() {
        let mut tries = 0;
        let (result, retried) = run_with_retry(
            || {
                tries += 1;
                Err(anyhow::anyhow!("[Q-28-11] in a setup error"))
            },
            || {},
        );
        assert!(result.is_err());
        assert!(retried.is_none());
        assert_eq!(tries, 1);
    }
}
