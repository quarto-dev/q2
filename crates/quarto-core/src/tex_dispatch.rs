//! The TeX dispatch: what a TeX-family document is and who builds it (decision D13).
//!
//! [`TexDispatch::resolve`] is a pure function of the format identifier and the early
//! settings. It takes no `Format`, no metadata and no I/O, so the browser-only hub's format
//! table, the preview server and the compile stage ask the same code (plan 2.2).

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

use crate::early::EarlySettings;
use crate::format::FormatIdentifier;

/// The artifact key of a TeX-family PDF (one key for every engine, D32).
pub const LATEX_PDF_KEY: &str = "latex-pdf";

/// The `pdf-engine` of a TeX-family format that sets none (the format default of D13).
pub const DEFAULT_PDF_ENGINE: &str = "lualatex";

/// Which TeX the document is written for. `External` (D13) is reserved and deferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexFamily {
    /// `pdflatex`, `xelatex`, `lualatex`, `latexmk` and `tectonic`.
    Latex,
    /// `context`.
    Context,
}

/// Who produces the PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexRoute {
    /// q2's own compile stage.
    Ours,
    /// Pandoc runs the engine (`latex-auto-mk: false`, D15).
    Pandoc,
    /// Nobody: the output stops at the TeX source.
    None,
}

/// The Pandoc writer of the intermediate file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexWriter {
    Latex,
    Beamer,
    Context,
}

impl TexWriter {
    /// The name `-t` takes, which is also the artifact key of the source file.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Latex => "latex",
            Self::Beamer => "beamer",
            Self::Context => "context",
        }
    }
}

/// The dispatch result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TexDispatch {
    pub family: TexFamily,
    pub route: TexRoute,
    pub writer: TexWriter,
    /// [`LATEX_PDF_KEY`] when a PDF is built, else the writer name (the source file).
    pub artifact_key: &'static str,
}

/// The `pdf-engine` values Quarto accepts (Quarto 1's `isLatexPdfEngine` set, plus
/// `tectonic` (D17) and `context` (D19)). Pandoc's `pdflatex-dev` and `lualatex-dev` are
/// not in it.
const LATEX_FAMILY_ENGINES: &[&str] = &["pdflatex", "xelatex", "lualatex", "latexmk", "tectonic"];
const CONTEXT_ENGINE: &str = "context";

/// The `'static` spelling of a `pdf-engine` name the dispatch accepts, or `None` for any other.
pub fn known_engine(name: &str) -> Option<&'static str> {
    LATEX_FAMILY_ENGINES
        .iter()
        .copied()
        .chain(std::iter::once(CONTEXT_ENGINE))
        .find(|known| *known == name)
}

/// Whether `id` is a TeX-family format.
pub fn is_tex_family(id: FormatIdentifier) -> bool {
    matches!(
        id,
        FormatIdentifier::Pdf
            | FormatIdentifier::Latex
            | FormatIdentifier::Beamer
            | FormatIdentifier::Context
    )
}

fn error(code: &str, title: &str, problem: String, hint: &str) -> DiagnosticMessage {
    DiagnosticMessageBuilder::error(title)
        .with_code(code)
        .problem(problem)
        .add_hint(hint)
        .build()
}

