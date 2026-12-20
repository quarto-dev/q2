//! `PandocTarget`: the per-format rules of the pandoc-hybrid render path.
//!
//! One value per pandoc-hybrid format answers "which writer, which extra
//! flags, which forwarded settings". It replaces the per-format `match`
//! tables formerly in `format.rs` and the `base_format == Typst` branches in
//! `pandoc_filters/format_defaults.rs` (decision D40: an enum, one module per
//! format with real logic, and a table-driven [`GenericTarget`] for the
//! trivial writers).
//!
//! `FormatIdentifier::is_pandoc_hybrid` means "a target exists for this
//! identifier". `Pdf` carries the TeX target since plan 6.5a (the dispatch decides who builds
//! the PDF); `Beamer` and `Context` have none yet.

mod generic;
pub mod hooks;
pub mod includes;
pub mod tex;
pub mod tex_koma;
pub mod tex_pdf_standard;
pub mod tex_template;
pub mod typst;

pub use generic::{GENERIC_TARGETS, GenericTarget};
pub use hooks::{
    AstPrep, ExtraArgs, OutputPlan, PrepareCx, ResourceNeeds, TargetInputs, apply_host_inputs,
};
pub use tex::TexTarget;

use crate::format::FormatIdentifier;
use quarto_pandoc_types::ConfigValue;

/// The pandoc-hybrid target of a format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PandocTarget {
    /// Typst source via `-t typst`, compiled to PDF by a later stage.
    Typst,
    /// The TeX family (plan 3.2: `latex`; the other TeX formats follow): a writer chosen by the
    /// pure dispatch of plan 2.2.
    Tex(TexTarget),
    /// A writer with no format-specific logic.
    Generic(&'static GenericTarget),
}

impl PandocTarget {
    /// The target for `id`, or `None` when `id` is native or not yet
    /// supported through pandoc (`Html`, `Revealjs`, `Dashboard`).
    pub fn for_identifier(id: FormatIdentifier) -> Option<Self> {
        match id {
            FormatIdentifier::Typst => Some(Self::Typst),
            // The `latex` writer never builds a PDF, so its dispatch is independent of the engine
            // (every engine name gives the same answer; `Format::resolve` re-resolves with the
            // document's early settings to validate them).
            // `pdf` is admitted by plan 6.5a. Its default dispatch (no early settings) is route
            // Ours with the `latex` writer; `Format::resolve` re-resolves with the document's
            // early settings, which may choose route Pandoc or the ConTeXt writer.
            FormatIdentifier::Latex
            | FormatIdentifier::Pdf
            | FormatIdentifier::Beamer
            | FormatIdentifier::Context => crate::tex_dispatch::TexDispatch::resolve(
                id,
                &crate::early::EarlySettings::default(),
            )
            .ok()
            .map(|dispatch| Self::Tex(TexTarget::new(dispatch))),
            other => generic::lookup(other).map(Self::Generic),
        }
    }

    /// The pandoc writer name for `-t` (not the output extension).
    pub fn writer_name(&self) -> String {
        match self {
            Self::Typst => "typst".to_string(),
            Self::Tex(t) => t.dispatch.writer.as_str().to_string(),
            Self::Generic(g) => g.writer.to_string(),
        }
    }

    /// Who produces this target's PDF, for a TeX-family target; `None` for every other target.
    /// The one way the typst-gated seams (plan 3.8) and the compile stages (plans 6.5a, 6.9) ask.
    pub fn tex_route(&self) -> Option<crate::tex_dispatch::TexRoute> {
        match self {
            Self::Tex(t) => Some(t.dispatch.route),
            Self::Typst | Self::Generic(_) => None,
        }
    }

