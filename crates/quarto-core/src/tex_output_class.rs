//! Classify a format identifier as a TeX output target (plan 9.1).
//!
//! One definition replaces three divergent lists (knitr's route, the presenter's `toLatex`,
//! and the R capture script's `is_pandoc_latex_output`). The consumers take different views:
//!
//! | Consumer | Takes |
//! |---|---|
//! | knitr route (`engine::knitr::target_route`) | either class |
//! | `InlineTarget::from_format` (`to_latex`) | [`TexOutputClass::Latex`] only |
//! | R `latexOutput` (`KnitrFormatConfig::latex_output`) | [`TexOutputClass::Latex`] only |
//!
//! This is not the TeX dispatch's writer family: it classifies the format string as an engine
//! or the presenter sees it, independent of `pdf-engine` (plan 9.1, Details).

/// The class of a TeX output target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexOutputClass {
    /// `pdf`, `latex` and `beamer`: the LaTeX-only presentation rules apply.
    Latex,
    /// `context`: a TeX target whose LaTeX-only rules do not apply.
    Context,
}

/// Classify `format` (a format identifier such as `pdf` or `pdf+smart`; only `+` extensions
/// are stripped, as the callers always did). `None` for every other format.
pub fn classify(format: &str) -> Option<TexOutputClass> {
    match crate::extension::discover::without_format_tokens(format) {
        "pdf" | "latex" | "beamer" => Some(TexOutputClass::Latex),
        "context" => Some(TexOutputClass::Context),
        _ => None,
    }
}

/// True when `format` is in the [`TexOutputClass::Latex`] class.
pub fn is_latex_class(format: &str) -> bool {
    classify(format) == Some(TexOutputClass::Latex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_each_format() {
        use TexOutputClass::{Context, Latex};
        for (f, want) in [
            ("pdf", Some(Latex)),
            ("latex", Some(Latex)),
            ("beamer", Some(Latex)),
            ("pdf+smart", Some(Latex)),
            ("context", Some(Context)),
            ("texinfo", None),
            ("html", None),
            ("typst", None),
            // Plan 3.5 (flipped: `pdf-smart` used to be `None`): the one format-name parse
            // reads `-` variants and `+` modifiers, as Quarto 1 does.
            ("pdf-smart", Some(Latex)),
            ("latex-smart", Some(Latex)),
            ("latex+without", Some(Latex)),
            ("beamer-smart", Some(Latex)),
            ("context+draft", Some(Context)),
            ("acm-pdf", None),
        ] {
            assert_eq!(classify(f), want, "{f}");
        }
    }

    #[test]
    fn consumers_agree_with_the_definition() {
        use crate::engine::knitr::target_route::{TargetRoute, route_for_target};
        use crate::presenter::inline::InlineTarget;
        for f in [
            "pdf",
            "latex",
            "beamer",
            "context",
            "texinfo",
            "html",
            "typst",
            "pdf+smart",
            "pdf-smart",
            "acm-pdf",
        ] {
            let class = classify(f);
            assert_eq!(
                InlineTarget::from_format(f).to_latex,
                class == Some(TexOutputClass::Latex),
                "to_latex {f}"
            );
            // Plan 9.4: both TeX classes are structured for knitr.
            if class.is_some() {
                assert_eq!(route_for_target(f), TargetRoute::Structured, "route {f}");
            }
        }
    }
}
