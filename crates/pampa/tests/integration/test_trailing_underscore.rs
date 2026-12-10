//! A `_` directly after a word does not open emphasis (GH #1541).
//!
//! Pandoc never opens emphasis right after a string, so Python's
//! keyword-avoiding names (`class_`, `for_`) stay literal before
//! punctuation or closing markup. Before, `class_,` opened an emphasis
//! that never closed (Q-2-5), and `[class_](url)` was a generic parse
//! error. Inside an open underscore emphasis the run is still its closer.
//!
//! The decision is made by the tree-sitter external scanner from the start
//! of the word: see `scan_word_literal_tail` in
//! `crates/tree-sitter-qmd/tree-sitter-markdown/src/scanner.c`.

use pampa::pandoc::{Block, Inline};
use pampa::readers;

fn read(input: &str) -> Result<pampa::pandoc::Pandoc, Vec<String>> {
    match readers::qmd::read(
        input.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    ) {
        Ok((pandoc, _context, _warnings)) => Ok(pandoc),
        Err(diags) => Err(diags
            .iter()
            .map(|d| d.code.clone().unwrap_or_else(|| "uncoded".to_string()))
            .collect()),
    }
}

fn show(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|i| match i {
            Inline::Str(s) => format!("Str({})", s.text),
            Inline::Space(_) => "Space".to_string(),
            Inline::Emph(e) => format!("Emph[{}]", show(&e.content)),
            Inline::Strong(e) => format!("Strong[{}]", show(&e.content)),
            Inline::Link(l) => format!("Link[{}]", show(&l.content)),
            Inline::Span(s) => format!("Span[{}]", show(&s.content)),
            other => format!("Other({other:?})"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn first_inlines(blocks: &[Block]) -> &[Inline] {
    match &blocks[0] {
        Block::Paragraph(p) => &p.content,
        Block::Plain(p) => &p.content,
        other => panic!("no inline content in {other:?}"),
    }
}

#[track_caller]
fn assert_inlines(input: &str, expected: &str) {
    let pandoc = read(input).unwrap_or_else(|codes| panic!("{input:?} failed to parse: {codes:?}"));
    assert_eq!(
        show(first_inlines(&pandoc.blocks)),
        expected,
        "input: {input:?}"
    );
}

#[test]
fn trailing_underscore_before_punctuation_is_literal() {
    assert_inlines(
        "Use class_ here.\n",
        "Str(Use) Space Str(class_) Space Str(here.)",
    );
    assert_inlines(
        "Set class_, then call it.\n",
        "Str(Set) Space Str(class_,) Space Str(then) Space Str(call) Space Str(it.)",
    );
    assert_inlines("class_, then\n", "Str(class_,) Space Str(then)");
    assert_inlines(
        "The argument (class_) is optional.\n",
        "Str(The) Space Str(argument) Space Str((class_)) Space Str(is) Space Str(optional.)",
    );
    assert_inlines("Use class_.\n", "Str(Use) Space Str(class_.)");
    assert_inlines("a for__, b\n", "Str(a) Space Str(for__,) Space Str(b)");
}

#[test]
fn trailing_underscore_before_closing_markup_is_literal() {
    assert_inlines("**class_**\n", "Strong[Str(class_)]");
    assert_inlines("*class_*\n", "Emph[Str(class_)]");
    assert_inlines("[class_](https://example.com)\n", "Link[Str(class_)]");
    assert_inlines("[class_]{.x}\n", "Span[Str(class_)]");
}

#[test]
fn trailing_underscore_still_closes_underscore_emphasis() {
    assert_inlines("_emph_, x\n", "Emph[Str(emph)] Str(,) Space Str(x)");
    assert_inlines(
        "_a class_, b\n",
        "Emph[Str(a) Space Str(class)] Str(,) Space Str(b)",
    );
    assert_inlines(
        "__a class__, b\n",
        "Strong[Str(a) Space Str(class)] Str(,) Space Str(b)",
    );
}
