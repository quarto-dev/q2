/*
 * quarto-test/src/spec.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Test specification parsing from YAML metadata.
 */

//! Parsing of `_quarto.tests` YAML metadata into test specifications.

use std::path::Path;

use anyhow::{Context, Result};
use serde_yaml::Value;

use crate::assertions::{
    Assertion, EnsureCssRegexMatches, EnsureFileRegexMatches, EnsureHtmlElements,
    EnsureLatexFileRegexMatches, EnsurePdfMetadata, EnsurePdfRegexMatches, EnsurePdfTextPositions,
    EnsureTypstFileRegexMatches, FileExists, FolderExists, NoErrors, NoErrorsOrWarnings,
    PathDoesNotExist, PdfMetadataExpectation, PrintsMessage, ShouldError,
};

/// Configuration for when/whether to run tests.
#[derive(Debug, Clone, Default)]
pub struct RunConfig {
    /// Skip this test entirely (with optional reason).
    pub skip: Option<String>,
    /// Whether to skip on CI (if false, skip when running in CI).
    pub ci: Option<bool>,
    /// Only run on these operating systems.
    pub os: Option<Vec<String>>,
    /// Do not run on these operating systems.
    pub not_os: Option<Vec<String>>,
    /// True when the fixture's format requires a JS runtime to render
    /// (e.g. q2-debug renders via React inside an iframe). Runners that
    /// can't execute JS (the CLI smoke-all runner) skip such fixtures;
    /// runners that can (Playwright) run them. The TS WASM unit test's
    /// `format !== 'html'` filter handles q2-debug skipping orthogonally.
    pub requires_js: bool,
    /// Execution engines whose runtime this fixture needs (e.g.
    /// `["jupyter"]`). Mirrors `requires_js` for engine runtimes: a
    /// fixture that names a `{python}` cell resolves `jupyter` as the
    /// owning engine, and under the resolution-driven execution model a
    /// registered-but-unavailable owner is a **loud** render error
    /// (P2-12). On a machine without that runtime installed the fixture
    /// is skipped, not failed. The availability check lives in the
    /// runner (it needs an `EngineRegistry`); see
    /// `runner::required_engine_unavailable`.
    pub requires: Vec<String>,
}

impl RunConfig {
    /// Parse run configuration from YAML value.
    pub fn from_yaml(value: &Value) -> Result<Self> {
        let mut config = RunConfig::default();

        if let Some(map) = value.as_mapping() {
            if let Some(skip) = map.get("skip") {
                config.skip = match skip {
                    Value::Bool(true) => Some("skip: true".to_string()),
                    Value::Bool(false) => None,
                    Value::String(s) => Some(s.clone()),
                    _ => None,
                };
            }

            if let Some(ci) = map.get("ci") {
                config.ci = ci.as_bool();
            }

            if let Some(os) = map.get("os") {
                config.os = parse_string_or_array(os);
            }

            if let Some(not_os) = map.get("not_os") {
                config.not_os = parse_string_or_array(not_os);
            }

            if let Some(req) = map.get("requires_js") {
                config.requires_js = req.as_bool().unwrap_or(false);
            }

            if let Some(req) = map.get("requires") {
                config.requires = parse_string_or_array(req).unwrap_or_default();
            }
        }

        Ok(config)
    }

    /// Check if tests should be skipped based on current environment.
    pub fn should_skip(&self) -> Option<String> {
        // Explicit skip
        if let Some(reason) = &self.skip {
            return Some(reason.clone());
        }

        // CI check
        if let Some(false) = self.ci
            && is_ci()
        {
            return Some("tests.run.ci is false".to_string());
        }

        // OS whitelist
        if let Some(allowed_os) = &self.os {
            let current = current_os();
            if !allowed_os.iter().any(|os| os == current) {
                return Some(format!("tests.run.os does not include {}", current));
            }
        }

        // OS blacklist
        if let Some(blocked_os) = &self.not_os {
            let current = current_os();
            if blocked_os.iter().any(|os| os == current) {
                return Some(format!("tests.run.not_os includes {}", current));
            }
        }

        None
    }
}

/// A test specification for a single format.
#[derive(Debug)]
pub struct TestSpec {
    /// The format to render (e.g., "html", "pdf").
    pub format: String,
    /// Assertions to run after rendering.
    pub assertions: Vec<Box<dyn Assertion>>,
    /// Whether to check for errors/warnings (default behavior).
    pub check_warnings: bool,
    /// Whether render failure is expected (shouldError).
    pub expects_error: bool,
    /// `dom-parity: true` — opt this format into the preview ↔ render DOM
    /// parity runner (`hub-client/src/services/smokeAllParity.wasm.test.tsx`).
    /// The native runner ignores it; the field exists so all four
    /// smoke-all runners share one DSL grammar. Plan:
    /// claude-notes/plans/2026-08-24-preview-render-dom-parity-harness.md
    pub dom_parity: bool,
    /// `expect-fail: "<reason>"` — this spec is known not to pass yet (plan
    /// 6.12). A failing spec is reported as an expected failure with this
    /// reason; a passing one fails the run ("unexpectedly passed"), so the tag
    /// cannot outlive the fix. The reason starts with `plan <id>:` or `D<n>:`.
    pub expect_fail: Option<String>,
    /// Assertion kinds in the YAML that this runner does not know, in
    /// document order. Only filled when unknown kinds are recorded rather
    /// than rejected (a tolerant parse).
    pub unsupported: Vec<String>,
}

