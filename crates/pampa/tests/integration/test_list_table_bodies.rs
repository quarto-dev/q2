/*
 * test_list_table_bodies.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * List-tables with several table bodies (GH #1334, bd-qvn49405). As in
 * pandoc-ext/list-table (and Quarto 1), a row that is a table (a nested
 * `.list-table-body` div or a pipe table) starts a new body that carries
 * the nested table's attributes, and the rows after it join that body.
 * q2 also keeps the nested table's head rows as the body's intermediate
 * head and applies `header-cols` to every body; pandoc-ext drops the
 * former and applies the latter to the first body only.
 *
 * Run with: cargo nextest run -p pampa test_list_table_bodies
 */

use pampa::pandoc::{ASTContext, Block, Pandoc};
use pampa::readers;
use pampa::writers;
use quarto_error_reporting::DiagnosticMessage;
use quarto_pandoc_types::config_value::inlines_to_plain_text;
use quarto_pandoc_types::table::{Cell, Row, Table};

fn read_with_warnings(src: &str) -> (Pandoc, ASTContext, Vec<DiagnosticMessage>) {
    readers::qmd::read(
        src.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    )
    .expect("input should parse")
}

fn read(src: &str) -> (Pandoc, ASTContext) {
    let (pandoc, ctx, warnings) = read_with_warnings(src);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:#?}");
    (pandoc, ctx)
}

fn table(pandoc: &Pandoc) -> &Table {
    let [Block::Table(table)] = pandoc.blocks.as_slice() else {
        panic!("expected a single Table: {:#?}", pandoc.blocks);
    };
    table
}

/// The plain text of a cell's first block.
fn cell_text(cell: &Cell) -> String {
    match cell.content.first() {
        Some(Block::Plain(p)) => inlines_to_plain_text(&p.content),
        Some(Block::Paragraph(p)) => inlines_to_plain_text(&p.content),
        Some(Block::CodeBlock(c)) => format!("code: {}", c.text),
        Some(_) => "<other block>".to_string(),
        None => String::new(),
    }
}

/// The plain text of each row's first cell.
fn first_cells(rows: &[Row]) -> Vec<String> {
    rows.iter().map(|row| cell_text(&row.cells[0])).collect()
}

fn html(pandoc: &Pandoc, ctx: &ASTContext) -> String {
    let mut buf = Vec::new();
    writers::html::write(pandoc, ctx, &mut buf).expect("html write");
    String::from_utf8(buf).expect("utf8")
}

fn qmd(pandoc: &Pandoc) -> String {
    let mut buf = Vec::new();
    writers::qmd::write(pandoc, &mut buf).expect("qmd write");
    String::from_utf8(buf).expect("utf8")
}

/// Write `src` back as qmd, read it again, and check that the table is
/// unchanged. Returns the qmd.
fn assert_round_trips(src: &str) -> String {
    let (pandoc, _ctx) = read(src);
    let out = qmd(&pandoc);
    let (again, _ctx) = read(&out);
    assert_eq!(
        strip(table(&pandoc)),
        strip(table(&again)),
        "round trip changed the table; qmd:\n{out}"
    );
    out
}

/// The table's structure without source locations, for comparison.
fn strip(t: &Table) -> String {
    let rows = |rows: &[Row]| -> Vec<String> {
        rows.iter()
            .map(|r| {
                let cells: Vec<String> = r
                    .cells
                    .iter()
                    .map(|c| {
                        format!(
                            "{:?}|{:?}|{}|{}|{}|{}",
                            c.attr,
                            c.alignment,
                            c.row_span,
                            c.col_span,
                            c.content.len(),
                            cell_text(c)
                        )
                    })
                    .collect();
                format!("{:?} {:?}", r.attr, cells)
            })
            .collect()
    };
    let bodies: Vec<String> = t
        .bodies
        .iter()
        .map(|b| {
            format!(
                "{:?} {} {:?} {:?}",
                b.attr,
                b.rowhead_columns,
                rows(&b.head),
                rows(&b.body)
            )
        })
        .collect();
    format!(
        "attr={:?} colspec={:?} head={:?} bodies={:?} foot={:?}",
        t.attr,
        t.colspec,
        rows(&t.head.rows),
        bodies,
        rows(&t.foot.rows)
    )
}

