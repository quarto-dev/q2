//! Test command implementation
//!
//! Runs embedded document tests defined via `_quarto.tests` YAML metadata.
//!
//! ## Usage
//!
//! ```bash
//! quarto call test [--json <report>] <file1.qmd> [file2.qmd ...]
//! ```
//!
//! With `--json <report>`, a per-assertion JSON report is written to
//! `<report>` after every file ran; stdout and the exit code are the same as
//! without it.

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow};
use quarto_test::{TestSummary, run_test_files, run_test_files_report};

const USAGE: &str = "Usage: quarto call test [--json <report>] <file1.qmd> [file2.qmd ...]\n\n\
                     Runs embedded document tests defined via _quarto.tests YAML metadata.";

/// Split the arguments into the report path (from `--json <report>`, which
/// may appear anywhere) and the test files.
fn parse_args(args: Vec<String>) -> Result<(Option<PathBuf>, Vec<PathBuf>)> {
    let mut report = None;
    let mut paths = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--json" {
            let value = args
                .next()
                .ok_or_else(|| anyhow!("--json needs a report path\n\n{USAGE}"))?;
            report = Some(PathBuf::from(value));
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    Ok((report, paths))
}

pub fn execute(args: Vec<String>) -> Result<()> {
    let (report_path, paths) = parse_args(args)?;
    if paths.is_empty() {
        return Err(anyhow!("{USAGE}"));
    }

    // A report left by an earlier run must never be read as this one's.
    if let Some(report_path) = &report_path {
        match std::fs::remove_file(report_path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(anyhow!(
                    "cannot remove the earlier report {}: {e}",
                    report_path.display()
                ));
            }
        }
    }

    // Validate that all files exist
    for path in &paths {
        if !path.exists() {
            return Err(anyhow!("File not found: {}", path.display()));
        }
    }

    println!("Running tests for {} file(s)...\n", paths.len());

    let summary = match &report_path {
        Some(report_path) => {
            let (summary, report) = run_test_files_report(&paths);
            let json = serde_json::to_string_pretty(&report)?;
            std::fs::write(report_path, json)
                .with_context(|| format!("failed to write report {}", report_path.display()))?;
            summary
        }
        None => run_test_files(&paths)?,
    };

    print_summary(&summary);

    if summary.all_passed() {
        Ok(())
    } else {
        Err(anyhow!("{} test(s) failed", summary.failed))
    }
}

fn print_summary(summary: &TestSummary) {
    // Print results for each file
    for (path, failures) in &summary.failures {
        println!("FAIL: {}", path.display());
        for failure in failures {
            println!(
                "  {} [{}]: {}",
                failure.format, failure.assertion, failure.message
            );
        }
        println!();
    }

    // Print summary
    println!(
        "Results: {} passed, {} failed, {} skipped",
        summary.passed, summary.failed, summary.skipped
    );
}
