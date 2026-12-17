/*
 * pipe_table_colwidths.rs
 *
 * Pandoc gives a pipe table column widths, proportional to the delimiter
 * row's cell lengths, when any line of the table is longer than
 * `--columns` (72). The LaTeX writer then emits `p{}` column specs
 * (latex-fix plan 2.3, `q1/2023/11/21/7655`: a knitr `kable` table).
 *
 * Copyright (c) 2026 Posit, PBC
 */

use pampa::pandoc::{Block, ColWidth};

fn col_widths(input: &str) -> Vec<ColWidth> {
    let (ast, _ctx, _w) = pampa::readers::qmd::read(
        input.as_bytes(),
        false,
        "t.qmd",
        &mut std::io::sink(),
        true,
        None,
    )
    .expect("parse failed");
    for b in &ast.blocks {
        if let Block::Table(t) = b {
            return t.colspec.iter().map(|(_, w)| w.clone()).collect();
        }
    }
    panic!("no table in {input:?}");
}

fn widths_f64(ws: &[ColWidth]) -> Vec<f64> {
    ws.iter()
        .map(|w| match w {
            ColWidth::Percentage(p) => *p,
            ColWidth::Default => panic!("expected explicit width"),
        })
        .collect()
}

#[test]
fn short_table_keeps_default_widths() {
    let ws = col_widths("| a | b |\n|:--|--:|\n| 1 | 2 |\n");
    assert!(ws.iter().all(|w| matches!(w, ColWidth::Default)));
}

#[test]
fn long_body_row_sets_widths_from_delimiter_cells() {
    // Delimiter cells are ":--" (3) and "-----------:" (12): 3/15 and 12/15.
    let long = "2".repeat(80);
    let ws = widths_f64(&col_widths(&format!(
        "| a | b |\n|:--|-----------:|\n| 1 | {long} |\n"
    )));
    assert!((ws[0] - 0.2).abs() < 1e-9, "{ws:?}");
    assert!((ws[1] - 0.8).abs() < 1e-9, "{ws:?}");
}

#[test]
fn delimiter_cell_whitespace_counts() {
    // " :--- " and " ---: " are both 6 wide.
    let long = "2".repeat(80);
    let ws = widths_f64(&col_widths(&format!(
        "| a | b |\n| :--- | ---: |\n| 1 | {long} |\n"
    )));
    assert!((ws[0] - 0.5).abs() < 1e-9, "{ws:?}");
}

#[test]
fn line_length_threshold_is_72() {
    let row = |n: usize| format!("| a | b |\n|--|---|\n| 1 | {} |\n", "2".repeat(n - 8));
    assert!(
        col_widths(&row(72))
            .iter()
            .all(|w| matches!(w, ColWidth::Default))
    );
    assert!(
        col_widths(&row(73))
            .iter()
            .all(|w| matches!(w, ColWidth::Percentage(_)))
    );
}
