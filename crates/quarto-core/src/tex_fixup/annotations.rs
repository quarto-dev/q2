//! Plan 4.5's slots: the two code-annotation processors (`format-pdf.ts:1211-1271`).
//!
//! **Why text passes.** `codeAnnotationPostProcessor` reacts to what Pandoc's highlighter
//! (`\CommentTok{...}`) or, with highlighting off, the plain `% (N)` comment writes into the
//! `Shaded` or `Verbatim` blocks; no AST transform sees that output (D21). The list marker
//! `5CB6E08D-list-annote-N` is emitted by the vendored `code-annotation.lua`
//! (`latexListPlaceholder`) and resolved here. Both are faithful ports.
//!
//! The regular expressions are the JavaScript ones with two adjustments that keep the same
//! language: `.` excludes the four JavaScript line terminators, and `\d` and `\s` are written
//! as the ASCII digit class and JavaScript's whitespace set (which adds U+FEFF to Unicode
//! `White_Space`).

use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::{FixupError, LineProcessor};

/// The padding column of a plain annotation (`75` in the TypeScript).
const PLAIN_COLUMN: usize = 75;

/// `kCodeAnnotationRegex`: `(.*)\\CommentTok\{(.*?)[^\s]+? +\\textless\{\}(\d+)\\textgreater\{\}.*\}$`.
static HIGHLIGHTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^([^\n\r\u2028\u2029]*)\\CommentTok\{([^\n\r\u2028\u2029]*?)[^\s\x{FEFF}]+? +\\textless\{\}([0-9]+)\\textgreater\{\}[^\n\r\u2028\u2029]*\}$",
    )
    .expect("static regex")
});

/// `kCodePlainAnnotationRegex`: `(.*)% \((\d+)\)$`.
static PLAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([^\n\r\u2028\u2029]*)% \(([0-9]+)\)$").expect("static regex"));

/// `kListAnnotationRegex`: `(.*)5CB6E08D-list-annote-(\d+)(.*)`.
static LIST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([^\n\r\u2028\u2029]*)5CB6E08D-list-annote-([0-9]+)([^\n\r\u2028\u2029]*)")
        .expect("static regex")
});

/// `codeAnnotationPostProcessor` (`format-pdf.ts:1211-1260`).
///
/// A highlighted annotation line becomes the code up to the comment, then a right-aligned
/// circled number; a plain `% (N)` line becomes the code padded so that `(N)` ends at column 75.
/// A number equal to the previous annotation's collapses to the bare prefix, and the line
/// `\begin{Shaded}` (exactly) forgets the previous annotation.
pub fn code_annotation() -> Box<dyn LineProcessor> {
    Box::new(CodeAnnotation::default())
}

#[derive(Default)]
struct CodeAnnotation {
    last_annotation: Option<String>,
}

impl LineProcessor for CodeAnnotation {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if line == "\\begin{Shaded}" {
            self.last_annotation = None;
        }
        let last = &mut self.last_annotation;

        // Replace colorized code.
        let line = HIGHLIGHTED.replace(line, |caps: &Captures| {
            let (prefix, comment, number) = (&caps[1], &caps[2], &caps[3]);
            if last.as_deref() != Some(number) {
                *last = Some(number.to_string());
                let prefix = if comment.is_empty() {
                    prefix.to_string()
                } else {
                    // Something else is inside the comment: recreate it without the annotation.
                    format!("{prefix}\\CommentTok{{{comment}}}")
                };
                format!("{prefix}\\hspace*{{\\fill}}\\NormalTok{{\\circled{{{number}}}}}")
            } else {
                prefix.to_string()
            }
        });

        // Replace plain code.
        let line = PLAIN.replace(&line, |caps: &Captures| {
            let (prefix, number) = (&caps[1], &caps[2]);
            if last.as_deref() != Some(number) {
                *last = Some(number.to_string());
                let marker = format!("({number})");
                // JavaScript `length` counts UTF-16 code units.
                let width = prefix.encode_utf16().count() + marker.len();
                let padding = " ".repeat(PLAIN_COLUMN.saturating_sub(width));
                format!("{prefix}{padding}{marker}")
            } else {
                prefix.to_string()
            }
        });
        Ok(Some(line.into_owned()))
    }
}

/// `codeListAnnotationPostProcessor` (`format-pdf.ts:1262-1271`): `5CB6E08D-list-annote-N`
/// becomes `\circled{N}`, keeping what surrounds it on the line.
pub fn code_list_annotation() -> Box<dyn LineProcessor> {
    Box::new(CodeListAnnotation)
}

struct CodeListAnnotation;

impl LineProcessor for CodeListAnnotation {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        let line = LIST.replace(line, |caps: &Captures| {
            format!("{}\\circled{{{}}}{}", &caps[1], &caps[2], &caps[3])
        });
        Ok(Some(line.into_owned()))
    }
}

#[cfg(test)]
mod tests {
    //! Unit-level tests of the two processors on `.tex` text (plan 4.5), each expectation taken
    //! from running the TypeScript in `format-pdf.ts:1211-1271` under node. They need no Pandoc.

    use super::*;

    /// One processor over `text`, the way `process_lines` runs it.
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

    // ---- code_annotation, highlighted ----