    /// Extra pandoc flags beyond the shared invocation.
    pub fn invocation_args(&self) -> Vec<String> {
        match self {
            Self::Typst => typst::invocation_args(),
            Self::Tex(_) => tex::invocation_args(),
            Self::Generic(g) => g.args.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// Whether the generic `template` setting is forwarded as `--template`.
    /// Typst and the LaTeX-family writers own `template` through their staged template trees (the
    /// user's file is staged beside the vendored partials); a second `--template` would win and
    /// drop them.
    pub fn forwards_template(&self) -> bool {
        match self {
            Self::Typst => false,
            // ConTeXt has no template tree (plan 7.3): Pandoc's built-in template applies and a
            // document's own `template` is the user's `--template`.
            Self::Tex(t) => t.dispatch.writer == crate::tex_dispatch::TexWriter::Context,
            Self::Generic(_) => true,
        }
    }

    /// Whether `highlight-style` is forwarded. Typst's highlighting is owned
    /// by `typst_highlight`.
    pub fn forwards_highlight_style(&self) -> bool {
        !matches!(self, Self::Typst)
    }

    /// Whether the target resolves highlighting itself (plan 3.3): the TeX family stages a
    /// theme file and passes `--syntax-highlighting=`, so the generic `--highlight-style`
    /// forward must not also run. Deliberately separate from [`Self::forwards_highlight_style`],
    /// which docx and the other generic targets still share.
    pub fn resolves_tex_highlighting(&self) -> bool {
        matches!(self, Self::Tex(_))
    }

    /// Whether `toc`/`toc-depth` are forwarded as CLI flags. Typst reads them
    /// through [`Self::toc_defaults_yaml`] instead, past the CLI's 1-6 cap.
    pub fn forwards_toc(&self) -> bool {
        !matches!(self, Self::Typst)
    }

    /// Whether `reference-location` is forwarded. Typst consumes its values
    /// in the vendored Lua filters, and pandoc rejects `margin`.
    pub fn forwards_reference_location(&self) -> bool {
        !matches!(self, Self::Typst)
    }

    /// Whether `top-level-division` is forwarded (the chapter-boundary lever
    /// Typst and LaTeX share).
    pub fn forwards_top_level_division(&self) -> bool {
        matches!(self, Self::Typst | Self::Tex(_))
    }

    /// The citeproc defaults of this target's renders (the `citeproc_defaults`
    /// hook). Typst keeps Q1's `citeproc: false` format default: only an
    /// explicit `citeproc: true` runs citeproc (bd-ysqekrm2). Every other
    /// target follows Q1's `citeMethod()`: a bibliography alone runs citeproc
    /// (GH #1026), except in a book.
    ///
    /// Margin-citation mode belongs to a Lua margin handler only where one exists
    /// ([`Self::margin_citations_handled_elsewhere`]): Typst's whole-document citeproc stays
    /// out of its way, and the TeX family's does not (plan 3.7, D42).
    pub fn citeproc_defaults(&self, in_book: bool) -> crate::filter_resolve::CiteprocDefaults {
        crate::filter_resolve::CiteprocDefaults {
            from_bibliography: !matches!(self, Self::Typst) && !in_book,
            margin_handled_elsewhere: self.margin_citations_handled_elsewhere(),
            before_quarto: false,
        }
    }

    /// Whether `citation-location: margin` is rendered by a Lua handler that needs the original
    /// `Cite` nodes, so q2's whole-document citeproc must not resolve them first. True for Typst
    /// (`quarto-post/typst.lua`) and for the targets with no margin handling at all (the generic
    /// writers keep their historical behavior); false for the TeX family, whose margin
    /// citations belong to natbib and biblatex through the fixup stage (plan 4.3), while a
    /// citeproc document falls back to ordinary citations with a `tex` diagnostic (D42).
    pub fn margin_citations_handled_elsewhere(&self) -> bool {
        !matches!(self, Self::Tex(_))
    }

    /// Content of a `--defaults` file this target needs for `meta`, if any.
    /// Only Typst has one (`toc`/`toc-depth`).
    pub fn toc_defaults_yaml(&self, meta: &ConfigValue) -> Option<String> {
        match self {
            Self::Typst => typst::toc_defaults_yaml(meta),
            Self::Tex(_) | Self::Generic(_) => None,
        }
    }
}
