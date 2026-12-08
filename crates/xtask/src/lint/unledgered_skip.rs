//! Lint rule: a TeX, knitr, or jupyter test must not skip silently.
//!
//! A test that cannot run because a precondition is missing records the skip in the skip ledger
//! (`quarto_test::skip_tex`, `skip_allowed`, `tex_gate_or_skip`), so CI can fail on a skip its
//! allowlist does not permit (`cargo xtask check-skip-ledger`). The old pattern printed a line
//! and returned, which CI could not see:
//!
//! ```ignore
//! eprintln!("SKIP: knitr not available");   // flagged
//! return;
//! ```
//!
//! ## What this rule flags
//!
//! An `eprintln!` whose first string literal starts with `skip` (any case: `SKIP`, `skipped`,
//! `Skipping`) and whose statement is followed directly by `return;`, `return Ok(())`,
//! `return None`, `return false`, or `continue;`. The call may span lines.
//!
//! ## Scope
//!
//! The skip message (the first string literal) must also name a TeX, knitr, jupyter, or R tool
//! (`tex`, `knitr`, `jupyter`, `kernel`, `Rscript`, `R`, `pandoc`, `ghostscript`, `gs`, `rsvg`,
//! `biber`, `tectonic`, or `network`), so a marimo, julia, node, or typst skip in the same file
//! is left alone.
//!
//! Test files only (a path with a `tests` component), and of those only the TeX, knitr, and
//! jupyter ones: a file name containing `tex_`, `knitr`, or `jupyter`, a `tex_goldens`
//! directory, or a file that refers to a TeX gate or a knitr or jupyter probe (`tex_gate`,
//! `TexGate`, `knitr_available`, `jupyter_available`, `python_kernel_available`,
//! `require_kernel`, `rscript_available`). A file that merely calls `skip_tex` or
//! `skip_allowed` is not pulled in, or a typst or marimo skip beside one would be flagged. The pattern appears at
//! hundreds of unrelated sites ("Skipping test:" 84 times, `SKIP: node` 55, `SKIP: julia` 9,
//! `SKIP: uv` 8); a workspace-wide rule would be noise.
//!
//! ## Suppressing a legitimate site
//!
//! ```ignore
//! // lint:allow(unledgered-skip) — reason
//! eprintln!("skipped: ...");
//! return;
//! ```
//!
//! on the line above, or on the `eprintln!` line.

use std::path::Path;

use anyhow::Result;

use super::Violation;

const RULE_NAME: &str = "unledgered-skip";

/// Check a file for a silent skip.
pub fn check(path: &Path, content: &str) -> Result<Vec<Violation>> {
    if !in_scope(path, content) {
        return Ok(Vec::new());
    }
    // A Windows checkout has CRLF. Without this, the message regex's `\\.` matches the `\r` of a
    // string continuation, so a multi-line message is flagged on Windows and not elsewhere.
    let content = &content.replace("\r\n", "\n");
    let re = regex::Regex::new(
        r#"(?i)eprintln!\(\s*"skip(?:[^"\\]|\\.)*"[^;]*;\s*(?:return\s*(?:;|Ok\(\(\)\)|None|false)|continue\s*;)"#,
    )?;
    let lines: Vec<&str> = content.lines().collect();
    let mut out = Vec::new();
    let tool = regex::Regex::new(
        r"(?i)tex|knitr|jupyter|kernel|rscript|\bR\b|pandoc|ghostscript|\bgs\b|rsvg|biber|tectonic|network",
    )?;
    for m in re.find_iter(content) {
        if !tool.is_match(first_literal(m.as_str())) {
            continue;
        }
        let line = content[..m.start()].matches('\n').count() + 1;
        let same = lines.get(line - 1).copied().unwrap_or("");
        let above = if line >= 2 { lines[line - 2] } else { "" };
        let allow = format!("lint:allow({RULE_NAME})");
        if same.contains(&allow) || above.contains(&allow) {
            continue;
        }
        out.push(Violation {
            file: path.to_path_buf(),
            line,
            column: 1,
            rule: RULE_NAME,
            message: "a skip is printed and returned, so CI cannot see it".into(),
            suggestion: Some(
                "call quarto_test::skip_tex(<gate>, <reason>) (a precondition CI must satisfy) \
                 or skip_allowed (a tool CI does not provide), or quarto_test::tex_gate_or_skip"
                    .into(),
            ),
        });
    }
    Ok(out)
}

/// The text of the first string literal in an `eprintln!(...)` match.
fn first_literal(call: &str) -> &str {
    let start = call.find('"').map_or(0, |i| i + 1);
    let end = call[start..].find('"').map_or(call.len(), |i| start + i);
    let literal = &call[start..end];
    // Sites end the reason with " — <test name>"; the test name is not the reason.
    literal.split(" — ").next().unwrap_or(literal)
}