impl TexDispatch {
    /// Decide family, route, writer and artifact key for a TeX-family `format` (D13).
    ///
    /// Pure: no `Format`, no I/O, no merged metadata. The engine is `early.pdf_engine`, or
    /// the format default [`DEFAULT_PDF_ENGINE`]; `early.output_ext` defaults to the
    /// format's own extension (`pdf` for `pdf` and `beamer`). An unknown engine name is
    /// `tex` code 1 for every TeX format. A real engine of the wrong family (`context` for
    /// `beamer`, a LaTeX engine for `context`) is code 2. The `latex` format ignores the
    /// engine beyond its name, because it never builds a PDF. A non-TeX `format` is also
    /// code 2; callers test [`is_tex_family`] first.
    pub fn resolve(
        format: FormatIdentifier,
        early: &EarlySettings,
    ) -> Result<TexDispatch, DiagnosticMessage> {
        if !is_tex_family(format) {
            return Err(error(
                "Q-28-2",
                "Invalid format and engine combination",
                format!("`{format}` is not a TeX-family format."),
                "Use `pdf`, `latex`, `beamer` or `context` for TeX output.",
            ));
        }
        let engine = early.pdf_engine.as_deref();
        if let Some(name) = engine
            && name != CONTEXT_ENGINE
            && !LATEX_FAMILY_ENGINES.contains(&name)
        {
            return Err(error(
                "Q-28-1",
                "Unsupported PDF engine",
                format!("`pdf-engine: {name}` is not a TeX engine Quarto supports."),
                "Use `pdflatex`, `xelatex`, `lualatex`, `latexmk`, `tectonic` or `context`, \
                 an engine name rather than a path.",
            ));
        }
        let engine_is_context = engine == Some(CONTEXT_ENGINE);

        let family = match format {
            FormatIdentifier::Context => {
                if engine.is_some() && !engine_is_context {
                    return Err(wrong_family(format, engine.unwrap_or_default()));
                }
                TexFamily::Context
            }
            FormatIdentifier::Beamer => {
                if engine_is_context {
                    return Err(wrong_family(format, CONTEXT_ENGINE));
                }
                TexFamily::Latex
            }
            // `pdf` follows the engine; `latex` never builds a PDF, so its engine is moot.
            FormatIdentifier::Pdf if engine_is_context => TexFamily::Context,
            _ => TexFamily::Latex,
        };
        let writer = match (format, family) {
            (FormatIdentifier::Beamer, _) => TexWriter::Beamer,
            (_, TexFamily::Context) => TexWriter::Context,
            _ => TexWriter::Latex,
        };
        let builds_pdf = matches!(format, FormatIdentifier::Pdf | FormatIdentifier::Beamer)
            && early.output_ext.as_deref().is_none_or(|e| e == "pdf");
        let route = if !builds_pdf {
            TexRoute::None
        } else if family == TexFamily::Latex && early.latex_auto_mk == Some(false) {
            TexRoute::Pandoc
        } else {
            TexRoute::Ours
        };
        let artifact_key = if builds_pdf {
            LATEX_PDF_KEY
        } else {
            writer.as_str()
        };
        Ok(TexDispatch {
            family,
            route,
            writer,
            artifact_key,
        })
    }
}

fn wrong_family(format: FormatIdentifier, engine: &str) -> DiagnosticMessage {
    let hint = if format == FormatIdentifier::Context {
        "Use `pdf-engine: context`, or remove `pdf-engine`."
    } else {
        "Use a LaTeX engine (`pdflatex`, `xelatex`, `lualatex` or `latexmk`)."
    };
    error(
        "Q-28-2",
        "Invalid format and engine combination",
        format!("`pdf-engine: {engine}` cannot produce `{format}` output."),
        hint,
    )
}

/// The early-versus-merged mismatch rule (`tex` code 3; plan 6.5a calls it).
///
/// `early` is what the dispatch used; `merged_*` is what the fully merged metadata
/// explicitly sets (`None` when absent or when the value is an injected default, so the
/// default of plan 3.3 never counts). A value early did not set compares as its default
/// (`lualatex`, auto-mk on), so a merged value that equals the default is not a conflict.
pub fn check_engine_agreement(
    early: &EarlySettings,
    merged_engine: Option<&str>,
    merged_auto_mk: Option<bool>,
) -> Result<(), DiagnosticMessage> {
    let early_engine = early.pdf_engine.as_deref().unwrap_or(DEFAULT_PDF_ENGINE);
    let early_auto_mk = early.latex_auto_mk.unwrap_or(true);
    if let Some(merged) = merged_engine
        && merged != early_engine
    {
        return Err(error(
            "Q-28-3",
            "Engine settings disagree",
            format!(
                "`pdf-engine` is `{early_engine}` when read from the document and project, \
                 but `{merged}` in the merged metadata."
            ),
            "Set `pdf-engine` in the document or in `_quarto.yml` for the format, and remove \
             the conflicting value from the extension.",
        ));
    }
    if let Some(merged) = merged_auto_mk
        && merged != early_auto_mk
    {
        return Err(error(
            "Q-28-3",
            "Engine settings disagree",
            format!(
                "`latex-auto-mk` is `{early_auto_mk}` when read from the document and project, \
                 but `{merged}` in the merged metadata."
            ),
            "Set `latex-auto-mk` in the document or in `_quarto.yml` for the format, and \
             remove the conflicting value from the extension.",
        ));
    }
    Ok(())
}

/// Where a float's caption goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapLoc {
    Top,
    Bottom,
}

/// The caption locations of a TeX-family document (plan 3.3 owns this reader; plan 3.5's
/// `\KOMAoption{captions}` include, plan 4.1's fixup flags and plan 4.2's longtable processor
/// read it, and none of them reads `tbl-cap-location`, `fig-cap-location` or `cap-location`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptionLocations {
    pub table: CapLoc,
    pub figure: CapLoc,
}

