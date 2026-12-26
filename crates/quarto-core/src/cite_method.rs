/*
 * cite_method.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * One function for Quarto 1's `citeMethod()` (plan 5.2 of the format
 * extensions epic).
 */

//! Quarto 1's `citeMethod()` (`src/command/render/filters.ts` at 99.9.9) and
//! `pdfEngine()`, written once.
//!
//! [`cite_method`] reads the merged metadata after the writer's defaults and
//! answers which citation method the render uses: `citeproc`, `natbib`,
//! `biblatex`, or none. [`pdf_engine`] answers the `pdf-engine` in effect.
//! Extension and user Lua filters read both through
//! `quarto.doc.cite_method()` and `quarto.doc.pdf_engine()`.

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_pandoc_types::ConfigValue;

use crate::format::{Format, FormatIdentifier};
use crate::tex_dispatch::DEFAULT_PDF_ENGINE;

/// A citation method, in Quarto 1's spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiteMethod {
    /// Pandoc's citeproc (q2's own citeproc stage).
    Citeproc,
    /// LaTeX `natbib` (`cite-method: natbib`).
    Natbib,
    /// LaTeX `biblatex` (`cite-method: biblatex`).
    Biblatex,
}

impl CiteMethod {
    /// The value Quarto 1 hands to filters.
    pub fn as_str(&self) -> &'static str {
        match self {
            CiteMethod::Citeproc => "citeproc",
            CiteMethod::Natbib => "natbib",
            CiteMethod::Biblatex => "biblatex",
        }
    }
}

/// The `pdf-engine` Quarto 1 reports when neither the document nor the format
/// sets one (`pdfEngine()` in `filters.ts`).
pub const FALLBACK_PDF_ENGINE: &str = "pdflatex";

/// The writer's own default for `citeproc`, which merged metadata lacks:
/// Quarto 1's Typst registration sets `citeproc: false`
/// (`format/typst/format-typst.ts` line 67).
pub fn writer_citeproc_default(format: &Format) -> Option<bool> {
    (format.identifier == FormatIdentifier::Typst).then_some(false)
}

/// The citation method of a render, or `None` when there is none.
///
/// `writer_citeproc_default` is the writer's default for `citeproc` (see
/// [`writer_citeproc_default`]); an explicit `citeproc` in `meta` wins over
/// it. Errors, as Quarto 1 does for every format, when `citeproc` is true
/// together with an explicit `cite-method: natbib` or `biblatex`.
pub fn cite_method(
    meta: &ConfigValue,
    writer_citeproc_default: Option<bool>,
) -> Result<Option<CiteMethod>, DiagnosticMessage> {
    let citeproc = meta
        .get("citeproc")
        .and_then(|v| v.as_bool())
        .or(writer_citeproc_default);
    let engine = match meta
        .get("cite-method")
        .and_then(|v| v.as_plain_text())
        .as_deref()
    {
        Some("natbib") => Some(CiteMethod::Natbib),
        Some("biblatex") => Some(CiteMethod::Biblatex),
        _ => None,
    };
    // An explicit `citeproc: true` wins even with no bibliography (Q1 issue 2294).
    if citeproc == Some(true) {
        return match engine {
            Some(engine) => Err(conflict(engine)),
            None => Ok(Some(CiteMethod::Citeproc)),
        };
    }
    if meta.get("bibliography").is_none() && meta.get("references").is_none() {
        return Ok(None);
    }
    if engine.is_some() {
        return Ok(engine);
    }
    Ok((citeproc != Some(false)).then_some(CiteMethod::Citeproc))
}

/// The `pdf-engine` in effect: the merged metadata's, else the format's default.
///
/// The LaTeX formats build with [`DEFAULT_PDF_ENGINE`], but that default joins the
/// metadata only after user filters run, so it is applied here (GH #1714). Every
/// other format gets [`FALLBACK_PDF_ENGINE`].
pub fn pdf_engine(meta: &ConfigValue, format: &Format) -> String {
    meta.get("pdf-engine")
        .and_then(|v| v.as_plain_text())
        .unwrap_or_else(|| {
            match format.identifier {
                FormatIdentifier::Pdf | FormatIdentifier::Latex | FormatIdentifier::Beamer => {
                    DEFAULT_PDF_ENGINE
                }
                _ => FALLBACK_PDF_ENGINE,
            }
            .to_string()
        })
}

