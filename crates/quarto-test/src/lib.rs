/*
 * quarto-test/src/lib.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Testing infrastructure for Quarto documents with embedded assertions.
 */

//! # quarto-test
//!
//! Testing infrastructure for Quarto documents with embedded assertions.
//!
//! This crate provides the ability to run tests defined in QMD files via
//! `_quarto.tests` YAML metadata, similar to Quarto 1's smoke-all testing.
//!
//! ## Example
//!
//! ```yaml
//! ---
//! title: Test Document
//! format: html
//! _quarto:
//!   tests:
//!     html:
//!       ensureFileRegexMatches:
//!         - ["<!DOCTYPE html>", "<title>Test Document</title>"]
//!         - ["ERROR"]  # patterns that must NOT match
//! ---
//! ```
//!
//! ## Assertions on LaTeX output
//!
//! `ensureFileRegexMatches` reads the `.tex` of a `format: latex` render;
//! `ensureLatexFileRegexMatches` reads the kept `.tex` beside a compiled
//! `pdf` or `beamer` render (the document sets `keep-tex: true`). A test key
//! is the requested `--to` string, so `latex-smart` and `beamer+without` work.
//! A `pdf` or `beamer` key needs a TeX engine: without one the spec is skipped
//! with a reason, and with `QUARTO_REQUIRE_TEX=1` it fails. A spec tagged
//! `expect-fail: "plan <id>: ..."` is reported as an expected failure and
//! fails the run once it starts to pass.
//!
//! **Regex dialect.** Quarto 1 compiles each pattern as a JavaScript `RegExp`
//! with the `m` flag. Here patterns are Rust `regex` patterns with `(?m)`: no
//! lookaround and no backreferences. Ported documents use the shared subset.
//!
//! ## Usage
//!
//! ```ignore
//! use quarto_test::{run_test_file, TestResult};
//!
//! let result = run_test_file(Path::new("test.qmd"))?;
//! match result {
//!     TestResult::Pass => println!("All tests passed"),
//!     TestResult::Fail(failures) => eprintln!("Failures: {:?}", failures),
//!     TestResult::Skipped(reason) => println!("Skipped: {}", reason),
//! }
//! ```

mod assertions;
pub mod fixture_manifest;
pub mod network;
mod report;
pub mod retry;
mod runner;
pub mod skip_ledger;
mod spec;
pub mod tex_gate;
pub mod tex_sandbox;
pub mod typst_gate;

pub use assertions::{Assertion, Polarity, VerifyContext};
pub use report::{
    AssertionReport, AssertionStatus, FileReport, FileStatus, RenderReport, Report, ReportSummary,
    SpecFailure, SpecReport, SpecStatus,
};
pub use runner::{
    ExpectedFailureDetail, ProjectRenderCache, SkippedFormat, TestResult, TestSummary,
    run_test_file, run_test_file_with_project_cache, run_test_file_with_project_cache_retrying,
    run_test_files, run_test_files_report,
};
pub use skip_ledger::{skip_allowed, skip_network, skip_tex, tex_gate_or_skip, typst_gate_or_skip};
pub use spec::{RunConfig, TestSpec};
pub use tex_gate::{TexGate, Tool, tex_gate, tex_gate_status};
pub use typst_gate::{TypstGate, typst_gate, typst_gate_status};
