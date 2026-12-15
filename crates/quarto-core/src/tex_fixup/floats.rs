//! Plan 4.2's slots: the GUID definitions, the callout float hold and the bottom-captioned
//! longtable (`format-pdf.ts`).
//!
//! **Why text passes.** The GUID markers are emitted by the vendored `floatreftarget.lua`
//! (the `Table` handler of the float renderer) around the rendering of each `Cite` inside a
//! float table, because Pandoc's table writer needs a plain string where the citation
//! belongs; the definition is substituted back here. The callout float hold and the longtable
//! caption react to Pandoc's own LaTeX writer output (`\begin{figure}` inside `tcolorbox`, the
//! `longtable` caption lines), which no AST transform sees, so they stay text passes (D21).
//! The float hold alone could be an earlier `Finalization` transform on the callout's
//! `RawBlock`s; it stays a faithful port because the `tcolorbox` span is only known after the
//! writer has run.

use super::{FixupError, LineProcessor};

/// `guidsProcessor` (`format-pdf.ts:681-721`): remove each
/// `%quarto-define-uuid: <id>` ... `%quarto-end-define-uuid` block and substitute its text
/// for `<id>` on every later line.
///
/// The definition is the block's lines joined with no separator and trimmed, so it is a single
/// line and later processors see no new newlines. Each id is built (`uuid-N-uuid`) so that no id
/// is a prefix of another, which the plain substitution relies on. Unlike the TypeScript's
/// `replaceAll(string, string)`, the replacement text is literal: JavaScript would read `$&`
/// or `$$` in a definition as a replacement pattern.
pub fn guids() -> Box<dyn LineProcessor> {
    Box::new(Guids::default())
}

#[derive(Default)]
struct Guids {
    /// The id and the definition lines of the block being read, if inside one.
    open: Option<(String, Vec<String>)>,
    definitions: Vec<(String, String)>,
}

const DEFINE_START: &str = "%quarto-define-uuid: ";
const DEFINE_END: &str = "%quarto-end-define-uuid";

impl LineProcessor for Guids {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        match &mut self.open {
            None => {
                if let Some(rest) = line.strip_prefix(DEFINE_START) {
                    // `/^%quarto-define-uuid:\s*/` then `trim()`.
                    self.open = Some((rest.trim().to_string(), Vec::new()));
                    return Ok(None);
                }
                let mut line = line.to_string();
                for (key, value) in &self.definitions {
                    line = line.replace(key.as_str(), value);
                }
                Ok(Some(line))
            }
            Some((id, contents)) => {
                if line == DEFINE_END {
                    let definition = contents.concat().trim().to_string();
                    self.definitions.push((std::mem::take(id), definition));
                    self.open = None;
                } else {
                    contents.push(line.to_string());
                }
                Ok(None)
            }
        }
    }
}

/// `calloutFloatHoldLineProcessor` (`format-pdf.ts:913-939`): inside a `\begin{tcolorbox}` to
/// `\end{tcolorbox}` span, the whole lines `\begin{figure}` and `\begin{codelisting}` become
/// `\begin{figure}[H]` and `\begin{codelisting}[H]`, so a float stays inside its callout.
///
/// There are two states, not a depth: the first `\end{tcolorbox}` ends the span.
pub fn callout_float_hold() -> Box<dyn LineProcessor> {
    Box::new(CalloutFloatHold { inside: false })
}

struct CalloutFloatHold {
    inside: bool,
}

impl LineProcessor for CalloutFloatHold {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if !self.inside {
            self.inside = line.starts_with("\\begin{tcolorbox}");
            return Ok(Some(line.to_string()));
        }
        if line.starts_with("\\end{tcolorbox}") {
            self.inside = false;
            return Ok(Some(line.to_string()));
        }
        Ok(Some(match line {
            "\\begin{figure}" => "\\begin{figure}[H]".to_string(),
            "\\begin{codelisting}" => "\\begin{codelisting}[H]".to_string(),
            _ => line.to_string(),
        }))
    }
}

