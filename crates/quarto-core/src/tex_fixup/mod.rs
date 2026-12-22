//! The `.tex` fixup framework (plan 4.1): Quarto 1's `processLines` and the registration of
//! `pdfLatexPostProcessor` (`format-pdf.ts:387-522`) as a pure text transform.
//!
//! The vendored Lua filters emit marker comments, and a text pass over Pandoc's LaTeX output
//! resolves them. This module owns the pass: the line-processor contract ([`LineProcessor`],
//! [`process_lines`]), the named registration slots in Quarto 1's order ([`Slot`],
//! [`pass1_processors`], [`pass2_processors`]) and the flags that decide which slots register
//! ([`FixupFlags`]). It does no I/O and spawns nothing, so it compiles for wasm; the stage that
//! reads and rewrites the file is `TexFixupStage`.
//!
//! # Filling a slot
//!
//! Every slot is registered as a no-op. Plans 4.2 to 4.5 each fill the slots of one submodule
//! ([`floats`], [`bibliography`], [`margin`], [`annotations`]) by changing the constructor
//! function of the slot there, and touch no other file: the order and the registration
//! conditions live here and do not change.
//!
//! # Contract (each point is `processLines` in `format-pdf.ts`)
//!
//! - A processor sees one line without its terminator and returns the line, a replacement, or
//!   `None` ("eaten").
//! - Once a processor eats a line, later processors do not see it.
//! - A replacement is not split: a later processor sees a multi-line replacement as one "line".
//! - Every output line is written with a trailing `\n`, so an input without a final newline
//!   gains one.
//! - When a processor fails, the lines processed so far are still the output (Quarto 1 replaces
//!   the input file with the partial output as a debugging aid) and the error is returned.
//! - Processor state is per pass: [`pass1_processors`] and [`pass2_processors`] build fresh
//!   processors.

pub mod annotations;
pub mod bibliography;
pub mod floats;
pub mod margin;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use quarto_pandoc_types::ConfigValue;

use crate::tex_dispatch::{CapLoc, caption_locations};

/// A processor failure; the render ends with its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixupError(pub String);

impl std::fmt::Display for FixupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FixupError {}

/// One line processor (Quarto 1's `LineProcessor`, `format-pdf.ts:386`).
pub trait LineProcessor {
    /// Process one line (no terminator). `Ok(None)` eats the line.
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError>;
}

/// The processor of a slot nobody has filled yet: passes every line through.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoOp;

impl LineProcessor for NoOp {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        Ok(Some(line.to_string()))
    }
}

/// A boxed [`NoOp`], what an unfilled slot constructor returns.
pub fn no_op() -> Box<dyn LineProcessor> {
    Box::new(NoOp)
}

/// The citeproc margin-citation index of Quarto 1 (`renderedCites`): filled by pass 1's
/// index-and-suppress processor, read by pass 2's placement processor. Each entry is the lines of one
/// `\bibitem` (plan 3.1 filled the slots; they were no-ops under D42).
pub type RenderedCites = Rc<RefCell<BTreeMap<String, Vec<String>>>>;

/// The registration slots, named by what Quarto 1's processor does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    // ---- pass 1, in registration order ----
    Sidecaption,
    CalloutFloatHold,
    TableColumnMargin,
    Guids,
    BiblatexRefsDiv,
    NatbibRefsDiv,
    SuppressBiblatexBibliography,
    BiblatexCite,
    SuppressNatbibBibliography,
    NatbibCite,
    IndexAndSuppressCiteprocBibliography,
    CleanReferencesChapter,
    LongtableBottomCaption,
    SideNote,
    CaptionFootnote,
    CodeAnnotation,
    CodeListAnnotation,
    TableSidenote,
    // ---- pass 2 ----
    LongtableSidenote,
    PlaceCiteprocBibliography,
}

