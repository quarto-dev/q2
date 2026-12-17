//! Plan 4.4's slots: the side caption, the table column margin, footnotes to sidenotes, the
//! caption footnote lifter and the table sidenotes (pass 1) and longtable sidenotes (pass 2).
//!
//! **Why text passes.** The vendored Lua emits marker comments (`%quartopost-sidecaption-...`,
//! `% quarto-tables-in-margin-...`) and Pandoc writes `\footnote{` itself; the rewrites depend
//! on Pandoc's LaTeX writer output (longtable column specs, the figure environment), so they stay
//! text passes (D21). The footnote-to-sidenote conversion could be an earlier `Finalization`
//! transform on the AST (a `Note` becomes a raw `\sidenote`), but the table and caption
//! processors that follow it consume Pandoc's table and figure output and need the literal
//! `\sidenote{\footnotesize ` text anyway. Decision: it stays a faithful text pass.
//!
//! The capture processors (the caption lifter and the table sidenotes) join the captured lines
//! with `\n` and return the result as one "line" (see the module contract in
//! [`super`]). Like Quarto 1's they drop the captured lines when the file ends inside the
//! environment: a processor has no end of file hook, and Pandoc always closes the environment.

use super::{FixupError, LineProcessor};

const SIDECAPTION_BEGIN: &str = "%quartopost-sidecaption-206BE349";
const SIDECAPTION_END: &str = "%/quartopost-sidecaption-206BE349";

