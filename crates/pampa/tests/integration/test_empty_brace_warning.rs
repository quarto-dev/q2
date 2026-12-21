// Tests for unattached attributes: empty (Q-2-64) and non-empty (Q-2-66).
//
// `{}` is valid attribute syntax with no attributes. When it follows a
// heading, a math span, a table caption, a span, a link, an image or a code
// span, it is attached to that element and means nothing. Anywhere else it
// parses as a standalone attribute that no element takes, and the writers drop
// it — so `An empty dict {} is the default.` used to render as
// `An empty dict  is the default.` with no diagnostic (GH #1542).
//
// A brace run *with* content (`{guid}`) is a parse error, Q-2-41. The empty
// pair parses fine, so it gets a warning instead, in every inline container
// that can hold one. The context list mirrors `test_brace_hint_contexts.rs`.

use pampa::readers;

fn parse(
    input: &str,
) -> Result<
    (
        pampa::pandoc::Pandoc,
        pampa::pandoc::ast_context::ASTContext,
        Vec<quarto_error_reporting::DiagnosticMessage>,
    ),
    Vec<quarto_error_reporting::DiagnosticMessage>,
> {
    readers::qmd::read(
        input.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    )
}

fn q263_count(source: &str) -> usize {
    match parse(source) {
        Ok((_pandoc, _context, warnings)) => warnings
            .iter()
            .filter(|w| w.code.as_deref() == Some("Q-2-64"))
            .count(),
        Err(diagnostics) => panic!(
            "{source:?}: expected a successful parse, got errors: {:?}",
            diagnostics.iter().map(|d| &d.code).collect::<Vec<_>>()
        ),
    }
}

const UNATTACHED_CONTEXTS: &[(&str, &str)] = &[
    ("paragraph", "An empty dict {} is the default.\n"),
    ("paragraph-end", "The default is {}\n"),
    ("span-text", "A [x {} y]{.demo} span.\n"),
    ("atx-heading", "# The {} heading\n"),
    ("block-quote", "> the dict {} here.\n"),
    ("list-item", "- the dict {} here.\n"),
    (
        "link-text",
        "see [the {} link](https://example.com) here.\n",
    ),
    ("image-alt", "see ![the {} image](i.png) here.\n"),
    ("emphasis-star", "a *x {} y* run here.\n"),
    ("emphasis-underscore", "a _x {} y_ run here.\n"),
    ("strong-star", "a **x {} y** run here.\n"),
    ("strikeout", "a ~~x {} y~~ run here.\n"),
    ("superscript", "a ^x{}y^ run here.\n"),
    ("subscript", "a ~x{}y~ run here.\n"),
    ("double-quote", "he said \"the {} thing\".\n"),
    ("single-quote", "he said 'the {} thing'.\n"),
    ("inline-note", "a ^[the {} note] here.\n"),
    ("highlight-span", "a [!! the {} run] here.\n"),
    ("delete-span", "a [-- the {} run] here.\n"),
    ("insert-span", "a [++ the {} run] here.\n"),
    ("edit-comment-span", "a [>> the {} run] here.\n"),
    ("after-word", "a word{} here.\n"),
    ("alone-in-paragraph", "a\n\n{}\n"),
    (
        "table-header-cell",
        "| x {} y | b |\n|---|---|\n| a | c |\n",
    ),
    ("table-body-cell", "| a | b |\n|---|---|\n| x {} y | c |\n"),
];

#[test]
fn unattached_empty_braces_warn_in_every_inline_context() {
    let failures: Vec<String> = UNATTACHED_CONTEXTS
        .iter()
        .filter_map(|(name, source)| {
            let n = q263_count(source);
            (n != 1).then(|| format!("{name}: expected one Q-2-64 warning, got {n}"))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn each_unattached_pair_gets_its_own_warning() {
    assert_eq!(q263_count("a {} b {} c\n"), 2);
}

#[test]
fn warning_points_at_the_braces_and_suggests_escaping() {
    let source = "An empty dict {} is the default.\n";
    let Ok((_pandoc, _context, warnings)) = parse(source) else {
        panic!("expected a successful parse");
    };
    let warning = warnings
        .iter()
        .find(|w| w.code.as_deref() == Some("Q-2-64"))
        .expect("Q-2-64 warning");
    let (_, start, end) = warning
        .location
        .as_ref()
        .expect("warning has a location")
        .resolve_byte_range()
        .expect("location resolves to a byte range");
    let braces = source.find("{}").unwrap();
    assert_eq!((start, end), (braces, braces + 2));
    let hints = warning
        .hints
        .iter()
        .map(|h| h.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(hints.contains("\\{\\}"), "hints: {hints}");
}

#[test]
fn attached_or_escaped_empty_braces_do_not_warn() {
    for source in [
        "## Heading {}\n",
        "A [text]{} span.\n",
        "Math $x$ {} here.\n",
        "Math $x${} here.\n",
        "An image ![alt](i.png){} here.\n",
        "A [link](https://example.com){} here.\n",
        "Code `x`{} here.\n",
        "Escaped \\{\\} braces.\n",
        "Code `{}` span.\n",
        "| a |\n|---|\n| b |\n\n: Caption {}\n",
        "::: {}\nx\n:::\n",
        "```{}\nx\n```\n",
    ] {
        assert_eq!(q263_count(source), 0, "{source:?}");
    }
}

#[test]
fn attached_attributes_still_parse() {
    for source in [
        "Text [here]{.highlight} and $x$ {#eq-x} here.\n",
        "Paragraph {.one} {#two}\n",
        "- Item {.extra}\n",
        "## Heading {#sec-intro}\n",
        "- # Heading {#sec-intro}\n  Text\n",
        "| a |\n|---|\n| b {.cell} |\n\n: Caption {#tbl-example}\n",
    ] {
        assert!(parse(source).is_ok(), "{source:?}");
    }
}

#[test]
fn unattached_attribute_points_at_the_whole_specifier() {
    for &(name, template) in UNATTACHED_CONTEXTS {
        // A non-empty trailing attribute belongs to the paragraph.
        if matches!(name, "paragraph-end" | "alone-in-paragraph") {
            continue;
        }
        let source = template.replace("{}", "{colspan=2}");
        let Err(errors) = parse(&source) else {
            panic!("{name}: expected an unattached attribute error for {source:?}");
        };
        let error = errors
            .iter()
            .find(|e| e.code.as_deref() == Some("Q-2-66"))
            .unwrap();
        let (_, start, end) = error
            .location
            .as_ref()
            .unwrap()
            .resolve_byte_range()
            .unwrap();
        assert_eq!(
            (start, end),
            (source.find('{').unwrap(), source.find('}').unwrap() + 1)
        );
    }
}
