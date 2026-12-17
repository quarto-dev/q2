/*
 * tex_goldens/fixup_margin.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `fixup-margin` topic (plan 4.4): the side-caption, table column margin, footnote to
 * sidenote, caption-footnote and table-sidenote processors through the real stage list.
 */

//! Plan 4.4 end to end. The unit tests of each processor are in
//! `quarto_core::tex_fixup::margin`; these tests render documents through the whole stage list,
//! `TexFixupStage` included, and check that no marker is left behind.
//!
//! The snapshots (`tex_fixup-margin__<name>.snap`) are the `.tex` text **after** the fixups. The
//! writer output before them stays in the snapshots of plans 3.2 and 6.3b.

use super::*;

const TOPIC: &str = "fixup-margin";

/// The markers the processors consume.
const MARKERS: [&str; 3] = [
    "quartopost-sidecaption-206BE349",
    "quarto-tables-in-margin-AB1927C9",
    "\\footnote{",
];

const FIXTURES: [&str; 9] = [
    "margin-footnote-only",
    "wide-table",
    "margin-footnote",
    "margin-figure",
    "margin-table",
    "side-caption",
    "table-footnote-float",
    "table-footnote-plain",
    "caption-footnote",
];

fn fixture_text(name: &str, through_fixup: bool) -> String {
    let temp = tempfile::TempDir::new().unwrap();
    copy_dir(&fixtures_dir().join(TOPIC), temp.path());
    try_render_dir_through(
        temp.path(),
        &format!("{name}.qmd"),
        "latex",
        None,
        through_fixup,
    )
    .unwrap_or_else(|e| panic!("{TOPIC}/{name}: {e}"))
    .0
}

fn after(name: &str) -> String {
    fixture_text(name, true)
}

fn before(name: &str) -> String {
    fixture_text(name, false)
}

fn assert_no_markers(name: &str, tex: &str) {
    for marker in MARKERS {
        // `\footnote{` legitimately remains in a document that does not use margin references;
        // only the margin fixtures promise none.
        if marker == "\\footnote{" && !tex.contains("sidenote") {
            continue;
        }
        assert!(
            !tex.contains(marker),
            "{name}: `{marker}` left behind:\n{tex}"
        );
    }
}

#[test]
fn no_marker_is_left_behind_in_any_fixture() {
    for name in FIXTURES {
        assert_no_markers(name, &after(name));
    }
}

// ---- Characterization of plan 3.3's contributor ----

/// With `reference-location: margin` the Lua reads the parameter from the filter-params blob
/// (`marginReferences()` in `layout/meta.lua` calls `param('reference-location', 'document')`),
/// so `\sidenote`, `\marginnote` and their packages reach the `.tex` only when plan 3.3's
/// contributor supplies it. Q2 does not forward `--reference-location=margin` to Pandoc (it
/// rejects the value; `test_tex_does_not_forward_reference_location_margin` pins the arguments),
/// so the render succeeding at all is part of the evidence.
#[test]
fn the_margin_reference_parameter_reaches_the_lua_and_the_fixup() {
    // A document with only a footnote has no column content, so the packages are loaded only
    // when the Lua sees `reference-location: margin` through the params blob
    // (`layout/meta.lua:106`).
    let only = after("margin-footnote-only");
    assert!(only.contains("{sidenotes}"), "{only}");
    assert!(only.contains("{marginnote}"), "{only}");
    assert!(
        only.contains("\\sidenote{\\footnotesize ONLY\\_NOTE\\_TEXT}"),
        "{only}"
    );
    let tex = after("margin-footnote");
    assert!(
        tex.contains("\\sidenote{\\footnotesize MARGIN\\_NOTE\\_TEXT}"),
        "{tex}"
    );
    assert!(tex.contains("\\marginnote{"), "{tex}");
    assert!(tex.contains("{sidenotes}"), "{tex}");
    assert!(tex.contains("{marginnote}"), "{tex}");
    assert!(!tex.contains("\\footnote{"), "{tex}");
    assert_tex_snapshot(TOPIC, "margin-footnote", &tex);
}

/// Without the setting, footnotes stay footnotes.
#[test]
fn without_margin_references_footnotes_stay_footnotes() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        temp.path().join("doc.qmd"),
        "---\ntitle: T\n---\n\nText.[^1]\n\n[^1]: PLAIN_NOTE\n",
    )
    .unwrap();
    let tex = try_render_dir_through(temp.path(), "doc.qmd", "latex", None, true)
        .unwrap()
        .0;
    assert!(tex.contains("\\footnote{PLAIN\\_NOTE}"), "{tex}");
    assert!(!tex.contains("{sidenotes}"), "{tex}");
    assert!(!tex.contains("\\sidenote{"), "{tex}");
}

// ---- Margin content ----

#[test]
fn margin_figures_use_the_marginfigure_environment() {
    let tex = after("margin-figure");
    assert!(tex.contains("\\begin{marginfigure}"), "{tex}");
    assert_tex_snapshot(TOPIC, "margin-figure", &tex);
}

#[test]
fn margin_tables_in_wide_columns_have_their_boundary_comments_eaten() {
    // The widening itself needs `p{(\columnwidth - N\tabcolsep)` column specs, which the q2
    // pipe table reader does not produce (no relative widths), so the unit tests cover it; here
    // the markers the Lua emits are consumed.
    let b = before("wide-table");
    assert!(
        b.contains("% quarto-tables-in-margin-AB1927C9:begin"),
        "{b}"
    );
    assert!(b.contains("% quarto-tables-in-margin-AB1927C9:end"), "{b}");
    let tex = after("wide-table");
    assert_tex_snapshot(TOPIC, "wide-table", &tex);
}

#[test]
fn side_captions_redefine_the_longtable_caption() {
    let b = before("side-caption");
    assert!(b.contains("%quartopost-sidecaption-206BE349"), "{b}");
    let tex = after("side-caption");
    assert!(tex.contains("\\def\\LT@makecaption#1#2#3{%"), "{tex}");
    assert_tex_snapshot(TOPIC, "side-caption", &tex);
}

// ---- Footnotes in captions and tables ----

#[test]
fn a_caption_footnote_is_lifted_below_the_figure() {
    let b = before("caption-footnote");
    assert!(b.contains("\\footnote{CAPTION\\_NOTE\\_TEXT}"), "{b}");
    let tex = after("caption-footnote");
    assert!(tex.contains("\\footnotemark{}"), "{tex}");
    assert!(
        tex.contains("\\footnotetext{CAPTION\\_NOTE\\_TEXT}"),
        "{tex}"
    );
    assert_tex_snapshot(TOPIC, "caption-footnote", &tex);
}

/// Pandoc's writer already turns a note in a table cell or caption into `\footnotemark{}` plus
/// `\footnotetext{}` after the table, so no `\sidenote{` reaches the table environments from
/// these sources and the table sidenote processors have nothing to move here (their unit tests
/// feed them `\sidenote` text directly). The test pins that nothing is left behind.
#[test]
fn table_notes_use_pandocs_footnotemark_route() {
    for name in ["table-footnote-float", "table-footnote-plain"] {
        let tex = after(name);
        assert!(tex.contains("\\footnotemark{}"), "{name}:\n{tex}");
        assert!(tex.contains("\\footnotetext{"), "{name}:\n{tex}");
        assert!(!tex.contains("\\sidenote{"), "{name}:\n{tex}");
        assert_tex_snapshot(TOPIC, name, &tex);
    }
}