impl TestSpec {
    /// The format key up to the first `+` or `-`: `pdf` for `pdf+without`,
    /// `beamer` for `beamer-smart`. The gate classifies a spec by this.
    pub fn base_format(&self) -> &str {
        base_format(&self.format)
    }

    /// Whether rendering this spec's format builds a PDF through a TeX engine.
    pub fn needs_tex(&self) -> bool {
        matches!(self.base_format(), "pdf" | "beamer")
    }
}

/// The part of a format string before the first `+` or `-` modifier.
pub fn base_format(format: &str) -> &str {
    format.split(['+', '-']).next().unwrap_or(format)
}

/// Parse test specifications from document YAML metadata.
///
/// Looks for `_quarto.tests` in the metadata and extracts test specs
/// for each format key found.
#[cfg(test)]
pub fn parse_test_specs(
    metadata: &Value,
    input_path: &Path,
) -> Result<(Option<RunConfig>, Vec<TestSpec>)> {
    parse_test_specs_with(metadata, input_path, ParseMode::Strict)
}

/// How [`parse_test_specs_with`] treats an assertion kind it does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseMode {
    /// An unknown kind is a parse error.
    Strict,
    /// An unknown kind is recorded in [`TestSpec::unsupported`].
    Tolerant,
}

/// Parse the test specifications under `_quarto.tests` in a document's YAML
/// metadata, one per format key. `mode` decides what an unknown assertion
/// kind does: [`ParseMode::Strict`] rejects it, [`ParseMode::Tolerant`]
/// records it in the spec's `unsupported` list.
pub fn parse_test_specs_with(
    metadata: &Value,
    _input_path: &Path,
    mode: ParseMode,
) -> Result<(Option<RunConfig>, Vec<TestSpec>)> {
    let quarto = match metadata.get("_quarto") {
        Some(v) => v,
        None => return Ok((None, vec![])),
    };

    let tests = match quarto.get("tests") {
        Some(v) => v,
        None => return Ok((None, vec![])),
    };

    let tests_map = tests
        .as_mapping()
        .context("_quarto.tests must be a mapping")?;

    // Parse run configuration
    let run_config = tests_map.get("run").map(RunConfig::from_yaml).transpose()?;

    // Parse format-specific test specs
    let mut specs = Vec::new();

    for (format_key, format_value) in tests_map {
        let format_name = format_key.as_str().context("format key must be a string")?;

        // Skip the "run" key - it's configuration, not a format
        if format_name == "run" {
            continue;
        }

        let spec = parse_format_spec(format_name, format_value, metadata, mode)
            .with_context(|| format!("parsing test spec for format '{}'", format_name))?;
        specs.push(spec);
    }

    Ok((run_config, specs))
}