/// `longtableBottomCaptionProcessor` (`format-pdf.ts:1026-1072`): inside a `longtable`, take
/// the caption out where Pandoc writes it (the head) and write it again after the table body:
/// before `\endlastfoot` when there is one (preceded by a `\tabularnewline`), otherwise before
/// `\end{longtable}`. A caption still pending at `\end{document}` is written before it.
///
/// A caption is one line ending in `\tabularnewline` or `\\` after `\caption{...}`, or it starts
/// at a `\caption` line and runs, through later lines, up to the line that ends in
/// `\tabularnewline`.
pub fn longtable_bottom_caption() -> Box<dyn LineProcessor> {
    Box::new(LongtableBottomCaption::default())
}

#[derive(Default)]
struct LongtableBottomCaption {
    scanning: bool,
    capturing: bool,
    caption: Option<String>,
}

const TABULARNEWLINE: &str = "\\tabularnewline";

/// `/^\\caption.*?\\tabularnewline$/`: the two literals must not overlap.
fn is_complete_caption_line(line: &str) -> bool {
    let min = "\\caption".len() + TABULARNEWLINE.len();
    line.len() >= min && line.starts_with("\\caption") && line.ends_with(TABULARNEWLINE)
}

/// `/^\\caption{.*}\\\\$/`.
fn is_braced_caption_with_line_break(line: &str) -> bool {
    let min = "\\caption{".len() + "}\\\\".len();
    line.len() >= min && line.starts_with("\\caption{") && line.ends_with("}\\\\")
}

impl LineProcessor for LongtableBottomCaption {
    fn process(&mut self, line: &str) -> Result<Option<String>, FixupError> {
        if line.starts_with("\\end{document}")
            && let Some(caption) = &self.caption
        {
            return Ok(Some(format!("{caption}\n{line}")));
        }
        if !self.scanning {
            self.scanning = line.starts_with("\\begin{longtable}");
            return Ok(Some(line.to_string()));
        }
        if self.capturing {
            let caption = self.caption.get_or_insert_with(String::new);
            caption.push('\n');
            caption.push_str(line);
            self.capturing = !line.ends_with(TABULARNEWLINE);
            return Ok(None);
        }
        if is_complete_caption_line(line) || is_braced_caption_with_line_break(line) {
            self.caption = Some(line.to_string());
            return Ok(None);
        }
        if line.starts_with("\\caption") {
            self.caption = Some(line.to_string());
            self.capturing = true;
            return Ok(None);
        }
        if line.starts_with("\\endlastfoot") {
            if let Some(caption) = self.caption.take() {
                return Ok(Some(format!("\\tabularnewline\n{caption}\n{line}")));
            }
        } else if line == "\\end{longtable}" {
            self.scanning = false;
            if let Some(caption) = self.caption.take() {
                return Ok(Some(format!("{caption}\n{line}")));
            }
        }
        Ok(Some(line.to_string()))
    }
}

#[cfg(test)]
mod tests {
    //! Unit-level tests of the three processors on `.tex` text (plan 4.2), each from the
    //! TypeScript in `format-pdf.ts`. They need no Pandoc.

    use super::*;

    /// Run one processor over `text` the way `process_lines` does (one pass, `\n` after each
    /// output line).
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

    const ID1: &str = "85b77c8a-261c-4f58-9b04-f21c67e0a758-1-85b77c8a-261c-4f58-9b04-f21c67e0a758";
    const ID2: &str = "85b77c8a-261c-4f58-9b04-f21c67e0a758-2-85b77c8a-261c-4f58-9b04-f21c67e0a758";

    // ---- GUIDs ----

    #[test]
    fn guid_definition_is_removed_and_later_occurrences_are_replaced() {
        let input = format!(
            "before\n%quarto-define-uuid: {ID1}\n\\citep{{knuth84}}\n%quarto-end-define-uuid\nThe TeXbook & {ID1} \\\\\nafter\n"
        );
        assert_eq!(
            run(guids(), &input),
            "before\nThe TeXbook & \\citep{knuth84} \\\\\nafter\n"
        );
    }

    #[test]
    fn guid_definition_lines_are_joined_and_trimmed() {
        // `guidContents.join("").trim()`: no separator, then the ends are trimmed.
        let input = format!(
            "%quarto-define-uuid: {ID1}\n\\citep[p. 3]{{a,\nb}}\n\n%quarto-end-define-uuid\nx {ID1} y\n"
        );
        assert_eq!(run(guids(), &input), "x \\citep[p. 3]{a,b} y\n");
    }

