/*
 * test_list_table_cell_attrs.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * List-table cell attributes (bd-ujmhufrf). pandoc-ext/list-table: "If the
 * first block element of a table cell contains (only) an empty Span, ...
 * its attributes are transferred to the cell." `colspan`, `rowspan` and
 * `align` set the cell's spans and alignment; its id, classes and any
 * other key-value pairs go on `Cell.attr`. The HTML writer emits them on
 * `<td>`/`<th>`, and the qmd writer writes them back as a `[]{...}` span.
 */

use pampa::pandoc::{Block, Pandoc};
use pampa::readers;
use pampa::writers;
use quarto_pandoc_types::table::{Alignment, Cell};

const SRC: &str = "::: {.list-table}\n\
- - []{#h1 .gt_col_heading colspan=\"2\"} Head\n\
- - []{.gt_row .gt_left style=\"color: red\" data-x=\"1\"} a\n  - []{align=\"r\"} b\n\
:::\n";

fn read(src: &str) -> (Pandoc, pampa::pandoc::ASTContext) {
    let (pandoc, ctx, warnings) = readers::qmd::read(
        src.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    )
    .expect("clean parse");
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:#?}");
    (pandoc, ctx)
}

fn cells(pandoc: &Pandoc) -> Vec<&Cell> {
    let [Block::Table(table)] = pandoc.blocks.as_slice() else {
        panic!("expected a single Table: {:#?}", pandoc.blocks);
    };
    table
        .head
        .rows
        .iter()
        .chain(table.bodies.iter().flat_map(|b| b.body.iter()))
        .flat_map(|r| r.cells.iter())
        .collect()
}

fn assert_cell_attrs(pandoc: &Pandoc) {
    let cells = cells(pandoc);
    assert_eq!(cells.len(), 3);

    let head = cells[0];
    assert_eq!(head.col_span, 2);
    assert_eq!(head.attr.0, "h1");
    assert_eq!(head.attr.1, vec!["gt_col_heading".to_string()]);
    assert!(
        head.attr.2.is_empty(),
        "colspan is consumed: {:?}",
        head.attr
    );

    let a = cells[1];
    assert_eq!(a.attr.0, "");
    assert_eq!(a.attr.1, vec!["gt_row".to_string(), "gt_left".to_string()]);
    assert_eq!(
        a.attr.2.get("style").map(String::as_str),
        Some("color: red")
    );
    assert_eq!(a.attr.2.get("data-x").map(String::as_str), Some("1"));
    // The attribute sidecar stays aligned with the attr.
    assert_eq!(a.attr_source.classes.len(), a.attr.1.len());
    assert_eq!(a.attr_source.attributes.len(), a.attr.2.len());

    let b = cells[2];
    assert_eq!(b.alignment, Alignment::Right);
    assert!(b.attr.1.is_empty() && b.attr.2.is_empty(), "{:?}", b.attr);
}

#[test]
fn leading_empty_span_attrs_go_on_the_cell() {
    let (pandoc, _ctx) = read(SRC);
    assert_cell_attrs(&pandoc);
}

#[test]
fn html_writer_emits_cell_attrs() {
    let (pandoc, ctx) = read(SRC);
    let mut buf = Vec::new();
    writers::html::write(&pandoc, &ctx, &mut buf).expect("html write");
    let html = String::from_utf8(buf).expect("utf8");
    assert!(
        html.contains("<th id=\"h1\" class=\"gt_col_heading\" colspan=\"2\">Head"),
        "head cell attrs: {html}"
    );
    assert!(
        html.contains("<td class=\"gt_row gt_left\" style=\"color: red\" data-x=\"1\">a"),
        "body cell attrs: {html}"
    );
    // An explicit `align` merges into the same single `style` attribute.
    assert!(
        html.contains("<td style=\"text-align: right;\">b"),
        "aligned cell: {html}"
    );
}

#[test]
fn qmd_writer_round_trips_cell_attrs() {
    let (pandoc, _ctx) = read(SRC);
    let mut buf = Vec::new();
    writers::qmd::write(&pandoc, &mut buf).expect("qmd write");
    let qmd = String::from_utf8(buf).expect("utf8");
    assert!(
        qmd.contains("[]{#h1 .gt_col_heading colspan=\"2\"}"),
        "cell attr missing from qmd: {qmd}"
    );
    let (again, _ctx) = read(&qmd);
    assert_cell_attrs(&again);
}

/// A table whose only extra is a cell class can't be a pipe table.
#[test]
fn a_cell_class_forces_list_table_output() {
    let src = "::: {.list-table}\n- - A\n- - []{.c} b\n:::\n";
    let (pandoc, _ctx) = read(src);
    let mut buf = Vec::new();
    writers::qmd::write(&pandoc, &mut buf).expect("qmd write");
    let qmd = String::from_utf8(buf).expect("utf8");
    assert!(qmd.contains(".list-table"), "{qmd}");
    assert!(qmd.contains("[]{.c} b"), "{qmd}");
}
