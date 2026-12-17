use qmd_syntax_helper::conversions::definition_lists::DefinitionListConverter;

fn lists(content: &str) -> Vec<(usize, usize)> {
    let converter = DefinitionListConverter::new().expect("Failed to create converter");
    converter
        .find_definition_lists(content)
        .iter()
        .map(|l| (l.start_line, l.end_line))
        .collect()
}

#[test]
fn four_space_continuation_lines_stay_in_definition() {
    let content = "Term\n:   First line,\n    second line.\n\nAfter.\n";
    assert_eq!(lists(content), vec![(0, 3)]);
}

#[test]
fn tab_indented_continuation_lines_stay_in_definition() {
    // GH #1429, first example.
    let content = "Term one\n:   First line of the definition,\n\tsecond line indented with a tab,\n\tthird line.\n\nAfter.\n";
    let found = lists(content);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, 0);
    assert!(found[0].1 >= 3, "definition truncated: {:?}", found);
}

#[test]
fn lazy_two_space_continuation_lines_stay_in_definition() {
    // GH #1429, second example.
    let content = "Term two\n: Definition with a one-space marker\n  continued with two spaces\n  and again.\n\nAfter.\n";
    let found = lists(content);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, 0);
    assert!(found[0].1 >= 3, "definition truncated: {:?}", found);
}

#[test]
fn quote_spanning_continuation_lines_is_kept_whole() {
    let content = "Term\n: She said \"this spans\n  two lines\" and stopped.\n";
    let converter = DefinitionListConverter::new().expect("Failed to create converter");
    let found = converter.find_definition_lists(content);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text.matches('"').count(), 2);
}

#[test]
fn closing_div_fence_after_definition_is_not_absorbed() {
    let content = "::: note\nTerm\n: Definition\n:::\n";
    assert_eq!(lists(content), vec![(1, 2)]);
}

#[test]
fn indented_line_after_blank_line_ends_lazy_continuation() {
    // Only four-space or tab indentation continues a definition past a blank line.
    let content = "Term\n: Definition\n\n  Not part of it.\n";
    let found = lists(content);
    assert_eq!(found.len(), 1);
    assert!(found[0].1 < 3, "absorbed a paragraph: {:?}", found);
}
