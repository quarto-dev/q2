//! GH #1836 (bd-3o55cyjq): a line break between the text of a link, image or
//! span and its closing `]` is allowed, and contributes nothing to the
//! content. The expected values are Pandoc's.

use pampa::pandoc::ast_context::ASTContext;
use pampa::{readers, writers};

fn native(input: &str) -> String {
    let (doc, _, _) = readers::qmd::read(
        input.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    )
    .unwrap_or_else(|d| panic!("parse error for {input:?}: {d:?}"));
    let mut buf = Vec::new();
    writers::native::write(&doc, &ASTContext::anonymous(), &mut buf).expect("native write failed");
    String::from_utf8(buf).unwrap()
}

/// `with_break` must parse to the same AST as `without_break`.
#[track_caller]
fn assert_same(with_break: &str, without_break: &str) {
    assert_eq!(
        native(with_break),
        native(without_break),
        "input: {with_break:?}"
    );
}

#[test]
fn link_image_and_span() {
    assert_same("[a b\n](u)\n", "[a b](u)\n");
    assert_same("![a b\n](u.png)\n", "![a b](u.png)\n");
    assert_same("![a b\n](u.png){.c}\n", "![a b](u.png){.c}\n");
    assert_same("[a b\n]{.c}\n", "[a b]{.c}\n");
}

#[test]
fn whitespace_around_the_break() {
    assert_same("[a b \n](u)\n", "[a b](u)\n");
    assert_same("[a b\n  ](u)\n", "[a b](u)\n");
    assert_same("[a b\r\n](u)\r\n", "[a b](u)\n");
    assert_same("[\na b\n](u)\n", "[a b](u)\n");
}

#[test]
fn only_the_trailing_break_is_dropped() {
    assert_same("[a\nb\n](u)\n", "[a\nb](u)\n");
    assert_same("[a\n](u) b\nc\n", "[a](u) b\nc\n");
}

#[test]
fn hard_break_before_the_bracket_is_kept() {
    for input in ["[a\\\n](u)\n", "[a  \n](u)\n"] {
        let out = native(input);
        assert!(out.contains("LineBreak]"), "{input:?}: {out}");
        assert!(!out.contains("SoftBreak"), "{input:?}: {out}");
    }
}

#[test]
fn content_ending_in_another_inline() {
    assert_same("[*a*\n](u)\n", "[*a*](u)\n");
    assert_same("[a `c`\n](u)\n", "[a `c`](u)\n");
    assert_same("[![x\n](y)\n](u)\n", "[![x](y)](u)\n");
}

/// The closing line's block-continuation marker is consumed with the break,
/// as it is inside emphasis.
#[test]
fn inside_container_blocks() {
    assert_same("> [a b\n> ](u)\n", "> [a b](u)\n");
    assert_same("> [a b\n](u)\n", "> [a b](u)\n");
    assert_same("> > [a b\n> > ](u)\n", "> > [a b](u)\n");
    assert_same("- [a b\n  ](u)\n", "- [a b](u)\n");
    assert_same(
        "1. > ![a b\n   > c\n   > ](u)\n",
        "1. > ![a b\n   > c](u)\n",
    );
    assert_same("::: d\n[a\n](u)\n:::\n", "::: d\n[a](u)\n:::\n");
}

#[test]
fn blank_line_still_ends_the_paragraph() {
    let result = readers::qmd::read(
        b"[a\n\n](u)\n",
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    );
    assert!(result.is_err());
}