impl Slot {
    /// The slot's name, the Quarto 1 processor it stands for in kebab case.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sidecaption => "sidecaption",
            Self::CalloutFloatHold => "callout-float-hold",
            Self::TableColumnMargin => "table-column-margin",
            Self::Guids => "guids",
            Self::BiblatexRefsDiv => "biblatex-refs-div",
            Self::NatbibRefsDiv => "natbib-refs-div",
            Self::SuppressBiblatexBibliography => "suppress-biblatex-bibliography",
            Self::BiblatexCite => "biblatex-cite",
            Self::SuppressNatbibBibliography => "suppress-natbib-bibliography",
            Self::NatbibCite => "natbib-cite",
            Self::IndexAndSuppressCiteprocBibliography => {
                "index-and-suppress-citeproc-bibliography"
            }
            Self::CleanReferencesChapter => "clean-references-chapter",
            Self::LongtableBottomCaption => "longtable-bottom-caption",
            Self::SideNote => "side-note",
            Self::CaptionFootnote => "caption-footnote",
            Self::CodeAnnotation => "code-annotation",
            Self::CodeListAnnotation => "code-list-annotation",
            Self::TableSidenote => "table-sidenote",
            Self::LongtableSidenote => "longtable-sidenote",
            Self::PlaceCiteprocBibliography => "place-citeproc-bibliography",
        }
    }
}

/// `cite-method` (`format.pandoc[kCiteMethod]`); anything but `natbib` and `biblatex` is
/// citeproc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CiteMethod {
    #[default]
    Citeproc,
    Natbib,
    Biblatex,
}

/// What decides which slots register (`pdfLatexPostProcessor`, `format-pdf.ts:387-474`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixupFlags {
    pub cite_method: CiteMethod,
    /// The `bibliography` entries as written, for natbib's `\bibliography{a,b}`.
    pub bibliography: Vec<String>,
    /// `citation-location: margin`.
    pub margin_citations: bool,
    /// The table caption location (plan 3.3's `caption_locations`, not read again here).
    pub table_caption: CapLoc,
    /// `reference-location: margin` in merged metadata. Quarto 1 also honors the command-line
    /// flag; q2 has no such flag, so merged metadata (which includes `--metadata`) is the only
    /// source.
    pub margin_references: bool,
    /// Off when `code-annotations` is `false` or `none`.
    pub code_annotations: bool,
}

impl Default for FixupFlags {
    /// The flags of a document that sets nothing.
    fn default() -> Self {
        Self {
            cite_method: CiteMethod::Citeproc,
            bibliography: Vec::new(),
            margin_citations: false,
            table_caption: CapLoc::Top,
            margin_references: false,
            code_annotations: true,
        }
    }
}

impl FixupFlags {
    /// Read the flags from the document's merged metadata.
    pub fn from_meta(meta: &ConfigValue) -> Self {
        let text = |key: &str| meta.get(key).and_then(|v| v.as_plain_text());
        // The shared rule (`crate::cite_method`). With no method (no bibliography), or a
        // conflict that `tex_compile` reports, the fixups keep their citeproc default.
        let cite_method = match crate::cite_method::cite_method(meta, None) {
            Ok(Some(crate::cite_method::CiteMethod::Natbib)) => CiteMethod::Natbib,
            Ok(Some(crate::cite_method::CiteMethod::Biblatex)) => CiteMethod::Biblatex,
            _ => CiteMethod::Citeproc,
        };
        let bibliography = match meta.get("bibliography") {
            Some(v) => match v.as_array() {
                Some(items) => items.iter().filter_map(|i| i.as_plain_text()).collect(),
                None => v.as_plain_text().into_iter().collect(),
            },
            None => Vec::new(),
        };
        let code_annotations = match meta.get("code-annotations") {
            Some(v) if v.as_bool() == Some(false) => false,
            Some(v) => v.as_plain_text().as_deref().map(str::trim) != Some("none"),
            None => true,
        };
        Self {
            cite_method,
            bibliography,
            margin_citations: text("citation-location").as_deref().map(str::trim) == Some("margin"),
            table_caption: caption_locations(meta).table,
            margin_references: text("reference-location").as_deref().map(str::trim)
                == Some("margin"),
            code_annotations,
        }
    }
}

/// A processor in its slot.
pub struct Registered {
    pub slot: Slot,
    pub processor: Box<dyn LineProcessor>,
}

fn reg(slot: Slot, processor: Box<dyn LineProcessor>) -> Registered {
    Registered { slot, processor }
}

