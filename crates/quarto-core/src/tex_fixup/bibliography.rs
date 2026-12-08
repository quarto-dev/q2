//! Plan 4.3's slots: the refs-div placement for natbib and biblatex and the margin-citation
//! processors (`format-pdf.ts:941-1018`). The citeproc ones (D42, reversed by plan 3.1) index Pandoc's
//! bibliography block and place each entry in the margin.
//!
//! **Why text passes.** `quarto-post/bibliography.lua` emits the `%bib-loc-124C8010` marker for
//! a `{#refs}` div, and `layout/cites.lua` emits `{?quarto-cite:key}` placeholders for margin
//! citations; Pandoc's own LaTeX writer emits the `\printbibliography` and `\bibliography{...}`
//! lines the processors move or suppress. The last two react to writer output no AST transform
//! sees, so the whole family stays a faithful text port (D21).

use std::rc::Rc;

use super::{FixupError, LineProcessor, RenderedCites};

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

/// `kQuartoCiteRegex`, `/{\?quarto-cite:(.*?)}/g`, with each match replaced by `replace(key)`:
/// the key runs to the first `}` and cannot span a line terminator. The key is passed on as
/// text, never read as a replacement pattern.
fn replace_cites(line: &str, mut replace: impl FnMut(&str) -> String) -> String {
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
                out.push_str(&replace(key));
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

/// A cite placeholder replaced by `\<command>{key}`.
fn rewrite_cites(line: &str, command: &str) -> String {
    replace_cites(line, |key| format!("\\{command}{{{key}}}"))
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

/// `indexAndSuppressPandocBibliography` (`format-pdf.ts:1102-1129`): reads the `\bibitem`
/// entries out of Pandoc's citeproc bibliography block (`\phantomsection\label{refs}` to
/// `\end{CSLReferences}`), removes the block, and stores each entry's lines by key in
/// `cites` for [`place_citeproc_bibliography`] (D42, reversed by plan 3.1).
pub fn index_and_suppress_citeproc_bibliography(cites: &RenderedCites) -> Box<dyn LineProcessor> {
    Box::new(IndexAndSuppress {
        cites: Rc::clone(cites),
        reading: false,
        current: None,
    })
}

struct IndexAndSuppress {
    cites: RenderedCites,
    reading: bool,
    current: Option<String>,
}

/// `/^(\\protect)?\\phantomsection\\label{refs}$/`.
fn is_refs_start(line: &str) -> bool {
    line.strip_prefix("\\protect")
        .unwrap_or(line)
        .eq("\\phantomsection\\label{refs}")
}

/// `/\\bibitem\[\\citeproctext\]{ref\-(.*?)}/`, searched anywhere in the line: the key
/// after `ref-`, up to the first `}`. A match needs a non-empty key.
fn bibitem_key(line: &str) -> Option<&str> {
    const OPEN: &str = "\\bibitem[\\citeproctext]{ref-";
    let mut from = 0;
    while let Some(at) = line[from..].find(OPEN) {
        let after = &line[from + at + OPEN.len()..];
        if let Some(end) = after.find('}') {
            let key = &after[..end];
            if !key.is_empty() && !key.contains(is_line_terminator) {
                return Some(key);
            }
        }
        from += at + 1;
    }
    None
}

impl LineProcessor for IndexAndSuppress {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if !self.reading && is_refs_start(line) {
            self.reading = true;
            return Ok(None);
        }
        if self.reading && line == "\\end{CSLReferences}" {
            self.reading = false;
            return Ok(None);
        }
        if !self.reading {
            return Ok(Some(line.to_string()));
        }
        if let Some(key) = bibitem_key(line) {
            self.current = Some(key.to_string());
            self.cites
                .borrow_mut()
                .insert(key.to_string(), vec![line.to_string()]);
        } else if line.is_empty() {
            self.current = None;
        } else if let Some(key) = &self.current
            && let Some(entry) = self.cites.borrow_mut().get_mut(key)
        {
            entry.push(line.to_string());
        }
        Ok(None)
    }
}

/// `cleanReferencesChapter` (`format-pdf.ts:1078-1100`): a book's references chapter heading
/// (`\chapter{Name}\label{references...}`) is eaten, with the `\addcontentsline` and
/// `\markboth` lines that name it afterwards.
pub fn clean_references_chapter() -> Box<dyn LineProcessor> {
    Box::new(CleanReferencesChapter { name: None })
}

struct CleanReferencesChapter {
    name: Option<String>,
}

/// `/^\\chapter\*?{(.*?)}\\label{references.*?}$/`: the lazy group takes the shortest name
/// for which the rest of the line matches.
fn references_chapter_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("\\chapter")?;
    let rest = rest.strip_prefix('*').unwrap_or(rest);
    let rest = rest.strip_prefix('{')?;
    if !line.ends_with('}') || line.contains(is_line_terminator) {
        return None;
    }
    let mut from = 0;
    while let Some(at) = rest[from..].find("}\\label{references") {
        let name_end = from + at;
        let tail = &rest[name_end + "}\\label{references".len()..];
        if tail.ends_with('}') {
            return Some(&rest[..name_end]);
        }
        from = name_end + 1;
    }
    None
}