/// Parse a single format's test specification.
fn parse_format_spec(
    format: &str,
    value: &Value,
    metadata: &Value,
    mode: ParseMode,
) -> Result<TestSpec> {
    let mut assertions: Vec<Box<dyn Assertion>> = Vec::new();
    let mut check_warnings = true;
    let mut expects_error = false;
    let mut dom_parity = false;
    let mut expect_fail = None;
    let mut unsupported = Vec::new();

    if let Some(map) = value.as_mapping() {
        for (key, assertion_value) in map {
            let key_str = key.as_str().context("assertion key must be a string")?;

            match key_str {
                "ensureHtmlElements" => {
                    let assertion = parse_ensure_html_elements(assertion_value)?;
                    assertions.push(Box::new(assertion));
                }
                "ensureFileRegexMatches" => {
                    let assertion = parse_ensure_file_regex_matches(assertion_value)?;
                    assertions.push(Box::new(assertion));
                }
                "ensureTypstFileRegexMatches" => {
                    let assertion = parse_regex_assertion(
                        assertion_value,
                        "ensureTypstFileRegexMatches",
                        EnsureTypstFileRegexMatches::new,
                    )?;
                    assertions.push(Box::new(assertion));
                }
                "ensureLatexFileRegexMatches" => {
                    if !keep_tex_set(metadata, format) {
                        anyhow::bail!(
                            "ensureLatexFileRegexMatches requires setting 'keep-tex: true' (in format.{format}.keep-tex or at the top level)"
                        );
                    }
                    let assertion = parse_regex_assertion(
                        assertion_value,
                        "ensureLatexFileRegexMatches",
                        EnsureLatexFileRegexMatches::new,
                    )?;
                    assertions.push(Box::new(assertion));
                }
                "ensurePdfRegexMatches" => {
                    let assertion = parse_regex_assertion(
                        assertion_value,
                        "ensurePdfRegexMatches",
                        EnsurePdfRegexMatches::new,
                    )?;
                    assertions.push(Box::new(assertion));
                }
                "ensurePdfTextPositions" => {
                    assertions.push(Box::new(EnsurePdfTextPositions::new(assertion_value)?));
                }
                "ensurePdfMetadata" => {
                    let assertion = parse_ensure_pdf_metadata(assertion_value)?;
                    assertions.push(Box::new(assertion));
                }
                "ensureCssRegexMatches" => {
                    let assertion = parse_ensure_css_regex_matches(assertion_value)?;
                    assertions.push(Box::new(assertion));
                }
                "noErrors" => {
                    check_warnings = false;
                    assertions.push(Box::new(NoErrors::new()));
                }
                "noErrorsOrWarnings" => {
                    check_warnings = false;
                    assertions.push(Box::new(NoErrorsOrWarnings::new()));
                }
                "shouldError" => {
                    check_warnings = false;
                    expects_error = true;
                    // Value can be "default" or true, we just need presence
                    let _ = assertion_value; // Acknowledge unused
                    assertions.push(Box::new(ShouldError::new()));
                }
                "printsMessage" => {
                    // Matches Q1 semantics (tests/smoke/smoke-all.test.ts:
                    // resolveTestSpecs): printsMessage alone does NOT suppress
                    // the default noErrorsOrWarnings. Fixtures that expect
                    // messages pair printsMessage with an explicit
                    // noErrors / noErrorsOrWarnings / shouldError.
                    // Support both single object and array of printsMessage checks
                    if let Some(arr) = assertion_value.as_sequence() {
                        for item in arr {
                            let assertion = parse_prints_message(item)?;
                            assertions.push(Box::new(assertion));
                        }
                    } else {
                        let assertion = parse_prints_message(assertion_value)?;
                        assertions.push(Box::new(assertion));
                    }
                }
                "fileExists" => {
                    parse_file_exists(assertion_value, &mut assertions)?;
                }
                // Support both spellings
                "pathDoesNotExist" | "pathDoNotExists" => {
                    let path = assertion_value
                        .as_str()
                        .context("pathDoesNotExist must be a string path")?
                        .to_string();
                    assertions.push(Box::new(PathDoesNotExist::new(path)));
                }
                "folderExists" => {
                    let path = assertion_value
                        .as_str()
                        .context("folderExists must be a string path")?
                        .to_string();
                    assertions.push(Box::new(FolderExists::new(path)));
                }
                "dom-parity" => {
                    dom_parity = assertion_value
                        .as_bool()
                        .context("dom-parity must be a boolean")?;
                }
                "expect-fail" => {
                    let reason = assertion_value
                        .as_str()
                        .context("expect-fail must be a string reason")?;
                    validate_expect_fail_reason(reason)?;
                    expect_fail = Some(reason.to_string());
                }
                other => match mode {
                    ParseMode::Strict => {
                        anyhow::bail!("Unknown assertion type: '{}' in format '{}'", other, format);
                    }
                    ParseMode::Tolerant => unsupported.push(other.to_string()),
                },
            }
        }
    }

    Ok(TestSpec {
        format: format.to_string(),
        assertions,
        check_warnings,
        expects_error,
        dom_parity,
        expect_fail,
        unsupported,
    })
}