/// Read the caption locations from the document's merged metadata (`format:` scoping has been
/// flattened by `MetadataMergeStage`, so a format-scoped value is already the top-level one).
/// Table: `tbl-cap-location`, else `cap-location`, else top. Figure: `fig-cap-location`, else
/// `cap-location`, else bottom (Quarto 1's `tblCapLocation` and `figCapLocation`,
/// `format-pdf.ts`). A value other than `top` or `bottom` (`margin`, a typo) is skipped and the
/// next key decides, as Quarto 1's truthiness test does for an empty value.
pub fn caption_locations(meta: &quarto_pandoc_types::ConfigValue) -> CaptionLocations {
    let read = |key: &str| match meta
        .get(key)
        .and_then(|v| v.as_plain_text())
        .as_deref()
        .map(str::trim)
    {
        Some("top") => Some(CapLoc::Top),
        Some("bottom") => Some(CapLoc::Bottom),
        _ => None,
    };
    CaptionLocations {
        table: read("tbl-cap-location")
            .or_else(|| read("cap-location"))
            .unwrap_or(CapLoc::Top),
        figure: read("fig-cap-location")
            .or_else(|| read("cap-location"))
            .unwrap_or(CapLoc::Bottom),
    }
}

/// The `pdf-engine` the merged metadata sets **explicitly**: `None` when absent, and `None` for
/// a value carrying generated provenance (plan 3.3's injected default), so the compile stage can
/// pass it to [`check_engine_agreement`] without the default counting as a conflict.
pub fn explicit_merged_engine(meta: &quarto_pandoc_types::ConfigValue) -> Option<String> {
    let value = meta.get("pdf-engine")?;
    if matches!(
        value.source_info,
        quarto_source_map::SourceInfo::Generated(_)
    ) {
        return None;
    }
    value.as_plain_text()
}

#[cfg(test)]
mod tests {
    use super::*;
    use FormatIdentifier::{Beamer, Context, Latex, Pdf};
    use TexFamily::{Context as CtxFam, Latex as LatexFam};
    use TexRoute::{Ours, Pandoc};
    use TexWriter::{Beamer as BeamerW, Context as ContextW, Latex as LatexW};

    fn early(engine: Option<&str>, auto_mk: Option<bool>, ext: Option<&str>) -> EarlySettings {
        EarlySettings {
            output_ext: ext.map(str::to_string),
            pdf_engine: engine.map(str::to_string),
            latex_auto_mk: auto_mk,
        }
    }

    fn code(d: &DiagnosticMessage) -> &str {
        d.code.as_deref().unwrap_or("")
    }

