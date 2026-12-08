/*
 * tex_goldens/fixup_floats.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `fixup-floats` topic (plan 4.2): the GUID, callout float-hold and longtable
 * bottom-caption processors through the real stage list.
 */

//! Plan 4.2 end to end. The unit tests of each processor are in
//! `quarto_core::tex_fixup::floats`; these tests render documents through the whole stage list,
//! `TexFixupStage` included, and check that no marker is left behind.
//!
//! The snapshots (`tex_fixup-floats__<name>.snap`) are the `.tex` text **after** the fixups.
//! The writer output before them stays in the snapshots of plans 3.2 and 6.3b, which this plan
//! does not re-bless.

use super::*;

/// The marker strings the three processors consume.
const MARKERS: [&str; 3] = [
    "%quarto-define-uuid:",
    "%quarto-end-define-uuid",
    "85b77c8a-261c-4f58-9b04-f21c67e0a758",
];

fn fixture_text(topic: &str, name: &str, through_fixup: bool) -> String {
    let temp = tempfile::TempDir::new().unwrap();
    copy_dir(&fixtures_dir().join(topic), temp.path());
    try_render_dir_through(
        temp.path(),
        &format!("{name}.qmd"),
        "latex",
        None,
        through_fixup,
    )
    .unwrap_or_else(|e| panic!("{topic}/{name}: {e}"))
    .0
}

fn after(topic: &str, name: &str) -> String {
    fixture_text(topic, name, true)
}

fn before(topic: &str, name: &str) -> String {
    fixture_text(topic, name, false)
}

fn assert_no_markers(tex: &str) {
    for marker in MARKERS {
        assert!(!tex.contains(marker), "`{marker}` left behind:\n{tex}");
    }
}

fn line_index(tex: &str, needle: &str) -> usize {
    tex.lines()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("`{needle}` not found:\n{tex}"))
}

// ---- GUIDs ----

/// Characterization of the Lua feeder (plan 3.2 proved the protocol in general; this plan
/// re-verifies it for the table with a citation): the writer output carries the definition and
/// the placeholder, so the processor has something to resolve.
#[test]
fn the_lua_emits_the_guid_markers_for_a_float_table_with_a_citation() {
    let tex = before("fixup-floats", "guid-table-citation");
    for marker in MARKERS {
        assert!(tex.contains(marker), "`{marker}` missing:\n{tex}");
    }
    assert!(
        tex.contains("-1-85b77c8a-261c-4f58-9b04-f21c67e0a758"),
        "{tex}"
    );
}

#[test]
fn the_guid_definition_replaces_the_placeholder_in_the_table() {
    let tex = after("fixup-floats", "guid-table-citation");
    assert_no_markers(&tex);
    assert!(
        tex.contains("The TeXbook &\n\\citep{knuth84} \\\\"),
        "{tex}"
    );
    assert_tex_snapshot("fixup-floats", "guid-table-citation", &tex);
}

// ---- Callout float hold ----

#[test]
fn floats_in_a_callout_keep_their_hold() {
    let tex = after("fixup-floats", "callout-listing");
    assert_no_markers(&tex);
    // The vendored Lua already holds floats it renders inside a callout, so the text pass
    // finds only `[H]` lines here; it is the safety net for a bare `\begin{figure}` line.
    assert!(tex.contains("\\begin{codelisting}[H]"), "{tex}");
    assert!(tex.contains("\\begin{figure}[H]"), "{tex}");
    assert!(!tex.contains("\\begin{figure}\n"), "{tex}");
    assert_tex_snapshot("fixup-floats", "callout-listing", &tex);
}

// ---- Bottom captions ----

#[test]
fn a_bottom_caption_moves_after_the_table_body() {
    let tex = after("fixup-floats", "bottom-caption");
    assert_no_markers(&tex);
    let caption = line_index(&tex, "\\caption{A bottom caption}");
    assert!(caption > line_index(&tex, "\\endhead"), "{tex}");
    assert!(caption < line_index(&tex, "\\endlastfoot"), "{tex}");
    assert_eq!(
        tex.matches("\\caption{A bottom caption}").count(),
        1,
        "{tex}"
    );
    assert_tex_snapshot("fixup-floats", "bottom-caption", &tex);
}

/// `cap-location: bottom` sets the table location too (`tblCapLocation`).
#[test]
fn cap_location_bottom_moves_the_caption_as_well() {
    let qmd = "---\ntitle: T\ncap-location: bottom\n---\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n: Caption {#tbl-one}\n";
    let tex = render_to_tex_with_fixup(qmd, "latex");
    assert!(
        line_index(&tex, "\\caption{Caption}") > line_index(&tex, "\\endhead"),
        "{tex}"
    );
}

/// With the default (top) location the processor is not registered: the caption stays in the
/// table head, before the first rule.
#[test]
fn a_top_caption_stays_in_the_head() {
    let qmd = "---\ntitle: T\n---\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n: Caption {#tbl-one}\n";
    let tex = render_to_tex_with_fixup(qmd, "latex");
    assert!(
        line_index(&tex, "\\caption{Caption}") < line_index(&tex, "\\toprule"),
        "{tex}"
    );
}

/// The captionless `longtable` to `longtable*` rule is Lua (`quarto-post/latex.lua`, a
/// `RawBlock` handler), not a fixup: reachability only. The rewrite is already in the writer
/// output, and the text pass leaves it alone.
#[test]
fn the_captionless_longtable_rule_is_lua_and_needs_no_fixup() {
    let qmd = "---\ntitle: T\n---\n\n```{=latex}\n\\begin{longtable}[]{ll}\na & b \\\\\n\\end{longtable}\n```\n";
    let b = render_to_tex_before_fixup(qmd, "latex");
    let a = render_to_tex_with_fixup(qmd, "latex");
    assert!(b.contains("\\begin{longtable*}[]{ll}"), "{b}");
    assert_eq!(a, b, "a captionless table needs no text pass");
}

// ---- The documents of other topics pass through unchanged ----

/// Floats with crossrefs and callouts with figures (plan 6.3b's documents) carry none of the
/// three markers and are not rewritten: their writer snapshots stay valid.
#[test]
fn documents_of_other_topics_need_no_rewrite_and_carry_no_marker() {
    for (topic, name) in [
        ("floats", "floats-crossrefs"),
        ("callouts", "callouts-figures"),
    ] {
        let a = after(topic, name);
        assert_no_markers(&a);
        assert_eq!(a, before(topic, name), "{topic}/{name}");
    }
}