/// An `expect-fail` reason names what makes the spec pass: `plan <id>: ...`
/// (the plan that fixes it), `bd-<id>: ...` (the braid strand that owns the
/// gap once no plan does; plan 5.2) or `D<n>: ...` (a deliberate, standing
/// deferral).
fn validate_expect_fail_reason(reason: &str) -> Result<()> {
    let names_a_plan = reason.strip_prefix("plan ").is_some_and(|rest| {
        rest.split_once(':').is_some_and(|(id, _)| {
            !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
        })
    });
    let names_a_strand = reason.strip_prefix("bd-").is_some_and(|rest| {
        rest.split_once(':').is_some_and(|(id, _)| {
            !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
    });
    let names_a_decision = reason.strip_prefix('D').is_some_and(|rest| {
        rest.split_once(':')
            .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    });
    if names_a_plan || names_a_strand || names_a_decision {
        Ok(())
    } else {
        anyhow::bail!(
            "expect-fail reason must start with 'plan <id>:', 'bd-<id>:' or 'D<n>:' (got: {reason:?})"
        )
    }
}

/// Whether the document sets `keep-tex: true` for this test key: under
/// `format.<key>`, under `format.<base format>`, or at the top level
/// (Quarto 1: `smoke-all.test.ts`, "requires setting 'keep-tex: true'").
fn keep_tex_set(metadata: &Value, format_key: &str) -> bool {
    let is_true = |v: Option<&Value>| v.and_then(Value::as_bool) == Some(true);
    if is_true(metadata.get("keep-tex")) {
        return true;
    }
    let Some(formats) = metadata.get("format") else {
        return false;
    };
    [format_key, base_format(format_key)]
        .into_iter()
        .any(|key| is_true(formats.get(key).and_then(|f| f.get("keep-tex"))))
}

/// Parse `fileExists` assertion.
///
/// Supports the TS Quarto format:
/// ```yaml
/// fileExists:
///   outputPath: "filename.html"    # relative to output directory
///   supportPath: "filename.css"    # relative to support files directory
/// ```
fn parse_file_exists(value: &Value, assertions: &mut Vec<Box<dyn Assertion>>) -> Result<()> {
    let map = value
        .as_mapping()
        .context("fileExists must be a mapping with outputPath and/or supportPath keys")?;

    for (key, file_value) in map {
        let key_str = key.as_str().context("fileExists key must be a string")?;
        let file = file_value
            .as_str()
            .context("fileExists value must be a string path")?
            .to_string();

        match key_str {
            "outputPath" => {
                assertions.push(Box::new(FileExists::new(file)));
            }
            "supportPath" => {
                assertions.push(Box::new(FileExists::new_support_path(file)));
            }
            other => {
                anyhow::bail!(
                    "Unknown fileExists key: '{}' (expected 'outputPath' or 'supportPath')",
                    other
                );
            }
        }
    }

    Ok(())
}

/// Parse `ensurePdfMetadata` assertion.
///
/// ```yaml
/// ensurePdfMetadata:
///   title: "Test Document"
///   author: "Alice Smith"
///   keywords:
///     - quarto
///     - typst
///   creator: "Typst"
/// ```
///
/// Each specified field is checked as a case-insensitive substring match
/// against the corresponding PDF Info dictionary field; `keywords` may be a
/// single string or an array, and every entry must be present.
fn parse_ensure_pdf_metadata(value: &Value) -> Result<EnsurePdfMetadata> {
    let map = value
        .as_mapping()
        .context("ensurePdfMetadata must be a mapping")?;

    let mut expected = PdfMetadataExpectation::default();

    for (key, field_value) in map {
        let key_str = key
            .as_str()
            .context("ensurePdfMetadata key must be a string")?;

        match key_str {
            "title" => {
                expected.title = Some(
                    field_value
                        .as_str()
                        .context("ensurePdfMetadata.title must be a string")?
                        .to_string(),
                );
            }
            "author" => {
                expected.author = Some(
                    field_value
                        .as_str()
                        .context("ensurePdfMetadata.author must be a string")?
                        .to_string(),
                );
            }
            "creator" => {
                expected.creator = Some(
                    field_value
                        .as_str()
                        .context("ensurePdfMetadata.creator must be a string")?
                        .to_string(),
                );
            }
            "keywords" => {
                expected.keywords = parse_string_or_array(field_value)
                    .context("ensurePdfMetadata.keywords must be a string or array of strings")?;
            }
            other => {
                anyhow::bail!(
                    "Unknown ensurePdfMetadata key: '{}' (expected 'title', 'author', 'keywords', or 'creator')",
                    other
                );
            }
        }
    }

    Ok(EnsurePdfMetadata::new(expected))
}

/// Parse `ensureCssRegexMatches` assertion.
///
/// Same format as `ensureFileRegexMatches` but checks linked CSS files
/// instead of the output HTML.
fn parse_ensure_css_regex_matches(value: &Value) -> Result<EnsureCssRegexMatches> {
    let (matches, no_matches) = parse_pattern_pair(value, "ensureCssRegexMatches")?;
    EnsureCssRegexMatches::new(matches, no_matches)
}

/// Parse regex assertion values using the shared two-array format.
fn parse_pattern_pair(value: &Value, name: &str) -> Result<(Vec<String>, Vec<String>)> {
    let arr = value
        .as_sequence()
        .with_context(|| format!("{name} must be an array"))?;

    let matches = if !arr.is_empty() {
        parse_pattern_array(&arr[0])?
    } else {
        vec![]
    };

    let no_matches = if arr.len() > 1 {
        parse_pattern_array(&arr[1])?
    } else {
        vec![]
    };

    Ok((matches, no_matches))
}

fn parse_regex_assertion<T>(
    value: &Value,
    name: &str,
    create: impl FnOnce(Vec<String>, Vec<String>) -> Result<T>,
) -> Result<T> {
    let (matches, no_matches) = parse_pattern_pair(value, name)?;
    create(matches, no_matches)
}

/// Parse `ensureFileRegexMatches` assertion.
///
/// Format:
/// ```yaml
/// ensureFileRegexMatches:
///   - ["pattern1", "pattern2"]  # must match
///   - ["noMatch1", "noMatch2"]  # must NOT match (optional)
/// ```
fn parse_ensure_file_regex_matches(value: &Value) -> Result<EnsureFileRegexMatches> {
    let (matches, no_matches) = parse_pattern_pair(value, "ensureFileRegexMatches")?;
    EnsureFileRegexMatches::new(matches, no_matches)
}

/// Parse `ensureHtmlElements` assertion.
///
/// Format (same two-array structure as ensureFileRegexMatches):
/// ```yaml
/// ensureHtmlElements:
///   - ["nav#TOC", "div.cell"]          # selectors that must match
///   - ["div.do-not-be-here"]           # selectors that must NOT match (optional)
/// ```
fn parse_ensure_html_elements(value: &Value) -> Result<EnsureHtmlElements> {
    let arr = value
        .as_sequence()
        .context("ensureHtmlElements must be an array")?;

    let selectors = if !arr.is_empty() {
        parse_pattern_array(&arr[0])?
    } else {
        vec![]
    };

    let no_match_selectors = if arr.len() > 1 {
        parse_pattern_array(&arr[1])?
    } else {
        vec![]
    };

    EnsureHtmlElements::new(selectors, no_match_selectors)
}

/// Parse `printsMessage` assertion.
///
/// Format:
/// ```yaml
/// printsMessage:
///   level: ERROR  # DEBUG, INFO, WARN, ERROR
///   regex: "pattern to match"
///   negate: false  # optional, defaults to false
/// ```
fn parse_prints_message(value: &Value) -> Result<PrintsMessage> {
    let map = value
        .as_mapping()
        .context("printsMessage must be a mapping")?;

    let level_str = map
        .get("level")
        .and_then(|v| v.as_str())
        .context("printsMessage.level is required")?;

    let level = PrintsMessage::parse_level(level_str)?;

    let regex = map
        .get("regex")
        .and_then(|v| v.as_str())
        .context("printsMessage.regex is required")?
        .to_string();

    let negate = map.get("negate").and_then(|v| v.as_bool()).unwrap_or(false);

    PrintsMessage::new(level, regex, negate)
}

/// Parse an array of regex patterns from YAML.
fn parse_pattern_array(value: &Value) -> Result<Vec<String>> {
    match value {
        Value::Sequence(arr) => arr
            .iter()
            .map(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .context("pattern must be a string")
            })
            .collect(),
        Value::Null => Ok(vec![]),
        _ => anyhow::bail!("expected array of patterns"),
    }
}

/// Parse a string or array of strings from YAML.
fn parse_string_or_array(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::String(s) => Some(vec![s.clone()]),
        Value::Sequence(arr) => {
            let strings: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect();
            if strings.is_empty() {
                None
            } else {
                Some(strings)
            }
        }
        _ => None,
    }
}

