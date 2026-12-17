/*
 * tex_goldens/fixup_bibliography.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `fixup-bibliography` topic (plan 4.3): the refs-div placement and the margin-citation
 * processors through the real stage list.
 */

//! Plan 4.3 end to end. The unit tests of each processor are in
//! `quarto_core::tex_fixup::bibliography`; these tests render documents through the whole stage
//! list, `TexFixupStage` included, and check that no marker is left behind.
//!
//! The snapshots (`tex_fixup-bibliography__<name>.snap`) are the `.tex` text **after** the
//! fixups. The writer output before them stays in the snapshots of plans 3.2 and 6.3b, which
//! this plan does not re-bless.

use super::*;

const TOPIC: &str = "fixup-bibliography";

/// The markers the processors consume.
const MARKERS: [&str; 2] = ["%bib-loc-124C8010", "{?quarto-cite:"];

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

fn assert_no_markers(tex: &str) {
    for marker in MARKERS {
        assert!(!tex.contains(marker), "`{marker}` left behind:\n{tex}");
    }
}

/// Every fixture of the topic leaves no marker behind.
#[test]
fn no_marker_is_left_behind_in_any_fixture() {
    for name in [
        "refs-natbib",
        "refs-biblatex",
        "plain-natbib",
        "plain-biblatex",
        "plain-citeproc",
        "margin-natbib",
        "margin-biblatex",
        "margin-natbib-refs",
        "margin-biblatex-refs",
        "margin-citeproc",
    ] {
        assert_no_markers(&after(name));
    }
}

// ---- Characterization of plan 3.3's contributor ----

/// With `citation-location: margin` the Lua reads the parameter from the filter-params blob
/// (`marginCitations()` in `layout/meta.lua` calls `param('citation-location', 'document')`), so
/// the placeholders reach the writer output only when plan 3.3's contributor supplies it.
#[test]
fn the_margin_citation_parameter_reaches_the_lua_for_natbib_and_biblatex() {
    for name in ["margin-natbib", "margin-biblatex"] {
        let tex = before(name);
        assert!(tex.contains("{?quarto-cite:knuth84}"), "{name}:\n{tex}");
    }
    // Without the setting there is no placeholder to rewrite.
    for name in ["plain-natbib", "plain-biblatex"] {
        let tex = before(name);
        assert!(!tex.contains("{?quarto-cite:"), "{name}:\n{tex}");
    }
}

// ---- Refs div ----

#[test]
fn the_natbib_refs_div_places_the_bibliography_at_the_marker() {
    let b = before("refs-natbib");
    assert!(b.contains("%bib-loc-124C8010"), "{b}");
    let tex = after("refs-natbib");
    assert_no_markers(&tex);
    assert!(
        tex.contains("\\renewcommand{\\bibsection}{}\n\\bibliography{refs.bib}\n"),
        "{tex}"
    );
    // Pandoc's own `\bibliography` line is eaten: exactly one remains.
    assert_eq!(tex.matches("\\bibliography{refs.bib}").count(), 1, "{tex}");
    assert_tex_snapshot(TOPIC, "refs-natbib", &tex);
}

#[test]
fn the_biblatex_refs_div_places_the_bibliography_at_the_marker() {
    let tex = after("refs-biblatex");
    assert_no_markers(&tex);
    assert_eq!(
        tex.matches("\\printbibliography").count(),
        1,
        "Pandoc's bare line is eaten:\n{tex}"
    );
    assert!(tex.contains("\\printbibliography[heading=none]\n"), "{tex}");
    assert_tex_snapshot(TOPIC, "refs-biblatex", &tex);
}

