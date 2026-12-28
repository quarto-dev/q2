//! A pipe table whose header and delimiter rows have different numbers of
//! cells is an error at the header row, not a silent paragraph (GH #1464).

use pampa::readers;
use quarto_error_reporting::{DiagnosticKind, DiagnosticMessage};

const CODE: &str = "Q-2-68";

fn diagnostics(input: &str) -> Vec<DiagnosticMessage> {
    match readers::qmd::read(
        input.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    ) {
        Ok((_, _, diagnostics)) => diagnostics,
        Err(diagnostics) => diagnostics,
    }
}

/// `input` reports exactly one diagnostic: the mismatch error, anchored on
/// `header`, stating both counts.
fn assert_only_mismatch(input: &str, header: &str, counts: (&str, &str)) {
    let diagnostics = diagnostics(input);
    assert_eq!(diagnostics.len(), 1, "for {input:?}: {diagnostics:#?}");
    let diagnostic = &diagnostics[0];
    assert_eq!(diagnostic.code.as_deref(), Some(CODE));
    assert_eq!(diagnostic.kind, DiagnosticKind::Error);

    let location = diagnostic.location.as_ref().expect("a source location");
    assert_eq!(
        &input[location.start_offset()..location.end_offset()],
        header
    );

    let problem = diagnostic.problem.as_ref().expect("a problem").as_str();
    let expected = format!(
        "The header row has {}, but the delimiter row has {}.",
        counts.0, counts.1
    );
    assert!(
        problem.starts_with(&expected),
        "{problem:?} should start with {expected:?}"
    );
}

fn assert_no_mismatch(input: &str) {
    let diagnostics = diagnostics(input);
    assert!(
        diagnostics.iter().all(|d| d.code.as_deref() != Some(CODE)),
        "for {input:?}: {diagnostics:#?}"
    );
}

#[test]
fn captioned_table_reports_the_header_and_not_the_caption() {
    assert_only_mismatch(
        "| A | B | C |\n|:--|--:|\n| x | 1 |\n\n: Caption {#tbl-x}\n",
        "| A | B | C |",
        ("3 cells", "2"),
    );
}

#[test]
fn uncaptioned_table_is_reported() {
    assert_only_mismatch(
        "| A | B | C |\n|:--|--:|\n| x | 1 |\n",
        "| A | B | C |",
        ("3 cells", "2"),
    );
}

#[test]
fn too_many_delimiter_cells_are_reported() {
    assert_only_mismatch(
        "| A | B |\n| :-: | --- | - |\n",
        "| A | B |",
        ("2 cells", "3"),
    );
    assert_only_mismatch("| A |\n|---|---|\n", "| A |", ("1 cell", "2"));
}

#[test]
fn outer_pipes_are_optional() {
    assert_only_mismatch("A | B | C\n--|--\nx|1\n", "A | B | C", ("3 cells", "2"));
    assert_only_mismatch("A | B\n---|\n", "A | B", ("2 cells", "1"));
}

#[test]
fn crlf_and_trailing_whitespace() {
    assert_only_mismatch(
        "| A | B | C |\r\n|---|---|\r\n",
        "| A | B | C |",
        ("3 cells", "2"),
    );
    // Two trailing spaces make the line ending a hard break.
    assert_only_mismatch(
        "| A | B | C |  \n|---|---|  \n",
        "| A | B | C |",
        ("3 cells", "2"),
    );
}

#[test]
fn nested_in_containers() {
    assert_only_mismatch(
        "> | A | B | C |\n> |---|---|\n> | x | 1 |\n>\n> : Caption\n",
        "| A | B | C |",
        ("3 cells", "2"),
    );
    assert_only_mismatch(
        "- | A | B | C |\n  |---|---|\n  | x | 1 |\n\n  : Caption\n",
        "| A | B | C |",
        ("3 cells", "2"),
    );
}

#[test]
fn pipes_in_code_separate_cells_as_they_do_in_the_parser() {
    assert_only_mismatch(
        "| A | `a|b` |\n|---|---|\n",
        "| A | `a|b` |",
        ("3 cells", "2"),
    );
}

#[test]
fn valid_tables_are_not_reported() {
    assert_no_mismatch("| A | B |\n|---|---|\n| x | 1 |\n");
    assert_no_mismatch("A | B\n--|--\nx | 1\n");
    assert_no_mismatch("| A | a\\|b |\n|---|---|\n");
    // Body rows may have any number of cells.
    assert_no_mismatch("| A | B |\n|---|---|\n| x | 1 | 2 |\n");
}

#[test]
fn other_paragraphs_are_not_reported() {
    // No delimiter row.
    assert_no_mismatch("| A | B |\n| x | 1 | 2 |\n");
    assert_no_mismatch("a | b | c\n");
    // A thematic break under a line with a pipe.
    assert_no_mismatch("A | B\n---\n");
    // No pipe in the first line.
    assert_no_mismatch("A\n|---|---|\n");
    assert_no_mismatch("A \\| B\n|---|---|---|\n");
}

#[test]
fn captions_after_other_blocks_keep_their_warnings() {
    // The broken table is not the block right before the caption.
    let input = "| A | B | C |\n|---|---|\n\nTerm\n\n: Definition\n";
    let codes: Vec<_> = diagnostics(input)
        .into_iter()
        .filter_map(|d| d.code)
        .collect();
    assert_eq!(codes, [CODE, "Q-2-54"]);
}
