// Coverage tests for Q-2-32 ("Triple star emphasis disallowed") at the start
// of a block (GH #1547).
//
// Q-2-32 is a merr-style corpus diagnostic: the error corpus maps a
// (tree-sitter LR state, symbol) pair to a message, so a `***` that fails in an
// *unclaimed* state silently falls through to the generic uncoded
// "Parse error / unexpected character or token here".
//
// The corpus already claimed the mid-line state (`a ***x***`) and the state at
// the very start of the document (`***x***` as the first block). But `***` at
// the start of any *later* block fails in a different state, one per block
// context: a paragraph after another block, a line after a soft break, each
// list marker, block quotes, divs, each ATX heading level, definitions and
// footnotes. So `***Playwright*** is a framework.` was reported as Q-2-32 when
// it was the first line of the body and as a bare "Parse error" everywhere
// else (including right after front matter).
//
// Each row below is one of those states. If the grammar gains a new block
// context that can start with inline content, add a row.
//
// Pipe-table cells are a separate gap (bd-j30t7) and are not covered here.

use pampa::readers;

fn diagnostic_codes(input: &str) -> Result<Vec<String>, String> {
    match readers::qmd::read(
        input.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    ) {
        Ok(_) => Err("source parsed successfully".to_string()),
        Err(diags) => Ok(diags
            .iter()
            .map(|d| {
                d.code
                    .clone()
                    .unwrap_or_else(|| "<uncoded generic parse error>".to_string())
            })
            .collect()),
    }
}

/// `***` at the start of a block, in every block context that has its own
/// parser state. The first two rows were already covered and guard against
/// regressions; the rest are the gap from GH #1547.
const BLOCK_START_CONTEXTS: &[(&str, &str)] = &[
    // --- already covered ---
    ("document-start", "***Playwright*** is a framework.\n"),
    ("mid-line", "A ***bold italic*** word.\n"),
    // --- GH #1547 ---
    (
        "after-front-matter",
        "---\ntitle: Demo\n---\n\n***Playwright*** is a framework.\n",
    ),
    ("second-paragraph", "a\n\n***x*** y\n"),
    ("after-soft-break", "a\n***x*** y\n"),
    ("after-heading", "# h\n\n***x*** y\n"),
    ("atx-heading-1", "# ***x*** y\n"),
    ("atx-heading-2", "## ***x*** y\n"),
    ("atx-heading-3", "### ***x*** y\n"),
    ("atx-heading-4", "#### ***x*** y\n"),
    ("atx-heading-5", "##### ***x*** y\n"),
    ("atx-heading-6", "###### ***x*** y\n"),
    ("list-item-minus", "- ***x*** y\n"),
    ("list-item-star", "* ***x*** y\n"),
    ("list-item-plus", "+ ***x*** y\n"),
    ("list-item-period", "1. ***x*** y\n"),
    ("list-item-paren", "1) ***x*** y\n"),
    ("list-item-example", "(@) ***x*** y\n"),
    ("task-list-item", "- [ ] ***x*** y\n"),
    ("list-item-second-paragraph", "- a\n\n  ***x*** y\n"),
    ("list-item-lazy-continuation", "- a\n  ***x*** y\n"),
    ("block-quote", "> ***x*** y\n"),
    ("block-quote-soft-break", "> a\n> ***x*** y\n"),
    ("block-quote-second-paragraph", "> a\n>\n> ***x*** y\n"),
    ("nested-block-quote", "> > ***x*** y\n"),
    ("div-first-paragraph", "::: {.c}\n***x*** y\n:::\n"),
    ("div-second-paragraph", "::: {.c}\na\n\n***x*** y\n:::\n"),
    ("definition", "Term\n: ***x*** y\n"),
    ("footnote-definition", "[^1]: ***x*** y\n"),
];

#[test]
fn test_triple_star_reports_q232_at_every_block_start() {
    let mut failures: Vec<String> = Vec::new();

    for (name, source) in BLOCK_START_CONTEXTS {
        match diagnostic_codes(source) {
            Err(e) => failures.push(format!("{name}: expected a Q-2-32 parse error, but {e}")),
            Ok(codes) => {
                if !codes.iter().any(|c| c == "Q-2-32") {
                    failures.push(format!(
                        "{name}: `***` reported {codes:?} instead of Q-2-32"
                    ));
                }
            }
        }
    }

    assert!(
        failures.is_empty(),
        "`***` must explain itself with Q-2-32 wherever a block starts. \
         {} of {} contexts fell through:\n  {}",
        failures.len(),
        BLOCK_START_CONTEXTS.len(),
        failures.join("\n  ")
    );
}