    #[test]
    fn a_highlighted_annotation_becomes_a_right_aligned_circled_number() {
        let input = "\\NormalTok{x }\\CommentTok{\\# \\textless{}1\\textgreater{}}\n";
        assert_eq!(
            run(code_annotation(), input),
            "\\NormalTok{x }\\hspace*{\\fill}\\NormalTok{\\circled{1}}\n"
        );
    }

    #[test]
    fn remaining_comment_text_is_kept_in_a_comment_before_the_number() {
        let input = "\\CommentTok{\\# note \\textless{}2\\textgreater{}}\n";
        assert_eq!(
            run(code_annotation(), input),
            "\\CommentTok{\\# }\\hspace*{\\fill}\\NormalTok{\\circled{2}}\n"
        );
    }

    #[test]
    fn a_repeated_consecutive_number_collapses_to_the_prefix() {
        let input = "\\NormalTok{a }\\CommentTok{\\# \\textless{}1\\textgreater{}}\n\
                     \\NormalTok{b }\\CommentTok{\\# \\textless{}1\\textgreater{}}\n\
                     \\NormalTok{c }\\CommentTok{\\# \\textless{}2\\textgreater{}}\n";
        assert_eq!(
            run(code_annotation(), input),
            "\\NormalTok{a }\\hspace*{\\fill}\\NormalTok{\\circled{1}}\n\
             \\NormalTok{b }\n\
             \\NormalTok{c }\\hspace*{\\fill}\\NormalTok{\\circled{2}}\n"
        );
    }

    #[test]
    fn the_last_annotation_resets_at_begin_shaded() {
        let input = "\\NormalTok{a }\\CommentTok{\\# \\textless{}1\\textgreater{}}\n\
                     \\begin{Shaded}\n\
                     \\NormalTok{b }\\CommentTok{\\# \\textless{}1\\textgreater{}}\n";
        assert_eq!(
            run(code_annotation(), input),
            "\\NormalTok{a }\\hspace*{\\fill}\\NormalTok{\\circled{1}}\n\
             \\begin{Shaded}\n\
             \\NormalTok{b }\\hspace*{\\fill}\\NormalTok{\\circled{1}}\n"
        );
    }

    /// Only the exact line `\begin{Shaded}` resets (`line === "\\begin{Shaded}"`).
    #[test]
    fn a_line_that_merely_contains_begin_shaded_does_not_reset() {
        let input = "\\NormalTok{a }\\CommentTok{\\# \\textless{}1\\textgreater{}}\n\
                     \\begin{Shaded} \n\
                     \\NormalTok{b }\\CommentTok{\\# \\textless{}1\\textgreater{}}\n";
        assert_eq!(
            run(code_annotation(), input),
            "\\NormalTok{a }\\hspace*{\\fill}\\NormalTok{\\circled{1}}\n\
             \\begin{Shaded} \n\
             \\NormalTok{b }\n"
        );
    }

    // ---- code_annotation, plain ----

    fn plain(prefix: &str) -> String {
        run(code_annotation(), &format!("{prefix}% (3)\n"))
    }

    #[test]
    fn a_plain_annotation_is_padded_so_the_number_ends_at_column_75() {
        let out = plain("x = 1");
        assert_eq!(out, format!("x = 1{}(3)\n", " ".repeat(75 - 5 - 3)));
        assert_eq!(out.trim_end().chars().count(), 75);
    }

    /// `prefix.length` counts UTF-16 code units: a non-BMP character is two, a BMP character
    /// one. Node gives a 75-unit result for all three prefixes below.
    #[test]
    fn padding_counts_utf16_code_units() {
        // U+1F600 is two code units, so the prefix `😀 = 1` is 6 units (5 chars).
        let non_bmp = plain("\u{1F600} = 1");
        assert_eq!(
            non_bmp,
            format!("\u{1F600} = 1{}(3)\n", " ".repeat(75 - 6 - 3))
        );
        let bmp = plain("\u{e9} = 1");
        assert_eq!(bmp, format!("\u{e9} = 1{}(3)\n", " ".repeat(75 - 5 - 3)));
    }

    #[test]
    fn a_prefix_wider_than_the_column_gets_no_padding() {
        let long = "a".repeat(80);
        assert_eq!(plain(&long), format!("{long}(3)\n"));
    }

    #[test]
    fn a_plain_repeat_collapses_and_the_state_is_shared_with_the_highlighted_form() {
        let input =
            "x% (1)\ny% (1)\n\\NormalTok{z }\\CommentTok{\\# \\textless{}1\\textgreater{}}\n";
        let out = run(code_annotation(), input);
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].ends_with("(1)") && lines[0].len() == 75, "{out}");
        assert_eq!(lines[1], "y");
        assert_eq!(lines[2], "\\NormalTok{z }");
    }

    #[test]
    fn other_lines_pass_through() {
        let input = "\\begin{document}\nplain text (1)\n% (x)\n";
        assert_eq!(run(code_annotation(), input), input);
    }

    // ---- code_list_annotation ----

    #[test]
    fn the_list_marker_becomes_a_circled_number_keeping_prefix_and_suffix() {
        let input = "\\item[5CB6E08D-list-annote-1]\n  a 5CB6E08D-list-annote-12 b\nno marker\n";
        assert_eq!(
            run(code_list_annotation(), input),
            "\\item[\\circled{1}]\n  a \\circled{12} b\nno marker\n"
        );
    }
}
