//! Plan 4.3's slots: the refs-div placement for natbib and biblatex and the margin-citation
//! processors (`format-pdf.ts:941-1018`). The citeproc ones (D42) stay registered no-ops for
//! good.
//!
//! **Why text passes.** `quarto-post/bibliography.lua` emits the `%bib-loc-124C8010` marker for
//! a `{#refs}` div, and `layout/cites.lua` emits `{?quarto-cite:key}` placeholders for margin
//! citations; Pandoc's own LaTeX writer emits the `\printbibliography` and `\bibliography{...}`
//! lines the processors move or suppress. The last two react to writer output no AST transform
//! sees, so the whole family stays a faithful text port (D21).

use super::{FixupError, LineProcessor, RenderedCites, no_op};

/// The marker `quarto-post/bibliography.lua` emits for a `{#refs}` div.
const BIB_PLACEHOLDER: &str = "%bib-loc-124C8010";

/// JavaScript's `.` does not match these.
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `/^\s*\\bibliography{(.*)}$/` without the `m` flag: the whole string, so a multi-line
/// string (`.` stops at a newline) never matches. Returns the group.
fn bibliography_line(line: &str) -> Option<&str> {
    let rest = line
        .trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .strip_prefix("\\bibliography{")?;
    let inner = rest.strip_suffix('}')?;
    if inner.contains(is_line_terminator) {
        return None;
    }
    Some(inner)
}

/// `bibLatexBibligraphyRefsDivProcessor`: the first marker becomes
/// `\printbibliography[heading=none]`, any later one is eaten, and once a refs div was seen a
/// bare `\printbibliography` line (Pandoc's own) is eaten too.
pub fn biblatex_refs_div() -> Box<dyn LineProcessor> {
    Box::new(BiblatexRefsDiv {
        has_refs_div: false,
    })
}

struct BiblatexRefsDiv {
    has_refs_div: bool,
}

impl LineProcessor for BiblatexRefsDiv {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if line == BIB_PLACEHOLDER {
            if self.has_refs_div {
                return Ok(None);
            }
            self.has_refs_div = true;
            return Ok(Some("\\printbibliography[heading=none]".to_string()));
        }
        if self.has_refs_div && line == "\\printbibliography" {
            return Ok(None);
        }
        Ok(Some(line.to_string()))
    }
}

/// `natbibBibligraphyRefsDivProcessor`, given the `bibliography` metadata entries: the first
/// marker becomes `\renewcommand{\bibsection}{}` and `\bibliography{a,b}` as one two-line
/// string (so the margin suppressor below does not match it, as in Quarto 1), a marker without
/// a `bibliography` or after the first is eaten, and once a refs div was seen a later
/// `\bibliography{...}` line (Pandoc's own) is eaten.
pub fn natbib_refs_div(bibliography: &[String]) -> Box<dyn LineProcessor> {
    Box::new(NatbibRefsDiv {
        bibliography: bibliography.to_vec(),
        has_refs_div: false,
    })
}

struct NatbibRefsDiv {
    bibliography: Vec<String>,
    has_refs_div: bool,
}

impl LineProcessor for NatbibRefsDiv {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if line == BIB_PLACEHOLDER {
            if !self.bibliography.is_empty() && !self.has_refs_div {
                self.has_refs_div = true;
                return Ok(Some(format!(
                    "\\renewcommand{{\\bibsection}}{{}}\n\\bibliography{{{}}}",
                    self.bibliography.join(",")
                )));
            }
            return Ok(None);
        }
        if self.has_refs_div && bibliography_line(line).is_some() {
            return Ok(None);
        }
        Ok(Some(line.to_string()))
    }
}

/// `suppressBibLatexBibliographyLineProcessor`: a bare `\printbibliography` line becomes an
/// empty line.
pub fn suppress_biblatex_bibliography() -> Box<dyn LineProcessor> {
    Box::new(SuppressBiblatex)
}

struct SuppressBiblatex;

impl LineProcessor for SuppressBiblatex {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if line == "\\printbibliography" {
            return Ok(Some(String::new()));
        }
        Ok(Some(line.to_string()))
    }
}

/// `suppressNatbibBibliographyLineProcessor`: a `\bibliography{x}` line becomes a pair of
/// lines that typesets the bibliography into an unused box, so it is declared but not printed.
pub fn suppress_natbib_bibliography() -> Box<dyn LineProcessor> {
    Box::new(SuppressNatbib)
}

struct SuppressNatbib;

impl LineProcessor for SuppressNatbib {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        Ok(Some(match bibliography_line(line) {
            Some(bib) => format!(
                "\\newsavebox\\mytempbib\n\\savebox\\mytempbib{{\\parbox{{\\textwidth}}{{\\bibliography{{{bib}}}}}}}"
            ),
            None => line.to_string(),
        }))
    }
}