/// No refs div: nothing to place, so the writer output is not rewritten.
#[test]
fn documents_without_a_refs_div_or_margin_citations_are_not_rewritten() {
    for name in ["plain-natbib", "plain-biblatex", "plain-citeproc"] {
        let a = after(name);
        assert_no_markers(&a);
        assert_eq!(a, before(name), "{name}");
    }
    assert_tex_snapshot(TOPIC, "plain-natbib", &after("plain-natbib"));
    assert_tex_snapshot(TOPIC, "plain-biblatex", &after("plain-biblatex"));
    assert_tex_snapshot(TOPIC, "plain-citeproc", &after("plain-citeproc"));
}

// ---- Margin citations ----

#[test]
fn natbib_margin_citations_use_bibentry_and_save_the_bibliography_in_a_box() {
    let tex = after("margin-natbib");
    assert_no_markers(&tex);
    assert!(tex.contains("\\bibentry{knuth84}"), "{tex}");
    assert!(
        tex.contains(
            "\\newsavebox\\mytempbib\n\\savebox\\mytempbib{\\parbox{\\textwidth}{\\bibliography{refs.bib}}}\n"
        ),
        "{tex}"
    );
    assert_tex_snapshot(TOPIC, "margin-natbib", &tex);
}

#[test]
fn biblatex_margin_citations_use_fullcite_and_blank_the_bibliography() {
    let tex = after("margin-biblatex");
    assert_no_markers(&tex);
    assert!(tex.contains("\\fullcite{knuth84}"), "{tex}");
    assert!(
        !tex.lines().any(|l| l == "\\printbibliography"),
        "the bare line is blanked:\n{tex}"
    );
    assert_tex_snapshot(TOPIC, "margin-biblatex", &tex);
}

/// Quarto 1's behavior: the refs-div replacement is one two-line string the natbib suppressor
/// does not match, so the bibliography prints at the refs div.
#[test]
fn natbib_margin_with_a_refs_div_still_prints_the_bibliography() {
    let tex = after("margin-natbib-refs");
    assert_no_markers(&tex);
    assert!(
        tex.contains("\\renewcommand{\\bibsection}{}\n\\bibliography{refs.bib}\n"),
        "{tex}"
    );
    assert!(!tex.contains("\\mytempbib"), "{tex}");
    assert_tex_snapshot(TOPIC, "margin-natbib-refs", &tex);
}

#[test]
fn biblatex_margin_with_a_refs_div_still_prints_the_bibliography() {
    let tex = after("margin-biblatex-refs");
    assert_no_markers(&tex);
    assert!(tex.contains("\\printbibliography[heading=none]\n"), "{tex}");
    assert_tex_snapshot(TOPIC, "margin-biblatex-refs", &tex);
}

// ---- Citeproc (plan 3.1, D42 reversed) ----

/// Citeproc margin citations keep the inline citation, move the bibliography entry into a margin
/// `\marginpar`, and leave no placeholder or body bibliography, and report nothing.
#[test]
fn citeproc_margin_citations_place_the_entry_in_the_margin() {
    let temp = tempfile::TempDir::new().unwrap();
    copy_dir(&fixtures_dir().join(TOPIC), temp.path());
    let (tex, diagnostics) =
        try_render_dir_through(temp.path(), "margin-citeproc.qmd", "latex", None, true)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_no_markers(&tex);
    assert!(tex.contains("Knuth"), "citations are resolved:\n{tex}");
    assert!(tex.contains("\\marginpar"), "{tex}");
    // The body bibliography is gone; each entry sits in its margin `CSLReferences` block.
    assert!(!tex.contains("\\label{refs}"), "{tex}");
    assert!(!tex.contains("\\begin{CSLReferences}{1}{1}"), "{tex}");
    assert!(
        tex.contains("\\marginpar{\\begin{footnotesize}\n\\begin{CSLReferences}{2}{0}"),
        "{tex}"
    );
    assert!(
        diagnostics
            .iter()
            .all(|d| d.code.as_deref() != Some("Q-28-9")),
        "{diagnostics:?}"
    );
    assert_tex_snapshot(TOPIC, "margin-citeproc", &tex);
}
