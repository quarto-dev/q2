/*
 * presenter/raw_tex.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 9.2: decide whether a whole passthrough text is raw TeX.
 */

//! Whether a whole text is raw TeX, for the TeX targets (plan 9.2, epic D54).
//!
//! Pandoc runs its LaTeX parser behind a cheap gate; q2's qmd has no `raw_tex` extension, so a
//! bare `\newpage` is a parse error (`Q-2-41`). The presenter fences such text as `{=tex}`
//! instead. This is a deliberate subset of Pandoc's rule, with no parser: the trimmed text must
//! start with a backslash and a letter and be a sequence of complete units separated only by
//! whitespace. A unit is a command with balanced `{ }` and `[ ]` arguments, or a
//! `\begin{x}` ... `\end{x}` with matching nesting.

/// True when all of `text` is raw TeX under the rule above.
pub fn is_raw_tex(text: &str) -> bool {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.is_empty() {
        return false;
    }
    let mut i = 0;
    loop {
        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        if i >= chars.len() {
            return true;
        }
        match unit(&chars, i) {
            Some(next) => i = next,
            None => return false,
        }
    }
}

/// The index just past the unit that starts at `i`, or `None` when it is not a complete unit.
fn unit(s: &[char], i: usize) -> Option<usize> {
    if s.get(i) != Some(&'\\') || !s.get(i + 1).is_some_and(char::is_ascii_alphabetic) {
        return None;
    }
    let (name, mut j) = command_name(s, i);
    match name.as_str() {
        "begin" => environment(s, j),
        "end" => None,
        _ => {
            // Arguments follow the name, separated by at most spaces and tabs.
            loop {
                let mut k = j;
                while matches!(s.get(k), Some(' ' | '\t')) {
                    k += 1;
                }
                match s.get(k) {
                    Some('{' | '[') => j = group(s, k)?,
                    _ => return Some(j),
                }
            }
        }
    }
}

/// The name of the command whose backslash is at `i` (letters, then an optional `*`), and the
/// index after it.
fn command_name(s: &[char], i: usize) -> (String, usize) {
    let mut j = i + 1;
    let mut name = String::new();
    while let Some(c) = s.get(j).filter(|c| c.is_ascii_alphabetic()) {
        name.push(*c);
        j += 1;
    }
    if s.get(j) == Some(&'*') {
        j += 1;
    }
    (name, j)
}

/// The index after the balanced `{ }` or `[ ]` group that opens at `i`. Backslash escapes and
/// `%` comments are skipped; braces and brackets must nest properly.
fn group(s: &[char], i: usize) -> Option<usize> {
    let mut closers: Vec<char> = Vec::new();
    let mut j = i;
    while j < s.len() {
        match s[j] {
            '\\' => j += 1,
            '%' => {
                while j < s.len() && s[j] != '\n' {
                    j += 1;
                }
                continue;
            }
            '{' => closers.push('}'),
            '[' => closers.push(']'),
            c @ ('}' | ']') => {
                if closers.pop() != Some(c) {
                    return None;
                }
                if closers.is_empty() {
                    return Some(j + 1);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// The name in the `{name}` group at `i`, and the index after it.
fn env_name(s: &[char], i: usize) -> Option<(String, usize)> {
    if s.get(i) != Some(&'{') {
        return None;
    }
    let end = group(s, i)?;
    Some((s[i + 1..end - 1].iter().collect(), end))
}

/// The index after the environment whose `\begin` name ends at `i`: the body is opaque except
/// that environments must nest and braces must balance.
fn environment(s: &[char], i: usize) -> Option<usize> {
    let (name, mut j) = env_name(s, i)?;
    let mut open = vec![name];
    let mut braces = 0usize;
    while j < s.len() {
        match s[j] {
            '\\' if s.get(j + 1).is_some_and(char::is_ascii_alphabetic) => {
                let (word, after) = command_name(s, j);
                j = after;
                if word == "begin" || word == "end" {
                    let (n, after) = env_name(s, j)?;
                    j = after;
                    if word == "begin" {
                        open.push(n);
                    } else if open.pop().as_deref() != Some(n.as_str()) {
                        return None;
                    } else if open.is_empty() {
                        return (braces == 0).then_some(j);
                    }
                }
                continue;
            }
            '\\' => j += 1,
            '%' => {
                while j < s.len() && s[j] != '\n' {
                    j += 1;
                }
                continue;
            }
            '{' => braces += 1,
            '}' => braces = braces.checked_sub(1)?,
            _ => {}
        }
        j += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::is_raw_tex;

    #[test]
    fn accepts_a_bare_command() {
        assert!(is_raw_tex("\\newpage"));
        assert!(is_raw_tex("  \\newpage\n\n"));
    }

    #[test]
    fn accepts_an_environment() {
        assert!(is_raw_tex(
            "\\begin{tabular}{ll}\na & b \\\\\n\\hline\n\\end{tabular}"
        ));
    }

    #[test]
    fn accepts_nested_environments_of_the_same_name() {
        assert!(is_raw_tex(
            "\\begin{itemize}\n\\item a\n\\begin{itemize}\n\\item b\n\\end{itemize}\n\\end{itemize}"
        ));
    }

    #[test]
    fn accepts_commands_separated_by_blank_lines() {
        assert!(is_raw_tex("\\clearpage\n\n\\newpage\n\n\\vspace{1em}"));
    }

    #[test]
    fn accepts_arguments_with_escaped_braces_and_comments() {
        assert!(is_raw_tex(
            "\\section[short \\{x\\}]{Title \\} % a } comment\n more}"
        ));
        assert!(is_raw_tex("\\foo{a % } not closed here\n}"));
    }

    #[test]
    fn rejects_prose_mixed_with_a_command() {
        assert!(!is_raw_tex("\\textbf{x} and more text"));
        assert!(!is_raw_tex("some text \\newpage"));
    }

    #[test]
    fn rejects_text_without_a_backslash_and_letter() {
        assert!(!is_raw_tex(""));
        assert!(!is_raw_tex("   "));
        assert!(!is_raw_tex("\\\\"));
        assert!(!is_raw_tex("\\(x\\)"));
        assert!(!is_raw_tex("\\$5"));
    }

    #[test]
    fn rejects_unbalanced_input() {
        assert!(!is_raw_tex("\\textbf{x"));
        assert!(!is_raw_tex("\\textbf x}"));
        assert!(!is_raw_tex("\\begin{tabular}{ll} a"));
        assert!(!is_raw_tex("\\begin{a} \\end{b}"));
        assert!(!is_raw_tex("\\end{a}"));
    }

    #[test]
    fn rejects_a_markdown_pipe_table_and_html() {
        assert!(!is_raw_tex("| a | b |\n|---|---|\n| 1 | 2 |"));
        assert!(!is_raw_tex("<table><tr><td>x</td></tr></table>"));
    }
}