/// `kQuartoCiteRegex`, `/{\?quarto-cite:(.*?)}/g`, replaced by `\<command>{key}`: the key runs
/// to the first `}` and cannot span a line terminator. The key is copied, never read as a
/// replacement pattern.
fn rewrite_cites(line: &str, command: &str) -> String {
    const OPEN: &str = "{?quarto-cite:";
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(OPEN) {
        let after = &rest[at + OPEN.len()..];
        let key = after
            .find('}')
            .map(|end| &after[..end])
            .filter(|key| !key.contains(is_line_terminator));
        match key {
            Some(key) => {
                out.push_str(&rest[..at]);
                out.push('\\');
                out.push_str(command);
                out.push('{');
                out.push_str(key);
                out.push('}');
                rest = &after[key.len() + 1..];
            }
            None => {
                // No match at this start: the regex engine moves on one character.
                out.push_str(&rest[..at + 1]);
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `bibLatexCiteLineProcessor`: `{?quarto-cite:key}` becomes `\fullcite{key}`.
pub fn biblatex_cite() -> Box<dyn LineProcessor> {
    Box::new(CiteRewriter {
        command: "fullcite",
    })
}

/// `natbibCiteLineProcessor`: `{?quarto-cite:key}` becomes `\bibentry{key}`.
pub fn natbib_cite() -> Box<dyn LineProcessor> {
    Box::new(CiteRewriter {
        command: "bibentry",
    })
}

struct CiteRewriter {
    command: &'static str,
}

impl LineProcessor for CiteRewriter {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        Ok(Some(rewrite_cites(line, self.command)))
    }
}

/// `indexAndSuppressPandocBibliography`: a no-op for good (D42, citeproc margin citations are
/// not supported in version one).
pub fn index_and_suppress_citeproc_bibliography(_cites: &RenderedCites) -> Box<dyn LineProcessor> {
    no_op()
}

/// `cleanReferencesChapter`: a no-op for good (D42).
pub fn clean_references_chapter() -> Box<dyn LineProcessor> {
    no_op()
}

/// `placePandocBibliographyEntries`: a no-op for good (D42).
pub fn place_citeproc_bibliography(_cites: &RenderedCites) -> Box<dyn LineProcessor> {
    no_op()
}

#[cfg(test)]
mod tests {
    //! Unit-level tests of the refs-div and margin-citation processors on `.tex` text (plan
    //! 4.3), each from the TypeScript in `format-pdf.ts:941-1018`. They need no Pandoc.

    use super::*;

    /// Run one processor over `text` the way `process_lines` does.
    fn run(mut p: Box<dyn LineProcessor>, text: &str) -> String {
        let mut out = String::new();
        for line in text.lines() {
            if let Some(l) = p.process(line).unwrap() {
                out.push_str(&l);
                out.push('\n');
            }
        }
        out
    }

    const MARK: &str = "%bib-loc-124C8010";

    fn bibs(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    // ---- biblatex refs div ----

    #[test]
    fn biblatex_first_marker_becomes_printbibliography() {
        let input = format!("a\n{MARK}\nb\n");
        assert_eq!(
            run(biblatex_refs_div(), &input),
            "a\n\\printbibliography[heading=none]\nb\n"
        );
    }

    #[test]
    fn biblatex_second_marker_is_eaten() {
        let input = format!("{MARK}\nx\n{MARK}\ny\n");
        assert_eq!(
            run(biblatex_refs_div(), &input),
            "\\printbibliography[heading=none]\nx\ny\n"
        );
    }

    #[test]
    fn biblatex_bare_printbibliography_is_eaten_once_a_refs_div_was_seen() {
        let input = format!("\\printbibliography\n{MARK}\n\\printbibliography\nz\n");
        // Before the marker the line stays; after it, it goes.
        assert_eq!(
            run(biblatex_refs_div(), &input),
            "\\printbibliography\n\\printbibliography[heading=none]\nz\n"
        );
    }

    #[test]
    fn biblatex_printbibliography_with_options_is_kept() {
        let input = format!("{MARK}\n\\printbibliography[title=x]\n");
        assert_eq!(
            run(biblatex_refs_div(), &input),
            "\\printbibliography[heading=none]\n\\printbibliography[title=x]\n"
        );
    }

    #[test]
    fn biblatex_marker_must_be_the_whole_line() {
        let input = format!("x {MARK}\n");
        assert_eq!(run(biblatex_refs_div(), &input), input);
    }

    // ---- natbib refs div ----

    #[test]
    fn natbib_first_marker_becomes_the_two_line_replacement_joined_with_commas() {
        let input = format!("a\n{MARK}\nb\n");
        assert_eq!(
            run(natbib_refs_div(&bibs(&["a.bib", "b.bib"])), &input),
            "a\n\\renewcommand{\\bibsection}{}\n\\bibliography{a.bib,b.bib}\nb\n"
        );
    }

    #[test]
    fn natbib_marker_is_eaten_without_a_bibliography() {
        let input = format!("a\n{MARK}\nb\n");
        assert_eq!(run(natbib_refs_div(&[]), &input), "a\nb\n");
    }

    #[test]
    fn natbib_second_marker_is_eaten() {
        let input = format!("{MARK}\n{MARK}\n");
        assert_eq!(
            run(natbib_refs_div(&bibs(&["r.bib"])), &input),
            "\\renewcommand{\\bibsection}{}\n\\bibliography{r.bib}\n"
        );
    }

    #[test]
    fn natbib_later_bibliography_line_is_eaten_once_a_refs_div_was_seen() {
        let input = format!("\\bibliography{{r}}\n{MARK}\n  \\bibliography{{r}}\nz\n");
        assert_eq!(
            run(natbib_refs_div(&bibs(&["r"])), &input),
            "\\bibliography{r}\n\\renewcommand{\\bibsection}{}\n\\bibliography{r}\nz\n"
        );
    }

    #[test]
    fn natbib_own_replacement_is_not_eaten_by_the_same_processor() {
        // The replacement is one multi-line string, and processLines does not split it; the
        // processor never sees its own output anyway.
        let mut p = natbib_refs_div(&bibs(&["r"]));
        let out = p.process(MARK).unwrap().unwrap();
        assert_eq!(out, "\\renewcommand{\\bibsection}{}\n\\bibliography{r}");
    }

    // ---- margin suppressors ----

    #[test]
    fn biblatex_suppressor_blanks_a_bare_printbibliography_line() {
        assert_eq!(
            run(
                suppress_biblatex_bibliography(),
                "a\n\\printbibliography\n\\printbibliography[x]\n"
            ),
            "a\n\n\\printbibliography[x]\n"
        );
    }

    #[test]
    fn natbib_suppressor_saves_the_bibliography_in_an_unused_box() {
        assert_eq!(
            run(suppress_natbib_bibliography(), "a\n\\bibliography{x,y}\n"),
            "a\n\\newsavebox\\mytempbib\n\\savebox\\mytempbib{\\parbox{\\textwidth}{\\bibliography{x,y}}}\n"
        );
    }

    #[test]
    fn natbib_suppressor_allows_leading_whitespace_and_needs_the_whole_line() {
        assert_eq!(
            run(suppress_natbib_bibliography(), "  \\bibliography{x}\n"),
            "\\newsavebox\\mytempbib\n\\savebox\\mytempbib{\\parbox{\\textwidth}{\\bibliography{x}}}\n"
        );
        let kept = "\\bibliography{x} % trailing\ntext \\bibliography{x}\n";
        assert_eq!(run(suppress_natbib_bibliography(), kept), kept);
    }

    #[test]
    fn natbib_suppressor_does_not_match_the_two_line_refs_replacement() {
        // format-pdf.ts:960-967 builds one string with an embedded newline; the suppressor's
        // pattern has no `m` flag and `.` stops at a newline, so the bibliography prints.
        let mut refs = natbib_refs_div(&bibs(&["r"]));
        let mut suppress = suppress_natbib_bibliography();
        let replaced = refs.process(MARK).unwrap().unwrap();
        assert_eq!(suppress.process(&replaced).unwrap().unwrap(), replaced);
    }

    // ---- cite rewriters ----

    #[test]
    fn biblatex_cite_becomes_fullcite_for_every_occurrence() {
        assert_eq!(
            run(
                biblatex_cite(),
                "see {?quarto-cite:a} and {?quarto-cite:b2}.\nplain\n"
            ),
            "see \\fullcite{a} and \\fullcite{b2}.\nplain\n"
        );
    }

    #[test]
    fn natbib_cite_becomes_bibentry_for_every_occurrence() {
        assert_eq!(
            run(
                natbib_cite(),
                "see {?quarto-cite:a} and {?quarto-cite:b2}.\n"
            ),
            "see \\bibentry{a} and \\bibentry{b2}.\n"
        );
    }

    #[test]
    fn cite_key_is_non_greedy() {
        assert_eq!(
            run(biblatex_cite(), "{?quarto-cite:a} {x}\n"),
            "\\fullcite{a} {x}\n"
        );
        assert_eq!(
            run(natbib_cite(), "{?quarto-cite:a}}\n"),
            "\\bibentry{a}}\n"
        );
    }

    #[test]
    fn cite_without_a_closing_brace_or_marker_is_left_alone() {
        assert_eq!(
            run(biblatex_cite(), "{?quarto-cite:a\n"),
            "{?quarto-cite:a\n"
        );
        assert_eq!(run(natbib_cite(), "{quarto-cite:a}\n"), "{quarto-cite:a}\n");
    }

    #[test]
    fn cite_key_keeps_dollar_signs_literally() {
        assert_eq!(
            run(biblatex_cite(), "{?quarto-cite:a$&b}\n"),
            "\\fullcite{a$&b}\n"
        );
    }

    // ---- the citeproc no-ops (D42) ----

    #[test]
    fn citeproc_processors_stay_no_ops() {
        let cites = RenderedCites::default();
        let text = format!("{MARK}\n\\printbibliography\n{{?quarto-cite:a}}\n");
        for p in [
            index_and_suppress_citeproc_bibliography(&cites),
            clean_references_chapter(),
            place_citeproc_bibliography(&cites),
        ] {
            assert_eq!(run(p, &text), text);
        }
        assert!(cites.borrow().is_empty());
    }
}
