/*
 * quarto-test/src/assertions/mod.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Assertion trait and implementations for verifying rendered output.
 */

//! Assertion system for verifying rendered document output.

mod css_regex;
mod file_exists;
mod file_regex;
mod html_elements;
mod latex_file_regex;
#[cfg(test)]
mod latex_pdf_tests;
mod no_errors;
mod pdf_metadata;
mod pdf_regex;
mod pdf_text_position;
mod prints_message;
mod regex_patterns;
mod should_error;
mod typst_file_regex;

pub use css_regex::EnsureCssRegexMatches;
pub use file_exists::{FileExists, FolderExists, PathDoesNotExist};
pub use file_regex::EnsureFileRegexMatches;
pub use html_elements::EnsureHtmlElements;
pub use latex_file_regex::EnsureLatexFileRegexMatches;
pub use no_errors::{NoErrors, NoErrorsOrWarnings};
pub use pdf_metadata::{EnsurePdfMetadata, PdfMetadataExpectation};
pub use pdf_regex::EnsurePdfRegexMatches;
pub use pdf_text_position::EnsurePdfTextPositions;
pub use prints_message::PrintsMessage;
pub use should_error::ShouldError;
pub use typst_file_regex::EnsureTypstFileRegexMatches;

use std::fmt::Debug;
use std::path::PathBuf;

/// Log level for captured messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }
}

/// A captured log message from the render process.
#[derive(Debug, Clone)]
pub struct LogMessage {
    pub level: LogLevel,
    pub message: String,
}

impl LogMessage {
    /// The message with every line after the first indented by `indent`, so a
    /// multi-line rendered diagnostic stays visually attached to its
    /// `[LEVEL]` prefix when listed with other messages.
    pub fn indented(&self, indent: &str) -> String {
        self.message.replace('\n', &format!("\n{indent}"))
    }
}

/// Context provided to assertions for verification.
#[derive(Debug)]
pub struct VerifyContext {
    /// Path to the rendered output file (may not exist if render failed).
    pub output_path: PathBuf,
    /// Path to the original input file.
    pub input_path: PathBuf,
    /// Format that was rendered.
    pub format: String,
    /// Error from rendering, if any.
    pub render_error: Option<String>,
    /// Log messages captured during rendering.
    pub messages: Vec<LogMessage>,
}

/// How many of an assertion's checks require something to be present
/// (`positive`) and how many require something to be absent (`negative`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Polarity {
    pub positive: usize,
    pub negative: usize,
}

/// Trait for assertions that verify rendered output.
pub trait Assertion: Debug + Send + Sync {
    /// Human-readable name of this assertion.
    fn name(&self) -> &str;

    /// Number of positive and negative checks this assertion performs.
    fn polarity(&self) -> Polarity;

    /// Verify the assertion against the rendered output.
    ///
    /// Returns `Ok(())` if the assertion passes, or an error describing
    /// the failure.
    fn verify(&self, context: &VerifyContext) -> anyhow::Result<()>;
}
