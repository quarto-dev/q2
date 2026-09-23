/*
 * tex_goldens/fixup_annotations.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `fixup-annotations` topic (plan 4.5): the two code-annotation processors through the real
 * stage list.
 */

//! Plan 4.5 end to end. The unit tests of each processor are in
//! `quarto_core::tex_fixup::annotations`; these tests render documents through the whole stage
//! list, `TexFixupStage` included.
//!
//! The snapshots (`tex_fixup-annotations__<name>.snap`) are the `.tex` text **after** the
//! fixups. The writer output before them stays in the snapshots of plans 3.2 and 6.3b.

use super::*;

const TOPIC: &str = "fixup-annotations";

fn text(name: &str, through_fixup: bool) -> String {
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
    text(name, true)
}

fn before(name: &str) -> String {
    text(name, false)
}

const LIST_MARKER: &str = "5CB6E08D-list-annote";

fn assert_annotated_clean(name: &str, tex: &str) {
    assert!(!tex.contains(LIST_MARKER), "{name}: marker left:\n{tex}");
    assert!(
        !tex.contains("\\textless{}1\\textgreater{}"),
        "{name}: annotation comment left:\n{tex}"
    );
    assert!(!tex.contains("% (1)"), "{name}: plain comment left:\n{tex}");
}

// ---- Characterization of plan 3.3's contributor (these pass from the start) ----

/// `code-annotations: none` reaches the Lua through the params blob
/// (`quarto-pre/code-annotation.lua:233,252,271,294`): it strips the annotations and emits no
/// list marker. Without the parameter the Lua keeps annotating, so the marker would survive
/// into the writer output. (Guard check: with the `code_annotations` insertion in
/// `TexFilterParamsContributor::contribute` removed, this test fails on the marker.)
#[test]
fn code_annotations_none_reaches_the_lua() {
    let tex = before("none");
    assert!(!tex.contains(LIST_MARKER), "{tex}");
    assert!(!tex.contains("\\textless{}1"), "{tex}");
    assert!(!tex.contains("% (1)"), "{tex}");
    // The default keeps annotating, so the same document shape does carry the marker.
    assert!(before("highlighted").contains(LIST_MARKER));
}

/// `false` disables the annotation machinery: no marker, and the `# <1>` comments stay as
/// ordinary code text (the list is an ordinary ordered list).
#[test]
fn code_annotations_false_reaches_the_lua() {
    let tex = before("false");
    assert!(!tex.contains(LIST_MARKER), "{tex}");
    assert!(tex.contains("\\textless{}1\\textgreater{}"), "{tex}");
    assert!(tex.contains("\\begin{enumerate}"), "{tex}");
}

/// `text-highlighting` selects the Lua's branch (`processLaTeXAnnotation`,
/// `code-annotation.lua:233-247`): highlighting on leaves a `\CommentTok{...}` annotation line
/// for the first processor, `highlight-style: none` a plain `% (N)` line. (Guard check: with
/// the `text-highlighting` insertion removed the Lua takes its no-highlighting branch even for
/// highlighted code, and the first assertion fails.)
#[test]
fn text_highlighting_selects_the_annotation_form() {
    let on = before("highlighted");
    assert!(
        on.contains("\\CommentTok{\\# \\textless{}1\\textgreater{}}"),
        "{on}"
    );
    assert!(!on.contains("% (1)"), "{on}");
    let off = before("plain");
    assert!(off.contains("% (1)"), "{off}");
    assert!(!off.contains("\\CommentTok"), "{off}");
}

/// The feeders are reachable: the list placeholder and the `\circled` definition arrive in the
/// writer output (`code_meta` adds tikz and `\newcommand*\circled`, `code-annotation.lua:268-281`).
#[test]
fn the_lua_feeds_the_markers_and_defines_circled() {
    for name in ["highlighted", "plain"] {
        let tex = before(name);
        assert!(
            tex.contains("\\item[5CB6E08D-list-annote-1]"),
            "{name}:\n{tex}"
        );
        assert!(tex.contains("\\newcommand*\\circled[1]"), "{name}:\n{tex}");
        assert!(tex.contains("{tikz}"), "{name}:\n{tex}");
    }
}

// ---- The processors through the stage ----

#[test]
fn highlighted_annotations_become_circled_numbers() {
    let tex = after("highlighted");
    assert_annotated_clean("highlighted", &tex);
    assert!(
        tex.contains("\\hspace*{\\fill}\\NormalTok{\\circled{1}}"),
        "{tex}"
    );
    assert!(
        tex.contains("\\hspace*{\\fill}\\NormalTok{\\circled{2}}"),
        "{tex}"
    );
    // The second `<2>` collapses: two code lines carry the number 2 in the source, one in the
    // output.
    assert_eq!(tex.matches("\\circled{2}}").count(), 1, "{tex}");
    assert!(tex.contains("\\item[\\circled{1}]"), "{tex}");
    assert_tex_snapshot(TOPIC, "highlighted", &tex);
}

#[test]
fn plain_annotations_are_padded_to_column_75() {
    let tex = after("plain");
    assert_annotated_clean("plain", &tex);
    let line = tex
        .lines()
        .find(|l| l.starts_with("x = 1") && l.ends_with("(1)"))
        .unwrap_or_else(|| panic!("no padded annotation line:\n{tex}"));
    assert_eq!(line.chars().count(), 75, "{line:?}");
    assert!(tex.contains("\\item[\\circled{1}]"), "{tex}");
    assert_tex_snapshot(TOPIC, "plain", &tex);
}

/// The "last annotation" state resets at each `\begin{Shaded}`, so `<1>` in the second block is
/// not collapsed against `<1>` in the first.
#[test]
fn numbers_restart_in_each_block() {
    let tex = after("two-blocks");
    assert_annotated_clean("two-blocks", &tex);
    assert_eq!(
        tex.matches("\\hspace*{\\fill}\\NormalTok{\\circled{1}}")
            .count(),
        2,
        "{tex}"
    );
    assert_tex_snapshot(TOPIC, "two-blocks", &tex);
}

/// With the setting off the processors are not registered: the stage leaves the code lines
/// exactly as the writer produced them (for `none` the Lua already removed the comments, for
/// `false` they stay as code text) and no circled number appears.
#[test]
fn annotations_none_and_false_register_no_processor() {
    for name in ["none", "false"] {
        let tex = after(name);
        assert!(!tex.contains(LIST_MARKER), "{name}:\n{tex}");
        assert!(!tex.contains("\\circled{1}}"), "{name}:\n{tex}");
        assert!(
            !tex.contains("\\hspace*{\\fill}\\NormalTok"),
            "{name}:\n{tex}"
        );
        assert!(tex.contains("x }\\OperatorTok{=}"), "{name}:\n{tex}");
        assert_eq!(
            tex,
            before(name),
            "{name}: the stage changed the writer output"
        );
        assert_tex_snapshot(TOPIC, name, &tex);
    }
}
