/*
 * stage/stages/tex_compile/warnings.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.8b of the TeX output epic.
 */

//! Words what a user sees when a TeX build succeeds with warnings (D29).
//!
//! The crate finds the warnings and reports them as [`Diagnostics`]; this module owns the wording,
//! with Quarto 1's text as the starting point (`pdf.ts` at `v1.12.3`). The warnings are uncoded,
//! as typst's are. The order is fixed so tests and the preview diagnostics pane are stable: crate
//! warnings, accessibility, hyphenation, bibliography, max-runs, notices.

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use tinytex::Diagnostics;

/// What the wording needs beyond the crate's [`Diagnostics`].
pub struct WarningContext {
    /// The configured `latex-max-runs` (total engine runs).
    pub max_runs: u32,
    /// Whether the build removes the log and auxiliary files (`latex-clean` not false).
    pub clean: bool,
}

const KEEP_HINT: &str = "Set `latex-clean: false` to keep the log and auxiliary files.";

/// The warnings of a successful compile, in the fixed order.
pub fn success_warnings(diagnostics: &Diagnostics, ctx: &WarningContext) -> Vec<DiagnosticMessage> {
    let mut out = Vec::new();
    // A hint is only useful while the log is about to be removed.
    let warn = |title: &str, problem: String, hint: bool| {
        let mut b = DiagnosticMessageBuilder::warning(title).problem(problem);
        if hint && ctx.clean {
            b = b.add_hint(KEEP_HINT);
        }
        b.build()
    };

    for w in &diagnostics.warnings {
        out.push(warn("LaTeX warning", w.clone(), true));
    }

    let a = &diagnostics.accessibility;
    if !a.missing_alt_text.is_empty() {
        out.push(warn(
            "PDF accessibility warning",
            format!(
                "PDF accessibility: Missing alt text for image(s): {}. Add alt text using \
                 fig-alt in YAML or {{fig-alt=\"description\"}} on the image for PDF/UA \
                 compliance.",
                a.missing_alt_text.join(", ")
            ),
            false,
        ));
    }
    if a.missing_language {
        out.push(warn(
            "PDF accessibility warning",
            "PDF accessibility: Document language not set. Add 'lang: en' (or appropriate \
             language) to document metadata for PDF/UA compliance."
                .to_string(),
            false,
        ));
    }
    for w in &a.other_warnings {
        out.push(warn(
            "PDF accessibility warning",
            format!("PDF accessibility: {w}"),
            true,
        ));
    }

    if !diagnostics.missing_hyphenation.is_empty() {
        let files: Vec<String> = diagnostics
            .missing_hyphenation
            .iter()
            .map(|f| format!("'{f}'"))
            .collect();
        out.push(warn(
            "Missing hyphenation file",
            format!(
                "Possibly missing hyphenation file: {}. See more in logfile (by setting \
                 'latex-clean: false').",
                files.join(", ")
            ),
            false,
        ));
    }

    if let Some(why) = &diagnostics.bibliography_failed {
        let first = why.lines().next().unwrap_or_default();
        out.push(warn(
            "The bibliography tool failed",
            format!("{first} The PDF was built, but citations may be unresolved."),
            true,
        ));
    }

    if diagnostics.max_runs_reached {
        out.push(warn(
            "The TeX engine reached its run limit",
            format!("maximum number of runs ({}) reached", ctx.max_runs),
            true,
        ));
    }

    for n in &diagnostics.notices {
        out.push(warn("TeX notice", n.clone(), false));
    }
    out
}

#[cfg(test)]
mod tests;
