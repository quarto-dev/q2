//! Plan 1.2 of the LaTeX fix plans: `route_crossref_resolved_ref`'s LaTeX branch.
//!
//! For a LaTeX-family output the shim writes a cross-reference as the prefix plus a raw
//! `\ref{id}` (Quarto 1's `crossref/refs.lua:72-86`), so LaTeX prints the number from its own
//! counter. Expected values come from `refs.lua`, not from q2's earlier `\hyperref[id]{Name~N}`.
//!
//! The documents render through the real pipeline up to the Pandoc write (the `.tex` before
//! fixups), so the Lua shim, Pandoc's LaTeX writer and the diagnostics all run as in a render.

use crate::tex_goldens::{render_to_tex_before_fixup, render_to_tex_with_diagnostics};

fn latex(body: &str) -> String {
    render_to_tex_before_fixup(&format!("---\ntitle: T\n---\n\n{body}"), "latex")
}

const FIG: &str = "![Cap](img.png){#fig-a}\n";

#[test]
fn figure_reference_is_prefix_and_ref() {
    let tex = latex(&format!("See @fig-a.\n\n{FIG}"));
    assert!(tex.contains("Figure~\\ref{fig-a}"), "{tex}");
    assert!(!tex.contains("\\hyperref[fig-a]"), "{tex}");
}

#[test]
fn table_reference_is_prefix_and_ref() {
    let tex = latex("See @tbl-t.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n: Tab {#tbl-t}\n");
    assert!(tex.contains("Table~\\ref{tbl-t}"), "{tex}");
    assert!(!tex.contains("\\hyperref[tbl-t]"), "{tex}");
}

#[test]
fn equation_reference_is_prefix_and_ref() {
    let tex = latex("See @eq-e.\n\n$$x = 1$$ {#eq-e}\n");
    assert!(tex.contains("Equation~\\ref{eq-e}"), "{tex}");
    assert!(!tex.contains("\\hyperref[eq-e]"), "{tex}");
}

#[test]
fn theorem_reference_is_prefix_and_ref() {
    let tex = latex("See @thm-p.\n\n::: {#thm-p}\n## Pyth\n\nText\n:::\n");
    assert!(tex.contains("Theorem~\\ref{thm-p}"), "{tex}");
    assert!(!tex.contains("\\hyperref[thm-p]"), "{tex}");
}

#[test]
fn callout_reference_is_prefix_and_ref() {
    let tex = latex("See @nte-c.\n\n::: {#nte-c .callout-note}\n## Title\n\nBody\n:::\n");
    assert!(tex.contains("Note~\\ref{nte-c}"), "{tex}");
    assert!(!tex.contains("\\hyperref[nte-c]"), "{tex}");
}

#[test]
fn listing_reference_is_prefix_and_ref() {
    let tex = latex("See @lst-l.\n\n```{#lst-l .python lst-cap=\"Code\"}\nx = 1\n```\n");
    assert!(tex.contains("Listing~\\ref{lst-l}"), "{tex}");
    assert!(!tex.contains("\\hyperref[lst-l]"), "{tex}");
}

#[test]
fn section_reference_is_prefix_and_ref_with_and_without_numbering() {
    for yaml in ["", "number-sections: true\n"] {
        let tex = render_to_tex_before_fixup(
            &format!("---\ntitle: T\n{yaml}---\n\n# Intro {{#sec-intro}}\n\nSee @sec-intro.\n"),
            "latex",
        );
        assert!(tex.contains("Section~\\ref{sec-intro}"), "{yaml}: {tex}");
        assert!(
            !tex.contains("\\hyperref[sec-intro]{Section"),
            "{yaml}: {tex}"
        );
    }
}

#[test]
fn cite_prefix_replaces_the_label() {
    let tex = latex(&format!("See [Fig. @fig-a].\n\n{FIG}"));
    assert!(tex.contains("Fig.~\\ref{fig-a}"), "{tex}");
    assert!(!tex.contains("Figure~\\ref{fig-a}"), "{tex}");
}

#[test]
fn suppress_author_drops_the_prefix() {
    let tex = latex(&format!("See [-@fig-a].\n\n{FIG}"));
    assert!(tex.contains("\\ref{fig-a}"), "{tex}");
    assert!(!tex.contains("Figure~\\ref{fig-a}"), "{tex}");
    assert!(!tex.contains("~\\ref{fig-a}"), "{tex}");
}

#[test]
fn uppercase_reference_capitalizes_only_the_prefix() {
    let tex = latex(&format!("@Fig-a shows it.\n\n{FIG}"));
    assert!(tex.contains("Figure~\\ref{fig-a}"), "{tex}");
}

#[test]
fn custom_category_with_custom_ref_command_writes_only_the_command() {
    // `refs.lua:51-53`: a category with `custom_ref_command` writes `\<command>{label}` and no
    // prefix of its own. The command is set only for `pdf` and a prefix with a space.
    let tex = render_to_tex_before_fixup(
        "---\ntitle: T\ncrossref:\n  custom:\n    - kind: float\n      reference-prefix: Big Figure\n      key: bigfig\n      latex-env: bigfig\n---\n\nSee @bigfig-a.\n\n::: {#bigfig-a}\nContent\n\nCaption\n:::\n",
        "pdf",
    );
    assert!(tex.contains("\\ref{bigfig-a}"), "{tex}");
    assert!(!tex.contains("\\hyperref[bigfig-a]"), "{tex}");
}

#[test]
fn chapters_section_reference_uses_chapter_and_appendix_prefix() {
    let tex = render_to_tex_before_fixup(
        "---\ntitle: T\ncrossref:\n  chapters: true\n---\n\n# One {#sec-one}\n\nSee @sec-one and @sec-two.\n\n# Two {#sec-two .appendix}\n",
        "latex",
    );
    assert!(tex.contains("Chapter~\\ref{sec-one}"), "{tex}");
    assert!(!tex.contains("Section~\\ref{sec-one}"), "{tex}");
}

#[test]
fn beamer_also_gets_the_ref_form() {
    let tex = render_to_tex_before_fixup(
        &format!("---\ntitle: T\n---\n\nSee @fig-a.\n\n{FIG}"),
        "beamer",
    );
    assert!(tex.contains("Figure~\\ref{fig-a}"), "{tex}");
}

/// `refs.lua:127-130`: an unresolved reference is a bold `?@id`; q2's own warning is the only
/// one (decided 2026-12-06: the shim does not call `warn`).
#[test]
fn unresolved_reference_is_bold_question_mark_with_one_warning() {
    let (tex, diagnostics) = render_to_tex_with_diagnostics("See @fig-nope.\n", "latex", &[]);
    assert!(tex.contains("\\textbf{?@fig-nope}"), "{tex}");
    assert!(!tex.contains("\\ref{fig-nope}"), "{tex}");
    let mentioning: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.title.contains("fig-nope") || d.to_text(None).contains("fig-nope"))
        .collect();
    assert_eq!(mentioning.len(), 1, "{mentioning:#?}");
}

/// An authored internal link is a `Link`, not a `CrossrefResolvedRef`: it stays `\hyperref`.
#[test]
fn authored_internal_link_stays_hyperref() {
    let tex = latex("# Target {#sec-x}\n\nSee [the target](#sec-x).\n");
    assert!(tex.contains("\\hyperref[sec-x]{the target}"), "{tex}");
}