    #[test]
    fn guid_id_is_the_trimmed_remainder_after_the_marker() {
        let input =
            format!("%quarto-define-uuid:    {ID1}  \nX\n%quarto-end-define-uuid\n[{ID1}]\n");
        assert_eq!(run(guids(), &input), "[X]\n");
    }

    #[test]
    fn guid_several_definitions_apply_to_every_later_line() {
        let input = format!(
            "%quarto-define-uuid: {ID1}\nA\n%quarto-end-define-uuid\n%quarto-define-uuid: {ID2}\nB\n%quarto-end-define-uuid\n{ID1}&{ID2}\nlater {ID2}\n"
        );
        assert_eq!(run(guids(), &input), "A&B\nlater B\n");
    }

    #[test]
    fn guid_does_not_touch_lines_before_the_definition() {
        let input = format!("{ID1}\n%quarto-define-uuid: {ID1}\nA\n%quarto-end-define-uuid\n");
        assert_eq!(run(guids(), &input), format!("{ID1}\n"));
    }

    #[test]
    fn guid_end_marker_must_be_the_whole_line() {
        // Inside a definition only the exact end marker ends it; everything else is content.
        let input = format!(
            "%quarto-define-uuid: {ID1}\nA\n %quarto-end-define-uuid\nB\n%quarto-end-define-uuid\n{ID1}\n"
        );
        assert_eq!(run(guids(), &input), "A %quarto-end-define-uuidB\n");
    }

    #[test]
    fn guid_substitution_is_literal_not_a_regex_replacement_pattern() {
        // JavaScript's `replaceAll(string, string)` would read `$&` in a definition as a
        // replacement pattern; the port substitutes the text as written.
        let input = format!("%quarto-define-uuid: {ID1}\n$&$$\n%quarto-end-define-uuid\n{ID1}\n");
        assert_eq!(run(guids(), &input), "$&$$\n");
    }

    #[test]
    fn guid_unterminated_definition_eats_the_rest() {
        let input = format!("keep\n%quarto-define-uuid: {ID1}\nA\nB\n");
        assert_eq!(run(guids(), &input), "keep\n");
    }

    // ---- callout float hold ----

    #[test]
    fn float_hold_applies_only_inside_tcolorbox() {
        let input = "\\begin{figure}\nout\n\\end{figure}\n\\begin{tcolorbox}[a=b]\n\\begin{figure}\nx\n\\end{figure}\n\\begin{codelisting}\ny\n\\end{codelisting}\n\\end{tcolorbox}\n\\begin{figure}\nz\n\\begin{codelisting}\n";
        let expected = "\\begin{figure}\nout\n\\end{figure}\n\\begin{tcolorbox}[a=b]\n\\begin{figure}[H]\nx\n\\end{figure}\n\\begin{codelisting}[H]\ny\n\\end{codelisting}\n\\end{tcolorbox}\n\\begin{figure}\nz\n\\begin{codelisting}\n";
        assert_eq!(run(callout_float_hold(), input), expected);
    }

    #[test]
    fn float_hold_matches_the_whole_line_only() {
        // A figure with options, or with trailing text, is untouched.
        let input = "\\begin{tcolorbox}\n\\begin{figure}[htbp]\n\\begin{figure} \n\\begin{codelisting}[b]\n\\end{tcolorbox}\n";
        assert_eq!(run(callout_float_hold(), input), input);
    }

    #[test]
    fn float_hold_nested_boxes_leave_at_the_first_end() {
        // The state machine has two states, not a depth: the first `\end{tcolorbox}` ends it.
        let input = "\\begin{tcolorbox}\n\\begin{tcolorbox}\n\\end{tcolorbox}\n\\begin{figure}\n";
        assert_eq!(run(callout_float_hold(), input), input);
    }

    // ---- longtable bottom caption ----

    #[test]
    fn bottom_caption_single_line_moves_before_the_end_of_the_table() {
        let input = "\\begin{longtable}[]{@{}ll@{}}\n\\caption{Cap}\\label{tbl-a}\\tabularnewline\n\\toprule\\noalign{}\nA & B \\\\\n\\end{longtable}\n";
        let expected = "\\begin{longtable}[]{@{}ll@{}}\n\\toprule\\noalign{}\nA & B \\\\\n\\caption{Cap}\\label{tbl-a}\\tabularnewline\n\\end{longtable}\n";
        assert_eq!(run(longtable_bottom_caption(), input), expected);
    }