    /// Expected values come from Quarto 1's predicates, not from the implementation:
    /// `useQuartoLatexmk` (`latexmk.ts:28`: a `beamer` or `pdf` target, `output-ext` `pdf`,
    /// `latex-auto-mk` not false, and `isLatexPdfEngine`, `config/pdf.ts:73`);
    /// `useContextPdfOutputRecipe` (`output-tex.ts:173`: target `pdf`, `output-ext` `pdf`,
    /// engine `context`, with `latex-auto-mk` ignored); everything else is Pandoc's or
    /// stops at the source. Differences from Quarto 1 are decisions: `tectonic` is Latex
    /// family with route Ours (D17), `latex` and `context` never build a PDF (D13).
    #[test]
    fn matrix_matches_the_quarto_1_predicates() {
        #[rustfmt::skip]
        let ok: &[(FormatIdentifier, Option<&str>, Option<bool>, Option<&str>, TexFamily, TexRoute, TexWriter, &str)] = &[
            // pdf: Latex family engines, route Ours (useQuartoLatexmk true).
            (Pdf, None,             None,        None,        LatexFam, Ours,         LatexW,   "latex-pdf"),
            (Pdf, Some("pdflatex"), None,        None,        LatexFam, Ours,         LatexW,   "latex-pdf"),
            (Pdf, Some("xelatex"),  None,        Some("pdf"), LatexFam, Ours,         LatexW,   "latex-pdf"),
            (Pdf, Some("lualatex"), Some(true),  None,        LatexFam, Ours,         LatexW,   "latex-pdf"),
            (Pdf, Some("latexmk"),  None,        None,        LatexFam, Ours,         LatexW,   "latex-pdf"),
            // tectonic: Quarto 1 sends it to Pandoc; D17 makes it Ours.
            (Pdf, Some("tectonic"), None,        None,        LatexFam, Ours,         LatexW,   "latex-pdf"),
            // latex-auto-mk: false means Pandoc builds the PDF (D15).
            (Pdf, Some("xelatex"),  Some(false), None,        LatexFam, Pandoc,       LatexW,   "latex-pdf"),
            (Pdf, None,             Some(false), None,        LatexFam, Pandoc,       LatexW,   "latex-pdf"),
            // output-ext other than pdf stops at the .tex (D14).
            (Pdf, Some("xelatex"),  None,        Some("tex"), LatexFam, TexRoute::None, LatexW, "latex"),
            (Pdf, None,             Some(false), Some("tex"), LatexFam, TexRoute::None, LatexW, "latex"),
            // context engine: ConTeXt family, one context run (latex-auto-mk is ignored).
            (Pdf, Some("context"),  None,        None,        CtxFam,   Ours,         ContextW, "latex-pdf"),
            (Pdf, Some("context"),  Some(false), None,        CtxFam,   Ours,         ContextW, "latex-pdf"),
            (Pdf, Some("context"),  None,        Some("tex"), CtxFam,   TexRoute::None, ContextW, "context"),
            // beamer: the same rules with the beamer writer.
            (Beamer, None,            None,        None,        LatexFam, Ours,         BeamerW, "latex-pdf"),
            (Beamer, Some("xelatex"), Some(false), None,        LatexFam, Pandoc,       BeamerW, "latex-pdf"),
            (Beamer, Some("xelatex"), None,        Some("tex"), LatexFam, TexRoute::None, BeamerW, "beamer"),
            // latex and context formats stop at the source whatever output-ext says (D13, D19).
            (Latex, None,             None,        None,        LatexFam, TexRoute::None, LatexW, "latex"),
            (Latex, Some("xelatex"),  None,        Some("pdf"), LatexFam, TexRoute::None, LatexW, "latex"),
            (Latex, Some("context"),  None,        None,        LatexFam, TexRoute::None, LatexW, "latex"),
            (Context, None,           None,        None,        CtxFam,   TexRoute::None, ContextW, "context"),
            (Context, Some("context"), None,       Some("pdf"), CtxFam,   TexRoute::None, ContextW, "context"),
        ];
        for &(format, engine, auto_mk, ext, family, route, writer, key) in ok {
            let got = TexDispatch::resolve(format, &early(engine, auto_mk, ext))
                .unwrap_or_else(|d| panic!("{format:?} {engine:?} {auto_mk:?} {ext:?}: {d:?}"));
            let want = TexDispatch {
                family,
                route,
                writer,
                artifact_key: key,
            };
            assert_eq!(got, want, "{format:?} {engine:?} {auto_mk:?} {ext:?}");
        }
    }

    #[test]
    fn invalid_combinations_are_tex_errors() {
        let err: &[(FormatIdentifier, &str, &str)] = &[
            // Q-28-1: not an engine Quarto supports.
            (Pdf, "xelatx", "Q-28-1"),
            (Pdf, "typst", "Q-28-1"),
            (Pdf, "pdflatex-dev", "Q-28-1"),
            (Pdf, "lualatex-dev", "Q-28-1"),
            (Pdf, "/usr/local/bin/xelatex", "Q-28-1"),
            (Beamer, "wkhtmltopdf", "Q-28-1"),
            (Latex, "typst", "Q-28-1"),
            (Context, "typst", "Q-28-1"),
            // Q-28-2: a real engine of the wrong family.
            (Beamer, "context", "Q-28-2"),
            (Context, "xelatex", "Q-28-2"),
            (Context, "tectonic", "Q-28-2"),
        ];
        for &(format, engine, want) in err {
            let d = TexDispatch::resolve(format, &early(Some(engine), None, None))
                .expect_err(&format!("{format:?} {engine}"));
            assert_eq!(code(&d), want, "{format:?} {engine}");
        }
    }

    #[test]
    fn a_non_tex_format_is_an_error() {
        let d = TexDispatch::resolve(FormatIdentifier::Html, &EarlySettings::default())
            .expect_err("html is not a TeX format");
        assert_eq!(code(&d), "Q-28-2");
    }

    // ---- check_engine_agreement ------------------------------------------

    #[test]
    fn agreement_accepts_equal_absent_and_default_values() {
        let e = early(Some("xelatex"), Some(false), None);
        assert!(check_engine_agreement(&e, Some("xelatex"), Some(false)).is_ok());
        // A `None` merged value is never a mismatch (plan 3.3's injected default).
        assert!(check_engine_agreement(&e, None, None).is_ok());
        // Early silent means the format default applies, which is not a conflict.
        let silent = early(None, None, None);
        assert!(check_engine_agreement(&silent, Some(DEFAULT_PDF_ENGINE), Some(true)).is_ok());
        assert!(check_engine_agreement(&silent, None, None).is_ok());
    }