/// `kbeginLongTablesideCap` (`format-pdf.ts:1273-1282`).
const BEGIN_LONGTABLE_SIDE_CAP: &str = "{
\\makeatletter
\\def\\LT@makecaption#1#2#3{%
  \\noalign{\\smash{\\hbox{\\kern\\textwidth\\rlap{\\kern\\marginparsep
  \\parbox[t]{\\marginparwidth}{%
    \\footnotesize{%
      \\vspace{(1.1\\baselineskip)}
    #1{#2: }\\ignorespaces #3}}}}}}%
    }
\\makeatother";

/// `sidecaptionLineProcessor` (`format-pdf.ts:527-548`): the begin marker line (any line that
/// starts with it) becomes the `\LT@makecaption` redefinition block, the end marker line becomes
/// `}`, and the lines between pass through.
pub fn sidecaption() -> Box<dyn LineProcessor> {
    Box::new(Sidecaption { replacing: false })
}

struct Sidecaption {
    replacing: bool,
}

impl LineProcessor for Sidecaption {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if !self.replacing {
            if line.starts_with(SIDECAPTION_BEGIN) {
                self.replacing = true;
                return Ok(Some(BEGIN_LONGTABLE_SIDE_CAP.to_string()));
            }
        } else if line.starts_with(SIDECAPTION_END) {
            self.replacing = false;
            return Ok(Some("}".to_string()));
        }
        Ok(Some(line.to_string()))
    }
}

const MARGIN_TABLES_BEGIN: &str = "% quarto-tables-in-margin-AB1927C9:begin";
const MARGIN_TABLES_END: &str = "% quarto-tables-in-margin-AB1927C9:end";
const COLUMN_SPEC: &str = "p{(\\columnwidth - ";

/// `/^(.*)p{\(\\columnwidth - (\d+\\tabcolsep\).*$)/` on one line: the last
/// `p{(\columnwidth - ` followed by digits and `\tabcolsep)` (the regex's greedy prefix), as
/// `(prefix, rest)` where `rest` starts at the digits.
fn match_longtable_size(line: &str) -> Option<(&str, &str)> {
    let mut end = line.len();
    while let Some(pos) = line[..end].rfind(COLUMN_SPEC) {
        let rest = &line[pos + COLUMN_SPEC.len()..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && rest[digits..].starts_with("\\tabcolsep)") {
            return Some((&line[..pos], rest));
        }
        // continue the search strictly before this occurrence
        end = pos;
    }
    None
}

/// `tableColumnMarginLineProcessor` (`format-pdf.ts:723-767`): between the begin and end markers
/// (both eaten), inside a `\begin{longtable}` span, widen each `p{(\columnwidth - N\tabcolsep)`
/// column spec to `p{(\marginparwidth + \marginparsep + \columnwidth - N\tabcolsep)`. The
/// `\begin{longtable}` line itself is not widened (it only switches state), as in Quarto 1.
pub fn table_column_margin() -> Box<dyn LineProcessor> {
    Box::new(TableColumnMargin {
        state: ColumnState::LookingForBoundaries,
    })
}

enum ColumnState {
    LookingForBoundaries,
    LookingForTables,
    Processing,
}

struct TableColumnMargin {
    state: ColumnState,
}

impl LineProcessor for TableColumnMargin {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        match self.state {
            ColumnState::LookingForBoundaries => {
                if line == MARGIN_TABLES_BEGIN {
                    self.state = ColumnState::LookingForTables;
                    return Ok(None);
                }
                Ok(Some(line.to_string()))
            }
            ColumnState::LookingForTables => {
                if line.starts_with("\\begin{longtable}") {
                    self.state = ColumnState::Processing;
                    Ok(Some(line.to_string()))
                } else if line == MARGIN_TABLES_END {
                    self.state = ColumnState::LookingForBoundaries;
                    Ok(None)
                } else {
                    Ok(Some(line.to_string()))
                }
            }
            ColumnState::Processing => {
                if line.starts_with("\\end{longtable}") {
                    self.state = ColumnState::LookingForTables;
                    return Ok(Some(line.to_string()));
                }
                Ok(Some(match match_longtable_size(line) {
                    Some((prefix, rest)) => format!(
                        "{prefix}p{{(\\marginparwidth + \\marginparsep + \\columnwidth - {rest}"
                    ),
                    None => line.to_string(),
                }))
            }
        }
    }
}

/// `sideNoteLineProcessor` (`format-pdf.ts:1020-1024`): every `\footnote{` on a line becomes
/// `\sidenote{\footnotesize `. Registered only under `reference-location: margin`.
pub fn side_notes() -> Box<dyn LineProcessor> {
    Box::new(SideNotes)
}

struct SideNotes;

impl LineProcessor for SideNotes {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        Ok(Some(
            line.replace("\\footnote{", "\\sidenote{\\footnotesize "),
        ))
    }
}

/// `readBalancedCommand` (`format-pdf.ts:555-571`): the prefix of `latex` up to and including
/// the brace that closes the first `{`. Braces are counted without regard for escapes. When the
/// brace never closes, the whole string.
fn read_balanced_command(latex: &str) -> &str {
    let mut depth: i32 = 0;
    let mut entered = false;
    for (i, c) in latex.char_indices() {
        if c == '{' {
            depth += 1;
            entered = true;
        } else if c == '}' {
            depth -= 1;
        }
        if entered && depth == 0 {
            return &latex[..i + c.len_utf8()];
        }
    }
    latex
}

/// `s.slice(start, s.length - 1)` of the TypeScript: drop `start` bytes (an ASCII command
/// prefix) and the last character.
fn inner(command: &str, prefix_len: usize) -> &str {
    let end = command.char_indices().next_back().map_or(0, |(i, _)| i);
    if end <= prefix_len {
        ""
    } else {
        &command[prefix_len..end]
    }
}

/// `processElementCaptionFootnotes` (`format-pdf.ts:584-669`): lift the footnotes out of the
/// `\caption{...}` of a captured element and place them after it.
fn process_element_caption_footnotes(figure: &str) -> String {
    const FOOTNOTE: &str = "\\footnote{";
    const CAPTION: &str = "\\caption{";
    let Some(caption_index) = figure.find(CAPTION) else {
        return figure.to_string();
    };
    let caption_start = &figure[caption_index..];
    let caption_latex = read_balanced_command(caption_start);
    let figure_suffix = &caption_start[caption_latex.len()..];
    let mut contents = inner(caption_latex, CAPTION.len());
    if !contents.contains(FOOTNOTE) {
        return figure.to_string();
    }
    let mut caption_text = String::new();
    let mut caption_with_note = String::new();
    let mut footnotes: Vec<&str> = Vec::new();
    while let Some(pos) = contents.find(FOOTNOTE) {
        let prefix = &contents[..pos];
        contents = &contents[pos..];
        caption_text.push_str(prefix);
        caption_with_note.push_str(prefix);
        let footnote = read_balanced_command(contents);
        contents = &contents[footnote.len()..];
        caption_with_note.push_str("\\footnotemark{}");
        footnotes.push(inner(footnote, FOOTNOTE.len()));
    }
    caption_text.push_str(contents);
    caption_with_note.push_str(contents);

    let mut out = String::new();
    out.push_str(&figure[..caption_index]);
    out.push_str(&format!("\\caption[{caption_text}]{{{caption_with_note}}}"));
    out.push_str(figure_suffix);
    out.push('\n');
    if footnotes.len() > 1 {
        out.push_str(&format!(
            "\\addtocounter{{footnote}}{{-{}}}",
            footnotes.len() - 1
        ));
    }
    for (i, note) in footnotes.iter().enumerate() {
        out.push_str(&format!("\\footnotetext{{{note}}}"));
        if footnotes.len() > 1 && i < footnotes.len() - 1 {
            out.push_str("\\addtocounter{footnote}{1}");
        }
    }
    out
}

/// A capture-and-callback processor (`sideNoteProcessor`, `format-pdf.ts:865-899`): from a line
/// that starts with `begin` through the next line `end` accepts, the lines are eaten, then
/// joined with `\n` and replaced by `callback`'s result as one "line".
struct Capture {
    begin: fn(&str) -> bool,
    end: fn(&str) -> bool,
    callback: Box<dyn Fn(&str) -> String>,
    captured: Option<Vec<String>>,
}

impl LineProcessor for Capture {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        match &mut self.captured {
            None => {
                if (self.begin)(line) {
                    self.captured = Some(vec![line.to_string()]);
                    Ok(None)
                } else {
                    Ok(Some(line.to_string()))
                }
            }
            Some(lines) => {
                lines.push(line.to_string());
                if (self.end)(line) {
                    let text = lines.join("\n");
                    self.captured = None;
                    Ok(Some((self.callback)(&text)))
                } else {
                    Ok(None)
                }
            }
        }
    }
}

/// `/^\\end{figure}%*$/`-style: `prefix` followed only by `%` characters.
fn is_end_line(line: &str, prefix: &str) -> bool {
    line.strip_prefix(prefix)
        .is_some_and(|rest| rest.bytes().all(|b| b == b'%'))
}

/// `captionFootnoteLineProcessor` (`format-pdf.ts:769-798`): capture `\begin{figure}` through
/// `\end{figure}` and lift caption footnotes below the figure.
pub fn caption_footnotes() -> Box<dyn LineProcessor> {
    Box::new(Capture {
        begin: |l| l.starts_with("\\begin{figure}"),
        end: |l| is_end_line(l, "\\end{figure}"),
        callback: Box::new(process_element_caption_footnotes),
        captured: None,
    })
}

/// `processSideNotes` (`format-pdf.ts:800-863`): replace each `\sidenote{\footnotesize ...}` in
/// `text` with `\sidenotemark{}` and write the contents as `\sidenotetext{...}` after the first
/// `end_marker`. The closing brace is the first unescaped `}` (a backslash escapes the next
/// character; two backslashes in a row do not cancel, as in the TypeScript).
///
/// Quarto 1 loops forever when a sidenote has no closing brace, and when the only brace after it
/// is the one of `end_marker` it would swallow the marker into the note. The port looks for the
/// closing brace only before `end_marker`; when there is none it stops scanning, leaves that text
/// and everything after it unchanged, and still places the sidenotes found so far. When
/// `end_marker` does not occur, the sidenote texts go at the end.
fn move_side_notes(text: &str, end_marker: &str) -> String {
    const MARKER: &str = "\\sidenote{\\footnotesize ";
    let mut rest = text;
    let mut out = String::new();
    let mut notes: Vec<&str> = Vec::new();
    while let Some(pos) = rest.find(MARKER) {
        let after = &rest[pos + MARKER.len()..];
        let mut escaped = false;
        let mut close = None;
        // The brace of the end marker is not a sidenote's closing brace: scan only the text
        // before the marker, so a sidenote that never closes inside the environment stays as is.
        let scan = &after[..after.find(end_marker).unwrap_or(after.len())];
        for (i, ch) in scan.char_indices() {
            if ch == '\\' {
                escaped = true;
            } else if !escaped && ch == '}' {
                close = Some(i);
                break;
            } else {
                escaped = false;
            }
        }
        let Some(close) = close else {
            break;
        };
        out.push_str(&rest[..pos]);
        out.push_str("\\sidenotemark{}");
        notes.push(&after[..close]);
        rest = &after[close + 1..];
    }
    let (prefix, suffix) = match rest.find(end_marker) {
        Some(p) => rest.split_at(p + end_marker.len()),
        None => (rest, ""),
    };
    out.push_str(prefix);
    for note in notes {
        out.push_str(&format!("\\sidenotetext{{{note}}}\n"));
    }
    out.push_str(suffix);
    out
}

/// `tableSidenoteProcessor` (`format-pdf.ts:907`): capture `\begin{table}` through
/// `\end{table}` and move the sidenotes out of the table.
pub fn table_sidenotes() -> Box<dyn LineProcessor> {
    Box::new(Capture {
        begin: |l| l.starts_with("\\begin{table}"),
        end: |l| is_end_line(l, "\\end{table}"),
        callback: Box::new(|t| move_side_notes(t, "\\end{table}")),
        captured: None,
    })
}

/// `longTableSidenoteProcessor` (`format-pdf.ts:901`), pass 2: the same for `longtable`.
pub fn longtable_sidenotes() -> Box<dyn LineProcessor> {
    Box::new(Capture {
        begin: |l| l.starts_with("\\begin{longtable}"),
        end: |l| is_end_line(l, "\\end{longtable}"),
        callback: Box::new(|t| move_side_notes(t, "\\end{longtable}")),
        captured: None,
    })
}

#[cfg(test)]
mod tests {
    //! Unit-level tests of each processor on `.tex` text (plan 4.4), from the TypeScript in
    //! `format-pdf.ts`. They need no Pandoc.

    use super::*;
    use crate::tex_fixup::{FixupFlags, fixup_tex};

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

    // ---- side caption ----

    #[test]
    fn sidecaption_markers_become_the_makecaption_block_and_a_closing_brace() {
        let input = "a\n%quartopost-sidecaption-206BE349\n\\begin{longtable}\nx\n%/quartopost-sidecaption-206BE349\nb\n";
        let out = run(sidecaption(), input);
        assert!(
            out.starts_with("a\n{\n\\makeatletter\n\\def\\LT@makecaption#1#2#3{%\n"),
            "{out}"
        );
        assert!(out.contains("#1{#2: }\\ignorespaces #3}}}}}}%\n    }\n\\makeatother\n\\begin{longtable}\nx\n}\nb\n"), "{out}");
        assert!(!out.contains("quartopost"), "{out}");
    }

    // ---- table column margin ----

    #[test]
    fn table_column_margin_widens_only_longtable_column_specs_between_the_markers() {
        let input = "\
\\begin{longtable}[]{@{}p{(\\columnwidth - 2\\tabcolsep) * \\real{0.5}}@{}}
% quarto-tables-in-margin-AB1927C9:begin
\\begin{longtable}[]{@{}p{(\\columnwidth - 2\\tabcolsep) * \\real{0.5}}@{}}
\\caption{c}
p{(\\columnwidth - 2\\tabcolsep) * \\real{0.5}}
\\end{longtable}
p{(\\columnwidth - 2\\tabcolsep) * \\real{0.5}}
% quarto-tables-in-margin-AB1927C9:end
p{(\\columnwidth - 2\\tabcolsep) * \\real{0.5}}
";
        let out = run(table_column_margin(), input);
        let wide =
            "p{(\\marginparwidth + \\marginparsep + \\columnwidth - 2\\tabcolsep) * \\real{0.5}}";
        let narrow = "p{(\\columnwidth - 2\\tabcolsep) * \\real{0.5}}";
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 7, "{out}");
        // before the begin marker: untouched
        assert!(lines[0].contains(narrow));
        // the `\\begin{longtable}` line only switches state: not widened
        assert!(lines[1].contains(narrow), "{out}");
        assert_eq!(lines[2], "\\caption{c}");
        // inside the longtable, a bare spec line is widened
        assert_eq!(lines[3], wide);
        assert_eq!(lines[4], "\\end{longtable}");
        // after the longtable but before the end marker: untouched
        assert_eq!(lines[5], narrow);
        // after the end marker: untouched
        assert_eq!(lines[6], narrow);
        assert!(!out.contains("AB1927C9"), "{out}");
    }

    // ---- footnote to sidenote ----

    #[test]
    fn side_notes_replaces_every_footnote_on_a_line() {
        let out = run(side_notes(), "a\\footnote{x} b\\footnote{y}\n");
        assert_eq!(
            out,
            "a\\sidenote{\\footnotesize x} b\\sidenote{\\footnotesize y}\n"
        );
    }

    // ---- caption footnotes ----

    #[test]
    fn caption_footnote_is_lifted_below_the_figure() {
        let input = "\\begin{figure}\n\\includegraphics{a.png}\n\\caption{Cap\\footnote{Note one.} text}\n\\end{figure}\nafter\n";
        let out = run(caption_footnotes(), input);
        assert_eq!(
            out,
            "\\begin{figure}\n\\includegraphics{a.png}\n\\caption[Cap text]{Cap\\footnotemark{} text}\n\\end{figure}\n\\footnotetext{Note one.}\nafter\n"
        );
    }

    #[test]
    fn caption_with_several_footnotes_adjusts_the_counter() {
        let input =
            "\\begin{figure}\n\\caption{A\\footnote{one}B\\footnote{two}C}\n\\end{figure}\n";
        let out = run(caption_footnotes(), input);
        assert!(
            out.contains("\\caption[ABC]{A\\footnotemark{}B\\footnotemark{}C}"),
            "{out}"
        );
        assert!(
            out.ends_with("\\end{figure}\n\\addtocounter{footnote}{-1}\\footnotetext{one}\\addtocounter{footnote}{1}\\footnotetext{two}\n"),
            "{out}"
        );
    }

    #[test]
    fn figure_without_caption_footnote_is_unchanged() {
        let input = "\\begin{figure}\n\\caption{Plain}\n\\end{figure}\n";
        assert_eq!(run(caption_footnotes(), input), input);
        let nocap = "\\begin{figure}\nx\n\\end{figure}\n";
        assert_eq!(run(caption_footnotes(), nocap), nocap);
    }

    /// Quarto 1 drops the lines a capture processor holds when the file ends inside the
    /// environment (`format-pdf.ts:769-798`). The port keeps that: a processor has no end of
    /// file hook (plan 4.1's contract), and Pandoc always closes the environment.
    #[test]
    fn a_capture_still_open_at_the_end_of_the_file_is_dropped_as_in_quarto_1() {
        let out = run(
            caption_footnotes(),
            "before\n\\begin{figure}\n\\caption{x}\n",
        );
        assert_eq!(out, "before\n");
        let out = run(table_sidenotes(), "before\n\\begin{table}\nx\n");
        assert_eq!(out, "before\n");
    }

    // ---- order ----

    /// Under margin references the footnote-to-sidenote processor runs first, so the lifter
    /// finds no `\footnote{` and lifts nothing.
    #[test]
    fn under_margin_references_the_caption_footnote_lifter_lifts_nothing() {
        let flags = FixupFlags {
            margin_references: true,
            ..FixupFlags::default()
        };
        let input = "\\begin{figure}\n\\caption{Cap\\footnote{Note.}}\n\\end{figure}\n";
        let (out, r) = fixup_tex(input, &flags);
        r.unwrap();
        assert_eq!(
            out,
            "\\begin{figure}\n\\caption{Cap\\sidenote{\\footnotesize Note.}}\n\\end{figure}\n"
        );
        // without margin references the lifter does its work
        let (out, r) = fixup_tex(input, &FixupFlags::default());
        r.unwrap();
        assert!(out.contains("\\footnotetext{Note.}"), "{out}");
    }

    // ---- sidenotes in tables ----

    #[test]
    fn table_sidenotes_move_after_the_table() {
        let input = "\\begin{table}\ncell\\sidenote{\\footnotesize Note A.} x\\sidenote{\\footnotesize B \\} c}\n\\end{table}\nafter\n";
        let out = run(table_sidenotes(), input);
        assert_eq!(
            out,
            "\\begin{table}\ncell\\sidenotemark{} x\\sidenotemark{}\n\\end{table}\\sidenotetext{Note A.}\n\\sidenotetext{B \\} c}\n\nafter\n"
        );
    }

    #[test]
    fn longtable_sidenotes_move_after_the_longtable() {
        let input = "\\begin{longtable}\ncell\\sidenote{\\footnotesize N.}\n\\end{longtable}\n";
        let out = run(longtable_sidenotes(), input);
        assert_eq!(
            out,
            "\\begin{longtable}\ncell\\sidenotemark{}\n\\end{longtable}\\sidenotetext{N.}\n\n"
        );
    }

    /// Quarto 1's scanner loops forever on a sidenote with no closing brace, or closes it at the
    /// brace of the end marker. The port stops and leaves the text unchanged.
    #[test]
    fn an_unclosed_sidenote_terminates_and_stays_unchanged() {
        let text = "\\begin{table}\na\\sidenote{\\footnotesize never closed\n\\end{table}";
        assert_eq!(move_side_notes(text, "\\end{table}"), text);
        let no_marker = "a\\sidenote{\\footnotesize never closed";
        assert_eq!(move_side_notes(no_marker, "\\end{table}"), no_marker);
    }

    #[test]
    fn a_closed_sidenote_before_an_unclosed_one_is_still_moved() {
        let text = "a\\sidenote{\\footnotesize ok} b\\sidenote{\\footnotesize open\n\\end{table}";
        assert_eq!(
            move_side_notes(text, "\\end{table}"),
            "a\\sidenotemark{} b\\sidenote{\\footnotesize open\n\\end{table}\\sidenotetext{ok}\n"
        );
    }
}
