//! Naked attribute values starting with `-`, `.` or `_` (GH #1462).
//!
//! Pandoc accepts `k=-1`, `k=.5` and `k=_x`; q2's external scanner used
//! to require a letter or digit as the first character.

use pampa::pandoc::{Block, Inline, Pandoc};

fn parse(input: &str) -> Pandoc {
    let (pandoc, _, _) = pampa::readers::qmd::read(
        input.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    )
    .expect("Failed to parse QMD");
    pandoc
}

#[test]
fn test_span_naked_values_with_leading_punct() {
    let doc = parse("A [1]{a=-1 b=.5 c=_x d=-x e=x-y} b.\n");
    let Some(Block::Paragraph(p)) = doc.blocks.first() else {
        panic!("expected a Paragraph, got {:?}", doc.blocks);
    };
    let span = p
        .content
        .iter()
        .find_map(|i| match i {
            Inline::Span(s) => Some(s),
            _ => None,
        })
        .expect("expected a Span");
    let get = |k: &str| span.attr.2.get(k).map(String::as_str);
    assert_eq!(get("a"), Some("-1"));
    assert_eq!(get("b"), Some(".5"));
    assert_eq!(get("c"), Some("_x"));
    assert_eq!(get("d"), Some("-x"));
    assert_eq!(get("e"), Some("x-y"));
}

#[test]
fn test_div_naked_value_with_leading_minus() {
    let doc = parse("::: {.note k=-1}\nx\n:::\n");
    let Some(Block::Div(div)) = doc.blocks.first() else {
        panic!("expected a Div, got {:?}", doc.blocks);
    };
    assert_eq!(div.attr.2.get("k").map(String::as_str), Some("-1"));
}

#[test]
fn test_heading_naked_value_with_leading_dot() {
    let doc = parse("## Heading {k=.5}\n");
    let Some(Block::Header(h)) = doc.blocks.first() else {
        panic!("expected a Header, got {:?}", doc.blocks);
    };
    assert_eq!(h.attr.2.get("k").map(String::as_str), Some(".5"));
}