impl LineProcessor for CleanReferencesChapter {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if let Some(name) = references_chapter_name(line) {
            self.name = Some(name.to_string());
            return Ok(None);
        }
        if let Some(name) = &self.name {
            // The name was a regular expression in Quarto 1; here it is literal text, which is
            // what a chapter title means.
            if line.contains(&format!("\\addcontentsline{{toc}}{{chapter}}{{{name}}}"))
                || line.contains(&format!("\\markboth{{{name}}}{{{name}}}"))
            {
                return Ok(None);
            }
        }
        Ok(Some(line.to_string()))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlaceState {
    Scanning,
    InFigure,
    InSidecaption,
}

/// `placePandocBibliographyEntries` (`format-pdf.ts:1136-1203`): replaces each
/// `{?quarto-cite:key}` placeholder with a small `CSLReferences` block holding that entry. In a
/// sidecaption the block cannot sit inside the caption, so it is held and written after the
/// figure ends. A key with no entry becomes the bare key text.
pub fn place_citeproc_bibliography(cites: &RenderedCites) -> Box<dyn LineProcessor> {
    Box::new(PlaceBibliography {
        cites: Rc::clone(cites),
        state: PlaceState::Scanning,
        pending: Vec::new(),
    })
}

struct PlaceBibliography {
    cites: RenderedCites,
    state: PlaceState,
    pending: Vec<String>,
}

/// `/^\\begin{figure}\[.*?\]$/`.
fn is_begin_figure(line: &str) -> bool {
    line.strip_prefix("\\begin{figure}[")
        .is_some_and(|r| r.ends_with(']') && !r.contains(is_line_terminator))
}

/// `/^\\end{figure}\%?$/`.
fn is_end_figure(line: &str) -> bool {
    line == "\\end{figure}" || line == "\\end{figure}%"
}

impl LineProcessor for PlaceBibliography {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        match self.state {
            PlaceState::Scanning => {
                if is_begin_figure(line) {
                    self.state = PlaceState::InFigure;
                }
            }
            PlaceState::InFigure => {
                if line.starts_with("\\sidecaption{") {
                    self.state = PlaceState::InSidecaption;
                } else if is_end_figure(line) {
                    self.state = PlaceState::Scanning;
                }
            }
            PlaceState::InSidecaption => {
                if is_end_figure(line) {
                    self.state = PlaceState::Scanning;
                }
            }
        }

        if self.state == PlaceState::Scanning && !self.pending.is_empty() {
            let mut parts = vec![
                line.to_string(),
                "\n\\begin{CSLReferences}{2}{0}".to_string(),
            ];
            parts.append(&mut self.pending);
            parts.push("\\end{CSLReferences}\n".to_string());
            return Ok(Some(parts.join("\n")));
        }

        let cites = self.cites.borrow();
        let state = self.state;
        let pending = &mut self.pending;
        Ok(Some(replace_cites(line, |key| match cites.get(key) {
            Some(entry) if state == PlaceState::InSidecaption && !entry.is_empty() => {
                pending.push(entry[0].clone());
                let mut parts = vec![String::new()];
                parts.extend(entry[1..].iter().cloned());
                parts.join("\n")
            }
            Some(entry) => {
                let mut parts = vec!["\n\\begin{CSLReferences}{2}{0}".to_string()];
                parts.extend(entry.iter().cloned());
                parts.push("\\end{CSLReferences}\n".to_string());
                parts.join("\n")
            }
            None => key.to_string(),
        })))
    }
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

    // ---- the citeproc margin-citation slots (plan 3.1) ----

    /// The shape of Pandoc's (and q2's) citeproc bibliography block in LaTeX output.
    const CITEPROC_TEX: &str = "\
Body text{?quarto-cite:b}.
\\protect\\phantomsection\\label{refs}
\\begin{CSLReferences}{1}{1}
\\bibitem[\\citeproctext]{ref-a}
Anonymous. 1738. \\emph{A}.

\\bibitem[\\citeproctext]{ref-b}
Borges. 1941. \\emph{B}.
Second line.

\\end{CSLReferences}
After.
";

    fn index(text: &str) -> (String, RenderedCites) {
        let cites = RenderedCites::default();
        let out = run(index_and_suppress_citeproc_bibliography(&cites), text);
        (out, cites)
    }