/// Check if running in CI environment.
fn is_ci() -> bool {
    std::env::var("CI").is_ok() || std::env::var("GITHUB_ACTIONS").is_ok()
}

/// Get the current operating system name.
fn current_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_run_config_skip() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            skip: true
            "#,
        )
        .unwrap();

        let config = RunConfig::from_yaml(&yaml).unwrap();
        assert!(config.skip.is_some());
    }

    #[test]
    fn test_parse_run_config_skip_with_message() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            skip: "needs special setup"
            "#,
        )
        .unwrap();

        let config = RunConfig::from_yaml(&yaml).unwrap();
        assert_eq!(config.skip, Some("needs special setup".to_string()));
    }

    #[test]
    fn test_parse_run_config_requires_scalar() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            requires: jupyter
            "#,
        )
        .unwrap();

        let config = RunConfig::from_yaml(&yaml).unwrap();
        assert_eq!(config.requires, vec!["jupyter".to_string()]);
    }

    #[test]
    fn test_parse_run_config_requires_array() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            requires: [jupyter, knitr]
            "#,
        )
        .unwrap();

        let config = RunConfig::from_yaml(&yaml).unwrap();
        assert_eq!(
            config.requires,
            vec!["jupyter".to_string(), "knitr".to_string()]
        );
    }

    #[test]
    fn test_parse_run_config_requires_default_empty() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            skip: false
            "#,
        )
        .unwrap();

        let config = RunConfig::from_yaml(&yaml).unwrap();
        assert!(config.requires.is_empty());
    }

    #[test]
    fn test_parse_run_config_os() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            os: [darwin, linux]
            "#,
        )
        .unwrap();

        let config = RunConfig::from_yaml(&yaml).unwrap();
        assert_eq!(
            config.os,
            Some(vec!["darwin".to_string(), "linux".to_string()])
        );
    }

    #[test]
    fn test_parse_ensure_file_regex_matches() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            - ["pattern1", "pattern2"]
            - ["noMatch"]
            "#,
        )
        .unwrap();

        let assertion = parse_ensure_file_regex_matches(&yaml).unwrap();
        assert_eq!(assertion.matches.len(), 2);
        assert_eq!(assertion.no_matches.len(), 1);
    }

    #[test]
    fn test_unknown_assertion_fails() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  unknownAssertion: true
            "#,
        )
        .unwrap();

        let result = parse_test_specs(&yaml, std::path::Path::new("test.qmd"));
        assert!(result.is_err());
        let err = format!("{:#}", result.unwrap_err());
        assert!(
            err.contains("Unknown assertion type") && err.contains("unknownAssertion"),
            "Expected error about unknown assertion, got: {}",
            err
        );
    }

    #[test]
    fn test_typst_and_pdf_regex_assertions_parse_and_compose_with_run_skip() {
        let yaml: Value = serde_yaml::from_str(
            r##"
            _quarto:
              tests:
                run:
                  skip: "chapter is covered by the book render"
                typst:
                  ensureTypstFileRegexMatches:
                    - ["#figure", "#set page"]
                    - ["#forbidden"]
                  ensurePdfRegexMatches:
                    - ["Chapter One"]
                    - ["Forbidden text"]
            "##,
        )
        .unwrap();

        let (run_config, specs) =
            parse_test_specs(&yaml, std::path::Path::new("chapters/chapter-one.qmd")).unwrap();

        let run_config = run_config.expect("run configuration should be parsed");
        assert_eq!(
            run_config.should_skip(),
            Some("chapter is covered by the book render".to_string())
        );
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].format, "typst");
        assert_eq!(specs[0].assertions.len(), 2);
        assert_eq!(specs[0].assertions[0].name(), "ensureTypstFileRegexMatches");
        assert_eq!(specs[0].assertions[1].name(), "ensurePdfRegexMatches");
    }

    #[test]
    fn test_ensure_pdf_metadata_parsed() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                typst:
                  ensurePdfMetadata:
                    title: "Test Document"
                    author: "Alice Smith"
                    keywords:
                      - quarto
                      - typst
                      - testing
                    creator: "Typst"
            "#,
        )
        .unwrap();

        let (_run_config, specs) =
            parse_test_specs(&yaml, std::path::Path::new("doc.qmd")).unwrap();

        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].assertions.len(), 1);
        assert_eq!(specs[0].assertions[0].name(), "ensurePdfMetadata");
    }

    #[test]
    fn test_ensure_pdf_metadata_rejects_unknown_key() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                typst:
                  ensurePdfMetadata:
                    subject: "Not supported yet"
            "#,
        )
        .unwrap();

        let err = parse_test_specs(&yaml, std::path::Path::new("doc.qmd")).unwrap_err();
        assert!(format!("{err:#}").contains("Unknown ensurePdfMetadata key"));
    }

    #[test]
    fn extension_format_key_is_preserved_for_typst_assertions() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                orange-book-typst:
                  ensureTypstFileRegexMatches:
                    - ["LOCAL-OVERRIDE-MARKER"]
            "#,
        )
        .unwrap();

        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("index.qmd")).unwrap();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].format, "orange-book-typst");
        assert_eq!(specs[0].assertions.len(), 1);
        assert_eq!(specs[0].assertions[0].name(), "ensureTypstFileRegexMatches");
    }

    #[test]
    fn test_pdf_text_positions_parses_both_assertion_arrays_and_ignored_page() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                typst:
                  ensurePdfTextPositions:
                    -
                      - subject: { text: "MAIN", role: P, edge: left, granularity: Div }
                        relation: rightOf
                        object: { text: "NOTE", role: P, page: 1 }
                        page: 1
                    -
                      - subject: "DECORATION"
                        relation: below
                        object: { role: Page, page: 1 }
            "#,
        )
        .unwrap();
        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("fixture.qmd")).unwrap();
        assert_eq!(specs[0].assertions.len(), 1);
        assert_eq!(specs[0].assertions[0].name(), "ensurePdfTextPositions");

        let without_negative: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                typst:
                  ensurePdfTextPositions:
                    -
                      - subject: { text: "X", role: P }
                        relation: above
                        object: { text: "Y", role: P }
            "#,
        )
        .unwrap();
        let (_, specs2) =
            parse_test_specs(&without_negative, std::path::Path::new("fixture.qmd")).unwrap();
        assert_eq!(specs2[0].assertions.len(), 1);
    }

    #[test]
    fn test_dom_parity_key_is_accepted_and_recorded() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  noErrors: true
                  dom-parity: true
            "#,
        )
        .unwrap();

        let (_run, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();
        let html = specs
            .iter()
            .find(|s| s.format == "html")
            .expect("html spec");
        assert!(html.dom_parity, "dom-parity: true must be recorded");
        // Only noErrors produced an assertion; dom-parity is not one.
        assert_eq!(html.assertions.len(), 1);
    }

    #[test]
    fn test_dom_parity_defaults_false_and_rejects_non_bool() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  noErrors: true
            "#,
        )
        .unwrap();
        let (_run, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();
        assert!(!specs[0].dom_parity);

        let bad: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  dom-parity: "yes"
            "#,
        )
        .unwrap();
        let err = format!(
            "{:#}",
            parse_test_specs(&bad, std::path::Path::new("test.qmd")).unwrap_err()
        );
        assert!(err.contains("dom-parity must be a boolean"), "got: {err}");
    }

    #[test]
    fn test_file_exists_output_path() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  noErrors: true
                  fileExists:
                    outputPath: "test.html"
            "#,
        )
        .unwrap();

        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();
        assert_eq!(specs.len(), 1);
        // noErrors + fileExists = 2 assertions
        assert_eq!(specs[0].assertions.len(), 2);
        assert_eq!(specs[0].assertions[1].name(), "fileExists");
    }

    #[test]
    fn test_file_exists_support_path() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  noErrors: true
                  fileExists:
                    supportPath: "styles.css"
            "#,
        )
        .unwrap();

        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].assertions.len(), 2);
        assert_eq!(specs[0].assertions[1].name(), "fileExists");
    }

    #[test]
    fn test_file_exists_both_paths() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  noErrors: true
                  fileExists:
                    outputPath: "test.html"
                    supportPath: "styles.css"
            "#,
        )
        .unwrap();

        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();
        assert_eq!(specs.len(), 1);
        // noErrors + 2 fileExists = 3 assertions
        assert_eq!(specs[0].assertions.len(), 3);
    }

    #[test]
    fn test_prints_message_single() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  shouldError: default
                  printsMessage:
                    level: ERROR
                    regex: "test error"
            "#,
        )
        .unwrap();

        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();
        assert_eq!(specs.len(), 1);
        // shouldError + printsMessage = 2 assertions
        assert_eq!(specs[0].assertions.len(), 2);
    }

    #[test]
    fn test_prints_message_array() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  shouldError: default
                  printsMessage:
                    - level: ERROR
                      regex: "first error"
                    - level: WARN
                      regex: "a warning"
            "#,
        )
        .unwrap();

        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();
        assert_eq!(specs.len(), 1);
        // shouldError + 2 printsMessage = 3 assertions
        assert_eq!(specs[0].assertions.len(), 3);
    }

    #[test]
    fn test_ensure_html_elements_parsed() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  noErrors: true
                  ensureHtmlElements:
                    - ["nav#TOC"]
            "#,
        )
        .unwrap();

        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();
        assert_eq!(specs.len(), 1);
        // noErrors + ensureHtmlElements
        assert_eq!(specs[0].assertions.len(), 2);
        assert_eq!(specs[0].assertions[1].name(), "ensureHtmlElements");
    }

    #[test]
    fn test_parse_ensure_file_regex_matches_empty_no_matches() {
        let yaml: Value = serde_yaml::from_str(
            r#"
            - ["pattern1"]
            - []
            "#,
        )
        .unwrap();

        let assertion = parse_ensure_file_regex_matches(&yaml).unwrap();
        assert_eq!(assertion.matches.len(), 1);
        assert_eq!(assertion.no_matches.len(), 0);
    }

    fn specs_of(yaml: &str) -> Result<Vec<TestSpec>> {
        let metadata: Value = serde_yaml::from_str(yaml).unwrap();
        parse_test_specs(&metadata, Path::new("doc.qmd")).map(|(_, specs)| specs)
    }

    #[test]
    fn latex_file_regex_requires_keep_tex() {
        let yaml = r#"
format: pdf
_quarto:
  tests:
    pdf:
      ensureLatexFileRegexMatches:
        - ['\\section']
        - []
"#;
        let err = format!("{:#}", specs_of(yaml).unwrap_err());
        assert!(
            err.contains("requires setting 'keep-tex: true'"),
            "got: {err}"
        );
    }

    #[test]
    fn latex_file_regex_accepts_keep_tex_in_format_or_top_level() {
        for head in [
            "format:\n  pdf:\n    keep-tex: true",
            "keep-tex: true\nformat: pdf",
        ] {
            let yaml = format!(
                "{head}\n_quarto:\n  tests:\n    pdf:\n      ensureLatexFileRegexMatches:\n        - ['x']\n        - []\n"
            );
            let specs = specs_of(&yaml).unwrap();
            assert_eq!(specs[0].assertions[0].name(), "ensureLatexFileRegexMatches");
        }
    }

    #[test]
    fn format_variant_keys_are_kept_verbatim_one_spec_per_key() {
        let yaml = r#"
format: latex
_quarto:
  tests:
    latex-smart:
      noErrors: default
    latex+without:
      noErrors: default
    beamer-smart:
      noErrors: default
    beamer+without:
      noErrors: default
"#;
        let specs = specs_of(yaml).unwrap();
        let keys: Vec<_> = specs.iter().map(|s| s.format.as_str()).collect();
        assert_eq!(
            keys,
            [
                "latex-smart",
                "latex+without",
                "beamer-smart",
                "beamer+without"
            ]
        );
        let base: Vec<_> = specs.iter().map(|s| s.base_format()).collect();
        assert_eq!(base, ["latex", "latex", "beamer", "beamer"]);
        let needs: Vec<_> = specs.iter().map(|s| s.needs_tex()).collect();
        assert_eq!(needs, [false, false, true, true]);
    }

    #[test]
    fn expect_fail_is_per_key_and_needs_a_plan_or_decision_reason() {
        let yaml = r#"
_quarto:
  tests:
    latex:
      expect-fail: "plan 4.2: float hold"
      noErrors: default
    typst:
      noErrors: default
    pdf:
      expect-fail: "D2: verapdf is deferred"
    context:
      expect-fail: "bd-qnylgu69: the brand shortcode"
"#;
        let specs = specs_of(yaml).unwrap();
        assert_eq!(
            specs[0].expect_fail.as_deref(),
            Some("plan 4.2: float hold")
        );
        assert_eq!(specs[1].expect_fail, None);
        assert_eq!(
            specs[2].expect_fail.as_deref(),
            Some("D2: verapdf is deferred")
        );
        assert_eq!(
            specs[3].expect_fail.as_deref(),
            Some("bd-qnylgu69: the brand shortcode")
        );

        for bad in [
            "\"later\"",
            "\"plan : x\"",
            "\"Dx: y\"",
            "\"bd-: z\"",
            "true",
        ] {
            let yaml = format!("_quarto:\n  tests:\n    latex:\n      expect-fail: {bad}\n");
            assert!(specs_of(&yaml).is_err(), "{bad} must be rejected");
        }
    }

    #[test]
    fn polarity_counts_follow_the_kind_table() {
        use crate::assertions::{NoErrorsOrWarnings, Polarity};

        let yaml: Value = serde_yaml::from_str(
            r#"
            keep-tex: true
            _quarto:
              tests:
                html:
                  ensureHtmlElements:
                    - ["a", "b"]
                    - ["c"]
                  ensureFileRegexMatches:
                    - ["a", "b"]
                    - ["c"]
                  ensureTypstFileRegexMatches:
                    - ["a", "b"]
                    - ["c"]
                  ensureLatexFileRegexMatches:
                    - ["a", "b"]
                    - ["c"]
                  ensurePdfRegexMatches:
                    - ["a", "b"]
                    - ["c"]
                  ensureCssRegexMatches:
                    - ["a", "b"]
                    - ["c"]
                  ensurePdfTextPositions:
                    -
                      - subject: { text: "X", role: P }
                        relation: above
                        object: { text: "Y", role: P }
                    -
                      - subject: { text: "Z", role: P }
                        relation: below
                        object: { text: "Y", role: P }
                      - subject: { text: "W", role: P }
                  ensurePdfMetadata:
                    title: ""
                    keywords: ["k1", "k2"]
                  printsMessage:
                    - { level: WARN, regex: "w" }
                    - { level: WARN, regex: "w", negate: true }
                  fileExists:
                    outputPath: "out.html"
                    supportPath: "style.css"
                  folderExists: "dir"
                  pathDoesNotExist: "gone"
                  shouldError: default
                  noErrors: true
                  noErrorsOrWarnings: true
            "#,
        )
        .unwrap();
        let (_, specs) = parse_test_specs(&yaml, std::path::Path::new("test.qmd")).unwrap();

        let actual: Vec<(&str, usize, usize)> = specs[0]
            .assertions
            .iter()
            .map(|a| {
                let p = a.polarity();
                (a.name(), p.positive, p.negative)
            })
            .collect();
        assert_eq!(
            actual,
            vec![
                ("ensureHtmlElements", 2, 1),
                ("ensureFileRegexMatches", 2, 1),
                ("ensureTypstFileRegexMatches", 2, 1),
                ("ensureLatexFileRegexMatches", 2, 1),
                ("ensurePdfRegexMatches", 2, 1),
                ("ensureCssRegexMatches", 2, 1),
                ("ensurePdfTextPositions", 2, 1),
                ("ensurePdfMetadata", 2, 0),
                ("printsMessage", 1, 0),
                ("printsMessage", 0, 1),
                ("fileExists", 1, 0),
                ("fileExists", 1, 0),
                ("folderExists", 1, 0),
                ("pathDoesNotExist", 0, 1),
                ("shouldError", 1, 0),
                ("noErrors", 0, 0),
                ("noErrorsOrWarnings", 0, 0),
            ]
        );

        assert_eq!(
            NoErrorsOrWarnings::new().polarity(),
            Polarity {
                positive: 0,
                negative: 0
            }
        );
    }

    fn tolerant(yaml: &str) -> Result<(Option<RunConfig>, Vec<TestSpec>)> {
        let value: Value = serde_yaml::from_str(yaml).unwrap();
        parse_test_specs_with(&value, std::path::Path::new("t.qmd"), ParseMode::Tolerant)
    }

    #[test]
    fn tolerant_parse_records_unknown_kinds_and_keeps_known_ones() {
        let (_, specs) = tolerant(
            r#"
            _quarto:
              tests:
                html:
                  ensureHtmlElementCount: 3
                  ensureFileRegexMatches:
                    - ["a"]
                  noErrors: true
            "#,
        )
        .unwrap();
        assert_eq!(specs[0].unsupported, vec!["ensureHtmlElementCount"]);
        assert_eq!(specs[0].assertions.len(), 2);
        assert!(!specs[0].check_warnings);
    }

    #[test]
    fn tolerant_parse_keeps_the_implicit_default() {
        let (_, specs) = tolerant(
            r#"
            _quarto:
              tests:
                html:
                  ensureDocxXpath: x
            "#,
        )
        .unwrap();
        assert_eq!(specs[0].unsupported, vec!["ensureDocxXpath"]);
        assert!(specs[0].check_warnings);
        assert!(specs[0].assertions.is_empty());
    }

    #[test]
    fn tolerant_parse_still_rejects_a_malformed_known_kind() {
        let err = tolerant(
            r#"
            _quarto:
              tests:
                html:
                  ensureHtmlElementCount: 3
                  folderExists: 3
            "#,
        )
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("folderExists must be a string path"),
            "got: {err:#}"
        );
    }

    #[test]
    fn strict_parse_still_rejects_unknown_kinds() {
        let value: Value = serde_yaml::from_str(
            r#"
            _quarto:
              tests:
                html:
                  ensureHtmlElementCount: 3
            "#,
        )
        .unwrap();
        let err = parse_test_specs(&value, std::path::Path::new("t.qmd")).unwrap_err();
        assert!(
            format!("{err:#}").contains("Unknown assertion type: 'ensureHtmlElementCount'"),
            "got: {err:#}"
        );
    }
}