fn codes(warnings: &[DiagnosticMessage]) -> Vec<&str> {
    warnings.iter().filter_map(|w| w.code.as_deref()).collect()
}

/// The repro from GH #1334.
const ISSUE_1334: &str = "::: {.list-table}
- - Fish
  - Ocean
- ::: {.list-table-body}
  - - Arctic char
    - Arctic
  :::
:::
";

/// The \"Multiple bodies\" example from pandoc-ext/list-table's README.
const PANDOC_EXT_README: &str = ":::{.list-table style=\"background: lightsalmon\"}
* - Fish
  - Ocean

* :::{.list-table-body style=\"background: lightgreen\"}
  - - Arctic char
    - Arctic
  - - Humuhumunukunukuāpuaʻa
    - Pacific
  :::

* |               |           |
  |---------------|-----------|
  | Cod           | Atlantic  |
  | Notothenioids | Antarctic |
:::
";

/// gt's row groups: a group heading as each body's intermediate head,
/// and a stub column in every body.
const ROW_GROUPS: &str = "::: {.list-table header-cols=\"1\" aligns=\"l,r,r\"}
- - Model
  - year
  - hp
- ::: {.list-table-body .gt_table_body header-rows=\"1\"}
  - - []{.gt_group_heading colspan=\"3\"} United States
  - - GT
    - 2017
    - 647
  - - Viper
    - 2017
    - 645
  :::
- ::: {.list-table-body header-rows=\"1\"}
  - - []{.gt_group_heading colspan=\"3\"} Italy
  - - 458 Speciale
    - 2015
    - 597
  :::
:::
";

#[test]
fn a_nested_list_table_body_starts_a_body() {
    let (pandoc, _ctx) = read(ISSUE_1334);
    let t = table(&pandoc);
    assert_eq!(first_cells(&t.head.rows), ["Fish"]);
    assert_eq!(t.bodies.len(), 1);
    assert_eq!(first_cells(&t.bodies[0].body), ["Arctic char"]);
}

#[test]
fn pandoc_ext_readme_example() {
    let (pandoc, ctx) = read(PANDOC_EXT_README);
    let t = table(&pandoc);
    assert_eq!(first_cells(&t.head.rows), ["Fish"]);
    assert_eq!(t.bodies.len(), 2);
    assert_eq!(
        t.bodies[0].attr.2.get("style").map(String::as_str),
        Some("background: lightgreen")
    );
    assert!(t.bodies[0].attr.1.is_empty(), "{:?}", t.bodies[0].attr);
    assert_eq!(
        first_cells(&t.bodies[0].body),
        ["Arctic char", "Humuhumunukunukuāpuaʻa"]
    );
    // The pipe table's header row is empty, so it has no head.
    assert!(t.bodies[1].head.is_empty());
    assert_eq!(first_cells(&t.bodies[1].body), ["Cod", "Notothenioids"]);

    let html = html(&pandoc, &ctx);
    assert!(
        html.contains("<table style=\"background: lightsalmon\">"),
        "{html}"
    );
    assert!(
        html.contains("<tbody style=\"background: lightgreen\">"),
        "{html}"
    );
    assert_eq!(html.matches("<tbody").count(), 2, "{html}");
}

#[test]
fn rows_after_a_body_join_it() {
    let (pandoc, _ctx) = read(
        "::: {.list-table}
- - Fish
- ::: {.list-table-body .arctic}
  - - Arctic char
  :::
- - Cod
:::
",
    );
    let t = table(&pandoc);
    assert_eq!(t.bodies.len(), 1);
    assert_eq!(t.bodies[0].attr.1, ["arctic"]);
    assert_eq!(first_cells(&t.bodies[0].body), ["Arctic char", "Cod"]);
}

#[test]
fn rows_before_the_first_body_are_a_body_of_their_own() {
    let (pandoc, _ctx) = read(
        "::: {.list-table}
- - Fish
- - Cod
- ::: {.list-table-body}
  - - Arctic char
  :::
:::
",
    );
    let t = table(&pandoc);
    assert_eq!(t.bodies.len(), 2);
    assert_eq!(first_cells(&t.bodies[0].body), ["Cod"]);
    assert_eq!(first_cells(&t.bodies[1].body), ["Arctic char"]);
}

#[test]
fn header_rows_come_from_the_first_body() {
    // With no rows before it, the first nested body supplies the head,
    // as in pandoc-ext/list-table.
    let (pandoc, _ctx) = read(
        "::: {.list-table}
- ::: {.list-table-body .first}
  - - Fish
  - - Arctic char
  :::
:::
",
    );
    let t = table(&pandoc);
    assert_eq!(first_cells(&t.head.rows), ["Fish"]);
    assert_eq!(t.bodies.len(), 1);
    assert_eq!(t.bodies[0].attr.1, ["first"]);
    assert_eq!(first_cells(&t.bodies[0].body), ["Arctic char"]);
}

#[test]
fn row_groups_get_intermediate_heads_and_row_heads() {
    let (pandoc, ctx) = read(ROW_GROUPS);
    let t = table(&pandoc);
    assert_eq!(first_cells(&t.head.rows), ["Model"]);
    assert_eq!(t.bodies.len(), 2);
    for (body, group) in t.bodies.iter().zip(["United States", "Italy"]) {
        assert_eq!(first_cells(&body.head), [group]);
        assert_eq!(body.head[0].cells[0].col_span, 3);
        assert_eq!(body.rowhead_columns, 1, "header-cols applies to every body");
    }
    assert_eq!(t.bodies[0].attr.1, ["gt_table_body"]);
    assert!(
        !t.bodies[0].attr.2.contains_key("header-rows"),
        "header-rows is consumed: {:?}",
        t.bodies[0].attr
    );
    assert_eq!(first_cells(&t.bodies[0].body), ["GT", "Viper"]);

    let html = html(&pandoc, &ctx);
    assert!(html.contains("<tbody class=\"gt_table_body\">"), "{html}");
    assert!(
        html.contains("<th class=\"gt_group_heading\" colspan=\"3\""),
        "{html}"
    );
    assert!(html.contains(">458 Speciale"), "{html}");
    let italy = &html[html.find("Italy").unwrap()..];
    assert!(
        italy.contains("<th style=\"text-align: left;\">458 Speciale"),
        "the second body's stub is a row head: {html}"
    );
}

#[test]
fn a_body_can_set_its_own_header_cols() {
    let (pandoc, _ctx) = read(
        "::: {.list-table header-cols=\"1\"}
- - A
  - B
- - a
  - b
- ::: {.list-table-body header-cols=\"0\"}
  - - c
    - d
  :::
:::
",
    );
    let t = table(&pandoc);
    assert_eq!(t.bodies[0].rowhead_columns, 1);
    assert_eq!(t.bodies[1].rowhead_columns, 0);
}

#[test]
fn a_pipe_table_header_row_is_the_body_head() {
    let (pandoc, _ctx) = read(
        "::: {.list-table}
- - Fish
  - Ocean
- | Arctic  |         |
  |---------|---------|
  | Char    | Arctic  |
:::
",
    );
    let t = table(&pandoc);
    assert_eq!(first_cells(&t.bodies[0].head), ["Arctic"]);
    assert_eq!(first_cells(&t.bodies[0].body), ["Char"]);
}

#[test]
fn footer_rows_come_from_the_last_body() {
    let (pandoc, _ctx) = read(
        "::: {.list-table footer-rows=\"1\"}
- - Fish
- ::: {.list-table-body}
  - - Arctic char
  :::
- - Source: me
:::
",
    );
    let t = table(&pandoc);
    assert_eq!(first_cells(&t.bodies[0].body), ["Arctic char"]);
    assert_eq!(first_cells(&t.foot.rows), ["Source: me"]);
}

#[test]
fn a_standalone_list_table_body_is_a_table_without_head() {
    let (pandoc, _ctx) = read(
        "::: {.list-table-body .x}
- - a
- - b
:::
",
    );
    let t = table(&pandoc);
    assert!(t.head.rows.is_empty());
    assert_eq!(t.attr.1, ["x"]);
    assert_eq!(first_cells(&t.bodies[0].body), ["a", "b"]);
}

#[test]
fn invalid_bodies_warn_q2_35() {
    for (what, src) in [
        (
            "caption",
            "::: {.list-table}
- - A
- ::: {.list-table-body}
  A caption

  - - a
  :::
:::
",
        ),
        (
            "body in a body",
            "::: {.list-table}
- - A
- ::: {.list-table-body}
  - ::: {.list-table-body}
    - - a
    :::
  :::
:::
",
        ),
        (
            "foot",
            "::: {.list-table}
- - A
- ::: {.list-table-body footer-rows=\"1\"}
  - - a
  :::
:::
",
        ),
    ] {
        let (pandoc, _ctx, warnings) = read_with_warnings(src);
        assert_eq!(codes(&warnings), ["Q-2-35"], "{what}: {warnings:#?}");
        assert!(
            matches!(pandoc.blocks.as_slice(), [Block::Div(_)]),
            "{what}: the div is left as is"
        );
    }
}

#[test]
fn ignored_body_options_warn_q2_65() {
    let (pandoc, _ctx, warnings) = read_with_warnings(
        "::: {.list-table}
- - A
  - B
- []{.x}
  ::: {.list-table-body aligns=\"l,r\" widths=\"1,2\"}
  - - a
    - b
  :::
:::
",
    );
    assert_eq!(
        codes(&warnings),
        ["Q-2-65", "Q-2-65", "Q-2-65"],
        "{warnings:#?}"
    );
    let t = table(&pandoc);
    assert!(t.bodies[0].attr.1.is_empty(), "{:?}", t.bodies[0].attr);
    assert!(t.bodies[0].attr.2.is_empty(), "{:?}", t.bodies[0].attr);
}

#[test]
fn a_misplaced_cell_span_in_a_body_warns_q2_61() {
    let (_pandoc, _ctx, warnings) = read_with_warnings(
        "::: {.list-table}
- - A
  - B
- ::: {.list-table-body}
  - - [a]{colspan=2}
  :::
:::
",
    );
    assert_eq!(codes(&warnings), ["Q-2-61"], "{warnings:#?}");
}

#[test]
fn qmd_writer_round_trips_bodies() {
    let out = assert_round_trips(PANDOC_EXT_README);
    assert_eq!(out.matches(".list-table-body").count(), 2, "{out}");

    let out = assert_round_trips(ROW_GROUPS);
    assert!(
        out.contains("::: {.list-table-body .gt_table_body header-rows=\"1\"}"),
        "{out}"
    );
    // The bodies take the table's `header-cols`, so they don't repeat it.
    assert_eq!(out.matches("header-cols").count(), 1, "{out}");
}

#[test]
fn qmd_writer_round_trips_a_first_body_with_attributes_and_a_foot() {
    let out = assert_round_trips(
        "::: {.list-table footer-rows=\"1\" header-cols=\"1\"}
- - Fish
  - Ocean
- ::: {#b1 .list-table-body .first data-x=\"1\" header-cols=\"0\"}
  - - Arctic char

      Two paragraphs.
    - Arctic
  :::
- ::: {.list-table-body}
  - - Cod
    - ```
      code
      ```
  :::
- - Source: me
  - x
:::
",
    );
    assert!(out.contains("#b1"), "{out}");
}

#[test]
fn qmd_writer_round_trips_bodies_without_a_head() {
    let out = assert_round_trips(
        "::: {.list-table header-rows=\"0\"}
- ::: {.list-table-body .a}
  - - x
  :::
- ::: {.list-table-body .b}
  - - y
  :::
:::
",
    );
    assert!(out.contains("header-rows=\"0\""), "{out}");
}

#[test]
fn a_single_plain_body_is_still_a_pipe_table() {
    // The body before the first nested table has no attributes, so
    // nothing needs the list-table form.
    let (pandoc, _ctx) = read(ISSUE_1334);
    let out = qmd(&pandoc);
    assert!(out.starts_with("| Fish"), "{out}");
}