    #[test]
    fn agreement_rejects_a_different_engine_or_switch() {
        let e = early(Some("xelatex"), None, None);
        let d = check_engine_agreement(&e, Some("lualatex"), None).expect_err("engine differs");
        assert_eq!(code(&d), "Q-28-3");
        // Early silent, merged names a non-default engine (an extension set it).
        let silent = early(None, None, None);
        let d = check_engine_agreement(&silent, Some("xelatex"), None).expect_err("engine");
        assert_eq!(code(&d), "Q-28-3");
        let d = check_engine_agreement(&silent, None, Some(false)).expect_err("auto-mk");
        assert_eq!(code(&d), "Q-28-3");
        let on = early(None, Some(true), None);
        let d = check_engine_agreement(&on, None, Some(false)).expect_err("auto-mk");
        assert_eq!(code(&d), "Q-28-3");
    }

    // ---- caption_locations and explicit_merged_engine (plan 3.3) -----------

    fn meta_of(pairs: &[(&str, &str)]) -> quarto_pandoc_types::ConfigValue {
        use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
        use quarto_source_map::SourceInfo;
        ConfigValue::new_map(
            pairs
                .iter()
                .map(|(k, v)| ConfigMapEntry {
                    key: k.to_string(),
                    key_source: SourceInfo::for_test(),
                    // A value read from a file (`for_test()` is generated provenance).
                    value: ConfigValue::new_string(
                        *v,
                        SourceInfo::original(quarto_source_map::FileId(0), 0, 1),
                    ),
                })
                .collect(),
            SourceInfo::for_test(),
        )
    }

    /// Expected values are `tblCapLocation` and `figCapLocation` of `format-pdf.ts`.
    #[test]
    fn caption_locations_follow_the_quarto_1_rules() {
        use CapLoc::{Bottom, Top};
        let cases: &[(&[(&str, &str)], CapLoc, CapLoc)] = &[
            (&[], Top, Bottom),
            (&[("cap-location", "bottom")], Bottom, Bottom),
            (&[("cap-location", "top")], Top, Top),
            (&[("tbl-cap-location", "bottom")], Bottom, Bottom),
            (&[("fig-cap-location", "top")], Top, Top),
            // The specific key beats `cap-location`.
            (
                &[("cap-location", "bottom"), ("tbl-cap-location", "top")],
                Top,
                Bottom,
            ),
            (
                &[("cap-location", "top"), ("fig-cap-location", "bottom")],
                Top,
                Bottom,
            ),
            // An unknown value falls back to the next key, then the default.
            (&[("tbl-cap-location", "margin")], Top, Bottom),
            (
                &[("cap-location", "bottom"), ("tbl-cap-location", "sideways")],
                Bottom,
                Bottom,
            ),
        ];
        for (pairs, table, figure) in cases {
            let got = caption_locations(&meta_of(pairs));
            assert_eq!(got.table, *table, "{pairs:?}");
            assert_eq!(got.figure, *figure, "{pairs:?}");
        }
    }

    #[test]
    fn explicit_merged_engine_ignores_a_generated_default() {
        use quarto_pandoc_types::{ConfigMapEntry, ConfigValue};
        use quarto_source_map::{By, SourceInfo};
        let explicit = meta_of(&[("pdf-engine", "xelatex")]);
        assert_eq!(
            explicit_merged_engine(&explicit).as_deref(),
            Some("xelatex")
        );
        assert_eq!(explicit_merged_engine(&meta_of(&[])), None);
        let generated = ConfigValue::new_map(
            vec![ConfigMapEntry {
                key: "pdf-engine".to_string(),
                key_source: SourceInfo::for_test(),
                value: ConfigValue::new_string(
                    DEFAULT_PDF_ENGINE,
                    SourceInfo::generated(By::unknown()),
                ),
            }],
            SourceInfo::for_test(),
        );
        assert_eq!(explicit_merged_engine(&generated), None);
        // The injected default never conflicts with an explicit early value.
        let early = early(Some("xelatex"), None, None);
        assert!(
            check_engine_agreement(&early, explicit_merged_engine(&generated).as_deref(), None)
                .is_ok()
        );
        assert!(check_engine_agreement(&early, Some("lualatex"), None).is_err());
    }
}