/// Whether `path` is a TeX, knitr, or jupyter test file (see the module docs).
fn in_scope(path: &Path, content: &str) -> bool {
    let is_test = path.components().any(|c| c.as_os_str() == "tests");
    if !is_test {
        return false;
    }
    let by_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.contains("tex_") || n.contains("knitr") || n.contains("jupyter"))
        || path.components().any(|c| c.as_os_str() == "tex_goldens");
    by_name
        || [
            "tex_gate",
            "TexGate",
            "knitr_available",
            "jupyter_available",
            "python_kernel_available",
            "require_kernel",
            "rscript_available",
        ]
        .iter()
        .any(|m| content.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn lint(path: &str, src: &str) -> Vec<Violation> {
        check(&PathBuf::from(path), src).unwrap()
    }

    const KNITR: &str = "crates/quarto-core/tests/integration/knitr_display_fence.rs";

    #[test]
    fn flags_a_print_then_return() {
        let src = "fn t() {\n    if !ok() {\n        eprintln!(\"SKIP: knitr not available\");\n        return;\n    }\n}\n";
        let v = lint(KNITR, src);
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!(v[0].line, 3);
        assert_eq!(v[0].rule, RULE_NAME);
    }

    #[test]
    fn flags_every_message_case_and_every_early_exit() {
        for (msg, exit) in [
            ("skipped: no jupyter", "return;"),
            ("Skipping knitr", "return Ok(());"),
            ("SKIPPED (TeX gate): x", "return None;"),
            ("skip: no Rscript", "return false;"),
            ("skipping: pandoc missing", "continue;"),
        ] {
            let src = format!("fn t() {{\n    eprintln!(\"{msg}\");\n    {exit}\n}}\n");
            assert_eq!(lint(KNITR, &src).len(), 1, "{msg} / {exit}");
        }
    }

    #[test]
    fn flags_a_call_spanning_lines_with_arguments() {
        let src = "fn t() {\n    eprintln!(\n        \"SKIP: no Rscript — {}\",\n        name\n    );\n    return;\n}\n";
        assert_eq!(lint(KNITR, src).len(), 1);
    }

    #[test]
    fn a_semicolon_inside_the_message_does_not_hide_the_site() {
        let src = "fn t() {\n    eprintln!(\"skipped: knitr; b\");\n    return;\n}\n";
        assert_eq!(lint(KNITR, src).len(), 1);
    }

    #[test]
    fn does_not_flag_a_print_that_does_not_exit() {
        let src = "fn t() {\n    eprintln!(\"skipping the slow part\");\n    work();\n}\n";
        assert!(lint(KNITR, src).is_empty());
    }

    #[test]
    fn crlf_line_endings_give_the_same_verdict_as_lf() {
        // A Windows checkout has CRLF. The message regex's `\\.` must not treat the `\r` of a
        // string continuation (`\` at the end of a line) as the escaped character, or a
        // multi-line message is flagged only on Windows.
        let lf =
            "fn t() {\n    eprintln!(\"SKIP: no Rscript \\\n         here\");\n    return;\n}\n";
        let crlf = lf.replace('\n', "\r\n");
        assert_eq!(lint(KNITR, lf).len(), lint(KNITR, &crlf).len());
    }

    #[test]
    fn does_not_flag_a_message_that_is_not_a_skip() {
        let src = "fn t() {\n    eprintln!(\"note: x\");\n    return;\n}\n";
        assert!(lint(KNITR, src).is_empty());
    }

    #[test]
    fn does_not_flag_the_converted_form() {
        let src =
            "fn t() {\n    quarto_test::skip_allowed(\"r-knitr\", \"no R\");\n    return;\n}\n";
        assert!(lint(KNITR, src).is_empty());
    }

    #[test]
    fn scope_covers_tex_knitr_and_jupyter_test_files() {
        let src = "fn t() {\n    eprintln!(\"SKIP: knitr\");\n    return;\n}\n";
        for p in [
            "crates/quarto/tests/integration/tex_matrix.rs",
            "crates/quarto-core/tests/integration/tex_goldens/corpus.rs",
            "crates/quarto-core/tests/integration/jupyter_latex_setup.rs",
            "crates/quarto-core/tests/integration/knitr_label_reinject.rs",
        ] {
            assert_eq!(lint(p, src).len(), 1, "{p}");
        }
    }

    #[test]
    fn scope_covers_a_file_that_uses_the_gate_helpers() {
        let src = "fn t() {\n    if !jupyter_available() {}\n    eprintln!(\"skipping: no jupyter\");\n    return;\n}\n";
        assert_eq!(
            lint("crates/quarto/tests/integration/preview_static_e2e.rs", src).len(),
            1
        );
    }

    #[test]
    fn a_skip_of_another_tool_in_an_in_scope_file_is_not_flagged() {
        // marimo, julia and typst gates are not TeX, knitr, or jupyter gates, even when the file
        // that holds them also has a knitr probe.
        for msg in [
            "SKIP: node not found",
            "SKIP: uv not on PATH",
            "SKIP: julia not available",
            "skipping: no typst binary",
            "SKIP: node not found — sc16_e2e_marimo_knitr_coexistence",
        ] {
            let src = format!("fn t() {{\n    eprintln!(\"{msg}\");\n    return;\n}}\n");
            assert!(lint(KNITR, &src).is_empty(), "{msg}");
        }
    }

    #[test]
    fn scope_excludes_unrelated_tests_and_non_test_code() {
        let src = "fn t() {\n    eprintln!(\"Skipping test: node\");\n    return;\n}\n";
        assert!(lint("crates/quarto/tests/integration/other_feature.rs", src).is_empty());
        assert!(lint("crates/quarto-core/src/tex_matrix.rs", src).is_empty());
    }

    #[test]
    fn an_allow_comment_on_the_line_above_or_the_same_line_suppresses() {
        let above = "fn t() {\n    // lint:allow(unledgered-skip) — reason\n    eprintln!(\"SKIP: knitr\");\n    return;\n}\n";
        assert!(lint(KNITR, above).is_empty());
        let same = "fn t() {\n    eprintln!(\"SKIP: knitr\"); // lint:allow(unledgered-skip) — reason\n    return;\n}\n";
        assert!(lint(KNITR, same).is_empty());
    }
}