/// The pass-1 processors in Quarto 1's order, with fresh state. `cites` is the index pass 1's
/// citeproc processor fills for pass 2.
pub fn pass1_processors(flags: &FixupFlags, cites: &RenderedCites) -> Vec<Registered> {
    use Slot::*;
    let mut list = vec![
        reg(Sidecaption, margin::sidecaption()),
        reg(CalloutFloatHold, floats::callout_float_hold()),
        reg(TableColumnMargin, margin::table_column_margin()),
        reg(Guids, floats::guids()),
    ];
    match flags.cite_method {
        CiteMethod::Biblatex => list.push(reg(BiblatexRefsDiv, bibliography::biblatex_refs_div())),
        CiteMethod::Natbib => list.push(reg(
            NatbibRefsDiv,
            bibliography::natbib_refs_div(&flags.bibliography),
        )),
        CiteMethod::Citeproc => {}
    }
    if flags.margin_citations {
        match flags.cite_method {
            CiteMethod::Biblatex => {
                list.push(reg(
                    SuppressBiblatexBibliography,
                    bibliography::suppress_biblatex_bibliography(),
                ));
                list.push(reg(BiblatexCite, bibliography::biblatex_cite()));
            }
            CiteMethod::Natbib => {
                list.push(reg(
                    SuppressNatbibBibliography,
                    bibliography::suppress_natbib_bibliography(),
                ));
                list.push(reg(NatbibCite, bibliography::natbib_cite()));
            }
            CiteMethod::Citeproc => {
                list.push(reg(
                    IndexAndSuppressCiteprocBibliography,
                    bibliography::index_and_suppress_citeproc_bibliography(cites),
                ));
                list.push(reg(
                    CleanReferencesChapter,
                    bibliography::clean_references_chapter(),
                ));
            }
        }
    }
    if flags.table_caption == CapLoc::Bottom {
        list.push(reg(
            LongtableBottomCaption,
            floats::longtable_bottom_caption(),
        ));
    }
    // The sidenote conversion precedes the caption-footnote lifter: under margin references a
    // `\footnote{` is already a `\sidenote{` when the lifter looks, so it lifts nothing.
    if flags.margin_references {
        list.push(reg(SideNote, margin::side_notes()));
    }
    list.push(reg(CaptionFootnote, margin::caption_footnotes()));
    if flags.code_annotations {
        list.push(reg(CodeAnnotation, annotations::code_annotation()));
        list.push(reg(CodeListAnnotation, annotations::code_list_annotation()));
    }
    list.push(reg(TableSidenote, margin::table_sidenotes()));
    list
}

/// The pass-2 processors (they need pass 1 complete), with fresh state. The citeproc placement
/// slot registers only when pass 1 collected entries.
pub fn pass2_processors(_flags: &FixupFlags, cites: &RenderedCites) -> Vec<Registered> {
    let mut list = vec![reg(Slot::LongtableSidenote, margin::longtable_sidenotes())];
    if !cites.borrow().is_empty() {
        list.push(reg(
            Slot::PlaceCiteprocBibliography,
            bibliography::place_citeproc_bibliography(cites),
        ));
    }
    list
}

/// The slots of a pass in order, for tests and diagnostics.
pub fn slots(list: &[Registered]) -> Vec<Slot> {
    list.iter().map(|r| r.slot).collect()
}

/// Run `processors` over `text` (`processLines`, `format-pdf.ts:487-522`). Returns the output
/// text and the failure, if any; on failure the output holds the lines processed before it.
pub fn process_lines(
    text: &str,
    processors: &mut [Registered],
) -> (String, Result<(), FixupError>) {
    let mut out = String::with_capacity(text.len() + 1);
    for line in text.lines() {
        let mut current = Some(line.to_string());
        for reg in processors.iter_mut() {
            if let Some(l) = current {
                match reg.processor.process(&l) {
                    Ok(next) => current = next,
                    Err(e) => return (out, Err(e)),
                }
            } else {
                break;
            }
        }
        if let Some(l) = current {
            out.push_str(&l);
            out.push('\n');
        }
    }
    (out, Ok(()))
}

/// Both passes over `text` (`pdfLatexPostProcessor`). The output is partial when the result is
/// an error; pass 2 does not run after a pass-1 failure, as in Quarto 1.
pub fn fixup_tex(text: &str, flags: &FixupFlags) -> (String, Result<(), FixupError>) {
    let cites: RenderedCites = Rc::default();
    let mut pass1 = pass1_processors(flags, &cites);
    let (after1, result) = process_lines(text, &mut pass1);
    if result.is_err() {
        return (after1, result);
    }
    let mut pass2 = pass2_processors(flags, &cites);
    process_lines(&after1, &mut pass2)
}

#[cfg(test)]
mod tests;