    #[test]
    fn bottom_caption_ending_in_a_line_break_counts_as_complete() {
        let input = "\\begin{longtable}[]{ll}\n\\caption{Cap}\\\\\nA & B \\\\\n\\end{longtable}\n";
        let expected =
            "\\begin{longtable}[]{ll}\nA & B \\\\\n\\caption{Cap}\\\\\n\\end{longtable}\n";
        assert_eq!(run(longtable_bottom_caption(), input), expected);
    }

    #[test]
    fn bottom_caption_spanning_several_lines_is_captured_to_its_tabularnewline() {
        // The shape Pandoc writes through the Lua float: the caption, a blank line, then
        // `\tabularnewline` on its own line.
        let input = "\\begin{longtable}[]{@{}ll@{}}\n\n\\caption{\\label{tbl-cite}A table}\n\n\\tabularnewline\n\n\\toprule\\noalign{}\nBook & Source \\\\\n\\midrule\\noalign{}\n\\endhead\n\\bottomrule\\noalign{}\n\\endlastfoot\nrow \\\\\n\n\\end{longtable}\n";
        let expected = "\\begin{longtable}[]{@{}ll@{}}\n\n\n\\toprule\\noalign{}\nBook & Source \\\\\n\\midrule\\noalign{}\n\\endhead\n\\bottomrule\\noalign{}\n\\tabularnewline\n\\caption{\\label{tbl-cite}A table}\n\n\\tabularnewline\n\\endlastfoot\nrow \\\\\n\n\\end{longtable}\n";
        assert_eq!(run(longtable_bottom_caption(), input), expected);
    }

    #[test]
    fn bottom_caption_is_placed_before_endlastfoot() {
        let input = "\\begin{longtable}[]{ll}\n\\caption{C}\\tabularnewline\n\\endfirsthead\n\\endlastfoot\nr \\\\\n\\end{longtable}\n";
        let expected = "\\begin{longtable}[]{ll}\n\\endfirsthead\n\\tabularnewline\n\\caption{C}\\tabularnewline\n\\endlastfoot\nr \\\\\n\\end{longtable}\n";
        assert_eq!(run(longtable_bottom_caption(), input), expected);
    }

    #[test]
    fn bottom_caption_without_a_caption_changes_nothing() {
        let input = "\\begin{longtable}[]{ll}\n\\endlastfoot\nr \\\\\n\\end{longtable}\ntext\n";
        assert_eq!(run(longtable_bottom_caption(), input), input);
    }

    #[test]
    fn bottom_caption_outside_a_longtable_is_untouched() {
        let input = "\\caption{Figure caption}\n\\end{longtable}\n";
        assert_eq!(run(longtable_bottom_caption(), input), input);
    }

    #[test]
    fn bottom_caption_tracks_each_table_separately() {
        let input = "\\begin{longtable}{l}\n\\caption{One}\\tabularnewline\nx\\\\\n\\end{longtable}\n\\begin{longtable}{l}\n\\caption{Two}\\tabularnewline\ny\\\\\n\\end{longtable}\n";
        let expected = "\\begin{longtable}{l}\nx\\\\\n\\caption{One}\\tabularnewline\n\\end{longtable}\n\\begin{longtable}{l}\ny\\\\\n\\caption{Two}\\tabularnewline\n\\end{longtable}\n";
        assert_eq!(run(longtable_bottom_caption(), input), expected);
    }

    #[test]
    fn bottom_caption_still_pending_at_end_of_document_is_flushed_there() {
        // A table that never closes: the caption is written before `\end{document}`.
        let input =
            "\\begin{longtable}{l}\n\\caption{Open}\\tabularnewline\nx\\\\\n\\end{document}\n";
        let expected =
            "\\begin{longtable}{l}\nx\\\\\n\\caption{Open}\\tabularnewline\n\\end{document}\n";
        assert_eq!(run(longtable_bottom_caption(), input), expected);
    }
}
