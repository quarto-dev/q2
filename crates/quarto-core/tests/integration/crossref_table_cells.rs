/*
 * tests/integration/crossref_table_cells.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * GH #1786: a cross-reference in a table cell or a table's own caption
 * resolves like one in a paragraph, with or without a bibliography.
 *
 * These tests drive `render_document_to_file`, the entry `q2 render` uses.
 */

use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};
use tempfile::TempDir;

const BIB: &str = "@book{knuth,
  author = {Knuth, Donald},
  title = {The Art of Computer Programming},
  year = {1968}
}
";

/// What the renderer emits for `@sec-methods` in every document below.
/// "Section" and the number are joined by a no-break space.
const SEC_LINK: &str = "<a href=\"#sec-methods\" class=\"quarto-xref\">Section\u{a0}1</a>";

/// Render `body` under front matter `meta`; return the output text and the
/// titles of the render's diagnostics.
fn render(format: &str, meta: &str, body: &str) -> (String, Vec<String>) {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("refs.bib"), BIB).unwrap();
    let input = dir.path().join("doc.qmd");
    std::fs::write(
        &input,
        format!("---\nnumber-sections: true\n{meta}---\n\n## Methods {{#sec-methods}}\n\n{body}"),
    )
    .unwrap();
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let result = render_document_to_file(
        &input,
        format,
        &RenderToFileOptions::default(),
        None,
        runtime,
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("render to {format}: {e:?}"));
    let titles = result
        .render_output
        .diagnostics
        .iter()
        .map(|d| d.title.clone())
        .collect();
    let text = std::fs::read_to_string(&result.output_path).unwrap();
    (text, titles)
}

const PIPE_TABLE: &str = "| Topic | Where        |
|-------|--------------|
| Setup | @sec-methods |
";

#[test]
fn pipe_table_cell_reference_resolves() {
    let (html, _) = render("html", "", PIPE_TABLE);
    assert!(html.contains(&format!("<td>{SEC_LINK}\n</td>")), "{html}");
    assert!(!html.contains("data-cites"), "{html}");
}

/// With a bibliography, citeproc runs after crossref resolution. The
/// reference must be gone by then, and a real citation must still reach it.
#[test]
fn cell_reference_is_not_a_citation_with_a_bibliography() {
    let body = format!("{PIPE_TABLE}| Book | @knuth |\n");
    let (html, _) = render("html", "bibliography: refs.bib\n", &body);
    assert!(html.contains(&format!("<td>{SEC_LINK}\n</td>")), "{html}");
    assert!(!html.contains("sec-methods?"), "{html}");
    assert!(html.contains(r#"data-cites="knuth""#), "{html}");
    assert!(html.contains(">1968</a>"), "{html}");
}

/// A labelled table is a float: the table sits in a custom node's slot. The
/// cell also refers to the table itself.
#[test]
fn labelled_table_cell_references_resolve() {
    let body = "| Topic | Where        |
|-------|--------------|
| Setup | @sec-methods |
| Self  | @tbl-topics  |

: Topics {#tbl-topics}
";
    let (html, _) = render("html", "bibliography: refs.bib\n", body);
    assert!(html.contains(&format!("<td>{SEC_LINK}\n</td>")), "{html}");
    assert!(
        html.contains("<td><a href=\"#tbl-topics\" class=\"quarto-xref\">Table\u{a0}1</a>\n</td>"),
        "{html}"
    );
}

/// The caption of an unlabelled table stays on the table itself.
#[test]
fn unlabelled_table_caption_reference_resolves() {
    let body = "| A |\n|---|\n| 1 |\n\n: See @sec-methods\n";
    let (html, _) = render("html", "", body);
    let start = html.find("<caption").expect("a table caption");
    let end = html.find("</caption>").expect("a closed table caption");
    assert!(html[start..end].contains(SEC_LINK), "{html}");
}

/// A cell reference to a missing target warns once, like one in a paragraph.
#[test]
fn unresolved_cell_reference_warns_once() {
    let body = "| A |\n|---|\n| @sec-nope |\n\n: Labelled {#tbl-t}\n";
    let (html, titles) = render("html", "", body);
    assert!(html.contains("quarto-unresolved-ref"), "{html}");
    let warnings = titles.iter().filter(|t| t.contains("@sec-nope")).count();
    assert_eq!(warnings, 1, "{titles:?}");
}

/// Formats Pandoc writes resolve references in the vendored Lua filters,
/// but citeproc sees them first when there is a bibliography.
#[test]
fn latex_cell_reference_resolves_with_a_bibliography() {
    let (tex, _) = render("latex", "bibliography: refs.bib\n", PIPE_TABLE);
    assert!(!tex.contains("sec-methods?"), "{tex}");
    let row = tex
        .lines()
        .find(|l| l.starts_with("Setup &"))
        .unwrap_or_else(|| panic!("no table row in:\n{tex}"));
    assert!(row.contains(r"\ref{sec-methods}"), "{row}");
}

/// Every kind of row is covered: header, a body's intermediate head, body,
/// and footer.
#[test]
fn references_resolve_in_every_table_section() {
    let body = r#"::: {.list-table footer-rows="1"}
- - Head @sec-methods
- ::: {.list-table-body header-rows="1"}
  - - Group @sec-methods
  - - Row @sec-methods
  :::
- - Foot @sec-methods
:::
"#;
    let (html, _) = render("html", "", body);
    for label in ["Head", "Group", "Row", "Foot"] {
        assert!(
            html.contains(&format!("{label} {SEC_LINK}")),
            "{label} cell: {html}"
        );
    }
}