    #[test]
    fn index_removes_the_bibliography_and_stores_entries_by_key() {
        let (out, cites) = index(CITEPROC_TEX);
        assert_eq!(out, "Body text{?quarto-cite:b}.\nAfter.\n");
        let cites = cites.borrow();
        assert_eq!(
            cites["a"],
            vec![
                "\\bibitem[\\citeproctext]{ref-a}".to_string(),
                "Anonymous. 1738. \\emph{A}.".to_string()
            ]
        );
        assert_eq!(
            cites["b"],
            vec![
                "\\bibitem[\\citeproctext]{ref-b}".to_string(),
                "Borges. 1941. \\emph{B}.".to_string(),
                "Second line.".to_string()
            ]
        );
    }

    #[test]
    fn index_accepts_the_refs_start_without_protect() {
        let text = "\\phantomsection\\label{refs}\n\\bibitem[\\citeproctext]{ref-k}\ntext\n\\end{CSLReferences}\nx\n";
        let (out, cites) = index(text);
        assert_eq!(out, "x\n");
        assert!(cites.borrow().contains_key("k"));
    }

    #[test]
    fn index_leaves_text_without_a_bibliography_alone() {
        let text = "a\n\\end{CSLReferences}\nb\n";
        let (out, cites) = index(text);
        assert_eq!(out, text);
        assert!(cites.borrow().is_empty());
    }

    #[test]
    fn clean_references_chapter_eats_the_heading_and_its_toc_and_mark_lines() {
        let text = "\\chapter*{References}\\label{references}\n\\addcontentsline{toc}{chapter}{References}\n\\markboth{References}{References}\nkeep\n\\chapter{Other}\\label{other}\n";
        assert_eq!(
            run(clean_references_chapter(), text),
            "keep\n\\chapter{Other}\\label{other}\n"
        );
    }

    #[test]
    fn clean_references_chapter_leaves_other_lines_before_a_heading() {
        let text = "\\addcontentsline{toc}{chapter}{References}\n";
        assert_eq!(run(clean_references_chapter(), text), text);
    }

    fn placed(text: &str, entries: &[(&str, &[&str])]) -> String {
        let cites = RenderedCites::default();
        for (k, lines) in entries {
            cites
                .borrow_mut()
                .insert(k.to_string(), lines.iter().map(|l| l.to_string()).collect());
        }
        run(place_citeproc_bibliography(&cites), text)
    }

    const ENTRY: &[&str] = &["\\bibitem[\\citeproctext]{ref-a}", "Anonymous. 1738."];

    #[test]
    fn place_replaces_a_placeholder_with_a_csl_references_block() {
        assert_eq!(
            placed("x{?quarto-cite:a}y\n", &[("a", ENTRY)]),
            "x\n\\begin{CSLReferences}{2}{0}\n\\bibitem[\\citeproctext]{ref-a}\nAnonymous. 1738.\n\\end{CSLReferences}\ny\n"
        );
    }

    #[test]
    fn place_turns_a_missing_key_into_the_bare_key_text() {
        assert_eq!(placed("x{?quarto-cite:nope}y\n", &[]), "xnopey\n");
    }

    #[test]
    fn place_inside_a_figure_replaces_in_line() {
        let text = "\\begin{figure}[htbp]\n{?quarto-cite:a}\n\\end{figure}\n";
        let out = placed(text, &[("a", ENTRY)]);
        assert!(
            out.contains("\\begin{CSLReferences}{2}{0}\n\\bibitem"),
            "{out}"
        );
        assert!(out.ends_with("\\end{figure}\n"), "{out}");
    }

    #[test]
    fn place_in_a_sidecaption_holds_the_first_line_until_the_figure_ends() {
        let text =
            "\\begin{figure}[htbp]\n\\sidecaption{Cap {?quarto-cite:a}}\n\\end{figure}\nnext\n";
        let out = placed(text, &[("a", ENTRY)]);
        // In the caption only the entry's later lines remain (the held first line is the
        // `\bibitem`), and the block follows the figure's end line.
        assert_eq!(
            out,
            "\\begin{figure}[htbp]\n\\sidecaption{Cap \nAnonymous. 1738.}\n\\end{figure}\n\n\\begin{CSLReferences}{2}{0}\n\\bibitem[\\citeproctext]{ref-a}\n\\end{CSLReferences}\n\nnext\n"
        );
    }

    #[test]
    fn place_state_returns_to_scanning_after_a_figure() {
        let text = "\\begin{figure}[h]\n\\end{figure}%\n{?quarto-cite:a}\n";
        let out = placed(text, &[("a", ENTRY)]);
        assert!(out.ends_with("\\end{CSLReferences}\n\n"), "{out}");
    }

    #[test]
    fn index_then_place_round_trips_a_citeproc_document() {
        let cites = RenderedCites::default();
        let after = run(
            index_and_suppress_citeproc_bibliography(&cites),
            CITEPROC_TEX,
        );
        let out = run(place_citeproc_bibliography(&cites), &after);
        assert!(!out.contains("quarto-cite"), "{out}");
        assert!(out.contains("Borges. 1941."), "{out}");
        assert!(!out.contains("phantomsection"), "{out}");
    }
}
