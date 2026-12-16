/*
 * test_list_table_footer_rows.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * List-table `footer-rows` (bd-j3azqw1a), a q2 extension: the last N rows
 * become the table foot. The HTML writer emits them in `<tfoot>`, and the
 * qmd writer writes them last with `footer-rows` so they read back as foot.
 */

use pampa::pandoc::{Block, Pandoc};
use pampa::readers;
use pampa::writers;
use quarto_pandoc_types::table::Table;

const SRC: &str = "::: {.list-table footer-rows=\"1\"}\n\
- - A\n  - B\n\
- - a\n  - b\n\
- - c\n  - d\n\
- - Source: me\n  - x\n\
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

fn table(pandoc: &Pandoc) -> &Table {
    let [Block::Table(table)] = pandoc.blocks.as_slice() else {
        panic!("expected a single Table: {:#?}", pandoc.blocks);
    };
    table
}

fn assert_sections(pandoc: &Pandoc) {
    let t = table(pandoc);
    assert_eq!(t.head.rows.len(), 1);
    assert_eq!(t.bodies.len(), 1);
    assert_eq!(t.bodies[0].body.len(), 2);
    assert_eq!(t.foot.rows.len(), 1);
    assert!(
        !t.attr.2.contains_key("footer-rows"),
        "footer-rows is consumed: {:?}",
        t.attr
    );
}

#[test]
fn footer_rows_become_the_foot() {
    let (pandoc, _ctx) = read(SRC);
    assert_sections(&pandoc);
}

#[test]
fn too_many_footer_rows_means_no_foot() {
    let src = SRC.replace("footer-rows=\"1\"", "footer-rows=\"4\"");
    let (pandoc, _ctx) = read(&src);
    let t = table(&pandoc);
    assert!(t.foot.rows.is_empty());
    assert_eq!(t.bodies[0].body.len(), 3);
}

#[test]
fn html_writer_puts_footer_rows_in_tfoot() {
    let (pandoc, ctx) = read(SRC);
    let mut buf = Vec::new();
    writers::html::write(&pandoc, &ctx, &mut buf).expect("html write");
    let html = String::from_utf8(buf).expect("utf8");
    let tfoot = &html[html.find("<tfoot>").expect("tfoot")..html.find("</tfoot>").unwrap()];
    assert!(tfoot.contains("Source: me"), "{html}");
    let tbody = &html[html.find("<tbody>").unwrap()..html.find("</tbody>").unwrap()];
    assert!(!tbody.contains("Source: me"), "{html}");
}

#[test]
fn qmd_writer_round_trips_footer_rows() {
    let (pandoc, _ctx) = read(SRC);
    let mut buf = Vec::new();
    writers::qmd::write(&pandoc, &mut buf).expect("qmd write");
    let qmd = String::from_utf8(buf).expect("utf8");
    assert!(qmd.contains("footer-rows=\"1\""), "{qmd}");
    let (again, _ctx) = read(&qmd);
    assert_sections(&again);
}
