/*
 * tex_goldens/koma.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `koma` topic (plan 3.5): KOMA defaults, the `scrbook` rule and the heading shift.
 */

//! End-to-end checks of the LaTeX defaults of plan 3.5 through the real Pandoc-hybrid stage list:
//! the `\documentclass` line, the `\KOMAoption` include and the section commands of the `.tex`.
//! The rules themselves are unit-tested in `pandoc_target/tex_koma.rs`.

use super::*;

fn render(front_matter: &str, body: &str) -> String {
    render_to_tex_before_fixup(&format!("---\n{front_matter}\n---\n\n{body}\n"), "latex")
}

/// The `\documentclass[...]{...}` line, as written.
fn class_line(tex: &str) -> String {
    let start = tex.find("\\documentclass").expect("documentclass");
    // The options can wrap onto several lines; take through the class's closing brace.
    let rest = &tex[start..];
    let brace = rest.find('{').unwrap();
    let end = rest[brace..].find('}').unwrap() + brace;
    rest[..=end].replace(['\n', ' '], "")
}

#[test]
fn a_plain_document_gets_the_koma_defaults() {
    let tex = render("title: T", "Body.");
    let line = class_line(&tex);
    assert!(line.ends_with("{scrartcl}"), "{line}");
    for option in ["DIV=11", "numbers=noendperiod", "letterpaper"] {
        assert!(line.contains(option), "`{option}` missing in {line}\n{tex}");
    }
    assert!(
        tex.contains("\\KOMAoption{captions}{tableheading}"),
        "{tex}"
    );
}

#[test]
fn caption_locations_choose_the_koma_caption_options() {
    let tex = render("fig-cap-location: top\ntbl-cap-location: bottom", "Body.");
    assert!(
        tex.contains("\\KOMAoption{captions}{tablesignature,figureheading}"),
        "{tex}"
    );
}

#[test]
fn german_documents_drop_numbers_noendperiod() {
    let tex = render("lang: de", "Body.");
    let line = class_line(&tex);
    assert!(line.contains("DIV=11"), "{line}");
    assert!(!line.contains("numbers=noendperiod"), "{line}");
}

#[test]
fn a_users_classoption_replaces_the_matching_default() {
    let tex = render("classoption:\n  - DIV=14", "Body.");
    let line = class_line(&tex);
    assert!(line.contains("DIV=14"), "{line}");
    assert!(!line.contains("DIV=11"), "{line}");
    assert!(line.contains("numbers=noendperiod"), "{line}");
}

#[test]
fn a_foreign_documentclass_keeps_its_class_and_gets_no_koma_defaults() {
    let tex = render("documentclass: article", "Body.");
    let line = class_line(&tex);
    assert!(line.ends_with("{article}"), "{line}");
    assert!(!line.contains("DIV=11"), "{line}");
    assert!(!tex.contains("\\KOMAoption{captions}"), "{tex}");
}

#[test]
fn a_custom_template_partial_turns_koma_off() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("fonts.latex"), "% USER-FONTS\n").unwrap();
    std::fs::write(
        temp.path().join("doc.qmd"),
        "---\ntemplate-partials: [fonts.latex]\n---\n\nBody.\n",
    )
    .unwrap();
    let tex = render_dir_to_tex_before_fixup(temp.path(), "doc.qmd", "latex", None);
    assert!(!tex.contains("\\KOMAoption{captions}"), "{tex}");
    assert!(!class_line(&tex).contains("DIV=11"), "{tex}");
}

/// No level-1 heading and `number-sections` on: every heading moves up a level, so `##` becomes
/// `\section`.
#[test]
fn headings_shift_up_without_a_level_one_heading() {
    let tex = render("number-sections: true", "## Alpha\n\n### Beta");
    assert!(tex.contains("\\section{Alpha}"), "{tex}");
    assert!(tex.contains("\\subsection{Beta}"), "{tex}");
}

#[test]
fn headings_do_not_shift_with_a_level_one_heading() {
    let tex = render("number-sections: true", "# Alpha\n\n## Beta");
    assert!(tex.contains("\\section{Alpha}"), "{tex}");
    assert!(tex.contains("\\subsection{Beta}"), "{tex}");
}

#[test]
fn headings_do_not_shift_without_number_sections() {
    // Unnumbered output keeps the command and turns numbering off with `secnumdepth`.
    let tex = render("title: T", "## Alpha");
    assert!(tex.contains("\\subsection{Alpha}"), "{tex}");
    assert!(tex.contains("secnumdepth}{-\\maxdimen}"), "{tex}");
}

#[test]
fn an_explicit_shift_or_division_wins_over_the_automatic_shift() {
    let tex = render(
        "number-sections: true\nshift-heading-level-by: 0",
        "## Alpha",
    );
    assert!(tex.contains("\\subsection{Alpha}"), "{tex}");
    let tex = render(
        "number-sections: true\ntop-level-division: section",
        "## Alpha",
    );
    assert!(tex.contains("\\subsection{Alpha}"), "{tex}");
}

/// The shift is decided before the `scrbook` rule: a `scrbook` document with no level-1 heading
/// is not shifted (`##` stays a `\section`, as that class places it; a shift would make it a
/// `\chapter`), and `number-sections` is then turned on.
#[test]
fn scrbook_numbers_sections_and_is_not_shifted() {
    let tex = render("documentclass: scrbook", "## Alpha");
    assert!(tex.contains("\\section{Alpha}"), "{tex}");
    assert!(!tex.contains("\\chapter{Alpha}"), "shifted:\n{tex}");
    assert!(class_line(&tex).ends_with("{scrbook}"), "{tex}");
    assert!(
        !tex.contains("secnumdepth}{-\\maxdimen}"),
        "numbered:\n{tex}"
    );
}

#[test]
fn scrbook_respects_number_sections_false() {
    let tex = render("documentclass: scrbook\nnumber-sections: false", "## Alpha");
    assert!(tex.contains("secnumdepth}{-\\maxdimen}"), "{tex}");
}

/// The `\KOMAoption` include, the document's own header includes and the preamble code the Lua
/// filters append (a callout loads `tcolorbox`) all reach the preamble, each once: they share the
/// metadata `header-includes`, since an `--include-in-header` file would make Pandoc drop the
/// Lua-appended part.
#[test]
fn koma_include_authored_includes_and_filter_preamble_coexist() {
    let tex = render(
        "header-includes: |\n  \\usepackage{authoredpkg}",
        "::: {.callout-note}\nNote body.\n:::",
    );
    let begin = tex.find("\\begin{document}").unwrap();
    for needle in [
        "\\KOMAoption{captions}{tableheading}",
        "\\usepackage{authoredpkg}",
        "\\usepackage[skins,breakable]{tcolorbox}",
    ] {
        assert_eq!(tex.matches(needle).count(), 1, "`{needle}`:\n{tex}");
        assert!(tex.find(needle).unwrap() < begin, "`{needle}` after begin");
    }
}