/// Quarto 1's validation error: `citeproc: true` together with an explicit
/// bibliography engine.
pub fn conflict(engine: CiteMethod) -> DiagnosticMessage {
    let engine = engine.as_str();
    DiagnosticMessageBuilder::error("Conflicting citation settings")
        .problem(format!(
            "The bibliography engine '{engine}' was set when 'citeproc' was also explicitly requested."
        ))
        .add_hint("Remove `citeproc: true` or `cite-method`.")
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn meta(value: serde_json::Value) -> ConfigValue {
        crate::metadata_layers::json_to_config_value(&value)
    }

    fn method(value: serde_json::Value, default: Option<bool>) -> Option<&'static str> {
        cite_method(&meta(value), default)
            .expect("no conflict")
            .map(|m| m.as_str())
    }

    #[test]
    fn no_bibliography_gives_none() {
        assert_eq!(method(json!({}), None), None);
    }

    #[test]
    fn a_bibliography_alone_gives_citeproc() {
        assert_eq!(
            method(json!({"bibliography": "refs.bib"}), None),
            Some("citeproc")
        );
        assert_eq!(
            method(json!({"references": [{"id": "a"}]}), None),
            Some("citeproc")
        );
    }

    #[test]
    fn citeproc_true_alone_gives_citeproc() {
        assert_eq!(method(json!({"citeproc": true}), None), Some("citeproc"));
    }

    #[test]
    fn an_engine_with_a_bibliography_gives_the_engine() {
        for engine in ["natbib", "biblatex"] {
            assert_eq!(
                method(
                    json!({"bibliography": "r.bib", "cite-method": engine}),
                    None
                ),
                Some(engine)
            );
        }
    }

    #[test]
    fn an_engine_without_a_bibliography_gives_none() {
        assert_eq!(method(json!({"cite-method": "natbib"}), None), None);
    }

    #[test]
    fn citeproc_false_with_a_bibliography_gives_none() {
        assert_eq!(
            method(json!({"bibliography": "r.bib", "citeproc": false}), None),
            None
        );
    }

    #[test]
    fn the_writer_default_applies_unless_the_document_sets_citeproc() {
        let bib = json!({"bibliography": "r.bib"});
        assert_eq!(method(bib.clone(), Some(false)), None);
        assert_eq!(
            method(
                json!({"bibliography": "r.bib", "citeproc": true}),
                Some(false)
            ),
            Some("citeproc")
        );
        assert_eq!(
            method(json!({"citeproc": true}), Some(false)),
            Some("citeproc")
        );
    }

    #[test]
    fn typst_defaults_citeproc_false_and_others_do_not() {
        assert_eq!(writer_citeproc_default(&Format::pdf()), None);
        assert_eq!(writer_citeproc_default(&Format::html()), None);
        let typst = Format::from_format_string("typst").unwrap();
        assert_eq!(writer_citeproc_default(&typst), Some(false));
    }

    #[test]
    fn citeproc_true_with_an_explicit_engine_is_an_error() {
        for engine in ["natbib", "biblatex"] {
            let m = meta(json!({"citeproc": true, "cite-method": engine}));
            let err = cite_method(&m, None).expect_err(engine);
            assert_eq!(err.title, "Conflicting citation settings");
            assert!(
                err.problem.as_ref().unwrap().as_str().contains(engine),
                "{err:?}"
            );
        }
        // An explicit `cite-method: citeproc` is not an engine.
        let m = meta(json!({"citeproc": true, "cite-method": "citeproc"}));
        assert_eq!(cite_method(&m, None).unwrap(), Some(CiteMethod::Citeproc));
    }

    #[test]
    fn pdf_engine_is_the_metadata_value_or_the_format_default() {
        for (name, default) in [
            ("pdf", "lualatex"),
            ("latex", "lualatex"),
            ("beamer", "lualatex"),
            ("html", "pdflatex"),
            ("typst", "pdflatex"),
        ] {
            let format = Format::from_format_string(name).unwrap();
            assert_eq!(pdf_engine(&meta(json!({})), &format), default, "{name}");
            assert_eq!(
                pdf_engine(&meta(json!({"pdf-engine": "xelatex"})), &format),
                "xelatex",
                "{name}"
            );
        }
    }
}
