/*
 * quarto-test/src/assertions/latex_file_regex.rs
 *
 * Kept LaTeX source regex matching assertion.
 */

//! `ensureLatexFileRegexMatches` assertion implementation.
//!
//! Quarto 1 reads the kept `.tex` of a compiled render with this predicate
//! (`tests/verify.ts`, `ensureLatexFileRegexMatches`). For a `pdf` render the
//! output is the `.pdf` and the `.tex` is its sibling, so this assertion reads
//! `<output stem>.tex`. For a `format: latex` render `ensureFileRegexMatches`
//! already reads the `.tex`.
//!
//! **Regex dialect.** Quarto 1 compiles each string as a JavaScript `RegExp`
//! with the `m` flag. Here the patterns are Rust `regex` patterns with `(?m)`
//! (see `regex_patterns.rs`): no lookaround and no backreferences. A ported
//! document uses only the subset the two dialects share.

use std::fs;

use anyhow::{Context, Result, bail};
use regex::Regex;

use super::regex_patterns::{compile_patterns, verify_patterns};
use super::{Assertion, Polarity, VerifyContext};

/// Assertion that verifies the kept LaTeX intermediate against regex patterns.
#[derive(Debug)]
pub struct EnsureLatexFileRegexMatches {
    /// Patterns that must match in the LaTeX source.
    pub matches: Vec<Regex>,
    /// Patterns that must NOT match in the LaTeX source.
    pub no_matches: Vec<Regex>,
    match_patterns: Vec<String>,
    no_match_patterns: Vec<String>,
}

impl EnsureLatexFileRegexMatches {
    /// Create an assertion from required and forbidden pattern strings.
    pub fn new(matches: Vec<String>, no_matches: Vec<String>) -> Result<Self> {
        let (compiled_matches, compiled_no_matches) = compile_patterns(&matches, &no_matches)?;
        Ok(Self {
            matches: compiled_matches,
            no_matches: compiled_no_matches,
            match_patterns: matches,
            no_match_patterns: no_matches,
        })
    }
}

impl Assertion for EnsureLatexFileRegexMatches {
    fn name(&self) -> &str {
        "ensureLatexFileRegexMatches"
    }

    fn polarity(&self) -> Polarity {
        Polarity {
            positive: self.match_patterns.len(),
            negative: self.no_match_patterns.len(),
        }
    }

    fn verify(&self, context: &VerifyContext) -> Result<()> {
        if let Some(err) = &context.render_error {
            bail!("Cannot check LaTeX source patterns: rendering failed with: {err}");
        }

        let tex_path = context.output_path.with_extension("tex");
        if !tex_path.is_file() {
            bail!(
                "Cannot check LaTeX source patterns: expected intermediate file {} is missing; set keep-tex: true in the document metadata",
                tex_path.display()
            );
        }
        let content = fs::read_to_string(&tex_path).with_context(|| {
            format!(
                "failed to read LaTeX intermediate file: {}",
                tex_path.display()
            )
        })?;

        verify_patterns(
            &content,
            &self.matches,
            &self.no_matches,
            &self.match_patterns,
            &self.no_match_patterns,
            &tex_path.display().to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn create_tex_fixture(tex: &str) -> (TempDir, VerifyContext) {
        let dir = TempDir::new().unwrap();
        let input_path = dir.path().join("input.qmd");
        fs::write(&input_path, "---\nkeep-tex: true\n---\n\n# Chapter One\n").unwrap();
        fs::write(dir.path().join("output.tex"), tex).unwrap();
        let context = VerifyContext {
            output_path: dir.path().join("output.pdf"),
            input_path,
            format: "pdf".to_string(),
            render_error: None,
            messages: vec![],
        };
        (dir, context)
    }

    #[test]
    fn reads_the_tex_beside_a_pdf_output_and_matches_patterns() {
        let (_dir, context) = create_tex_fixture("\\section{Chapter One}\n");
        let assertion = EnsureLatexFileRegexMatches::new(
            vec![r"\\section\{Chapter One\}".to_string()],
            vec![r"\\chapter".to_string()],
        )
        .unwrap();

        assert!(assertion.verify(&context).is_ok());
    }

    #[test]
    fn multiline_flag_is_on() {
        let (_dir, context) = create_tex_fixture("\\begin{document}\n\\end{document}\n");
        let assertion =
            EnsureLatexFileRegexMatches::new(vec![r"^\\end\{document\}$".to_string()], vec![])
                .unwrap();

        assert!(assertion.verify(&context).is_ok());
    }

    #[test]
    fn a_missing_tex_says_to_set_keep_tex() {
        let dir = TempDir::new().unwrap();
        let assertion =
            EnsureLatexFileRegexMatches::new(vec![r"\\section".to_string()], vec![]).unwrap();
        let context = VerifyContext {
            output_path: dir.path().join("output.pdf"),
            input_path: dir.path().join("input.qmd"),
            format: "pdf".to_string(),
            render_error: None,
            messages: vec![],
        };

        let error = assertion.verify(&context).unwrap_err();
        assert!(error.to_string().contains("keep-tex: true"), "{error}");
    }

    #[test]
    fn every_failure_is_collected() {
        let (_dir, context) = create_tex_fixture("\\chapter{One}\n");
        let assertion = EnsureLatexFileRegexMatches::new(
            vec!["MISSING_ONE".to_string(), "MISSING_TWO".to_string()],
            vec![r"\\chapter".to_string()],
        )
        .unwrap();

        let message = assertion.verify(&context).unwrap_err().to_string();
        assert!(message.contains("MISSING_ONE"), "{message}");
        assert!(message.contains("MISSING_TWO"), "{message}");
        assert!(message.contains("Illegal pattern found"), "{message}");
    }

    #[test]
    fn a_render_error_is_reported_as_cannot_check() {
        let (_dir, mut context) = create_tex_fixture("\\section{One}\n");
        context.render_error = Some("boom".to_string());
        let assertion =
            EnsureLatexFileRegexMatches::new(vec![r"\\section".to_string()], vec![]).unwrap();

        let message = assertion.verify(&context).unwrap_err().to_string();
        assert!(
            message.contains("Cannot check LaTeX source patterns"),
            "{message}"
        );
        assert!(message.contains("boom"), "{message}");
    }

    #[test]
    fn name_is_the_quarto_1_predicate() {
        let assertion = EnsureLatexFileRegexMatches::new(vec![], vec![]).unwrap();
        assert_eq!(assertion.name(), "ensureLatexFileRegexMatches");
    }
}
