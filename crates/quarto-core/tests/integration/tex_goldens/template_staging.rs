/*
 * tex_goldens/template_staging.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `template-staging` topic (plan 3.4): Quarto's template tree staged into the request.
 */

//! Tests for the staged TeX template: Quarto's `template.tex` and partials are the active
//! template (override-by-name over Pandoc's built-ins), and `template-partials` and `template`
//! behave as in Quarto 1's `src/command/render/template.ts`.
//!
//! The marker used throughout is a user partial that prints a comment: Quarto's template calls
//! `$before-title.tex()$`, `$after-body.tex()$` and `$fonts.latex()$`, which Pandoc's stock
//! template does not (or, for `fonts.latex`, resolves to its own built-in), so a marker that
//! reaches the `.tex` proves both that the staged template is active and which file won.

use super::*;

fn render(files: &[(&str, &str)], front_matter: &str) -> Result<String, String> {
    let temp = tempfile::TempDir::new().unwrap();
    for (name, text) in files {
        let path = temp.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::fs::write(
        temp.path().join("doc.qmd"),
        format!("---\n{front_matter}---\n\nBody text.\n"),
    )
    .unwrap();
    try_render_dir_to_tex_before_fixup(temp.path(), "doc.qmd", "latex", None)
}

fn render_ok(files: &[(&str, &str)], front_matter: &str) -> String {
    render(files, front_matter).unwrap_or_else(|e| panic!("render failed: {e}"))
}

/// Quarto's `template.tex` is the active template: its `$before-title.tex()$` partial call
/// resolves to the vendored (empty) Quarto partial, so a user partial of that name shows the
/// call was made, which Pandoc's stock template never makes.
#[test]
fn quarto_template_is_the_active_template() {
    let tex = render_ok(
        &[("p/before-title.tex", "% USER-BEFORE-TITLE\n")],
        "template-partials: [p/before-title.tex]\n",
    );
    assert!(tex.contains("% USER-BEFORE-TITLE"), "{tex}");
    let marker = tex.find("% USER-BEFORE-TITLE").unwrap();
    let begin = tex.find("\\begin{document}").unwrap();
    let class = tex.find("\\documentclass").unwrap();
    assert!(class < marker && marker < begin, "{tex}");
}

/// A user partial wins over the Quarto partial of the same name, which wins over Pandoc's
/// built-in: `fonts.latex` exists in all three places, and only the user's text survives.
#[test]
fn user_partial_overrides_quarto_partial_overrides_pandoc_builtin() {
    let plain = render_ok(&[], "");
    // The Quarto (and Pandoc built-in) fonts partial emits the `iftex` block.
    assert!(plain.contains("\\usepackage{iftex}"), "{plain}");

    let tex = render_ok(
        &[("fonts.latex", "% USER-FONTS\n")],
        "template-partials: [fonts.latex]\n",
    );
    assert!(tex.contains("% USER-FONTS"), "{tex}");
    assert!(
        !tex.contains("\\usepackage{iftex}"),
        "the user's fonts partial must replace the vendored one:\n{tex}"
    );
}

/// A string value is a one-element list (`readPartials`).
#[test]
fn a_string_template_partials_value_is_one_entry() {
    let tex = render_ok(
        &[("p/before-title.tex", "% STRING-PARTIAL\n")],
        "template-partials: p/before-title.tex\n",
    );
    assert!(tex.contains("% STRING-PARTIAL"), "{tex}");
}

/// A glob entry expands to the matching files (`readPartials`, `expandGlobSync`).
#[test]
fn a_glob_entry_expands_to_the_matching_files() {
    let tex = render_ok(
        &[
            ("parts/before-title.tex", "% GLOB-BEFORE-TITLE\n"),
            ("parts/after-body.tex", "% GLOB-AFTER-BODY\n"),
            ("parts/notes.txt", "% NOT-A-PARTIAL\n"),
        ],
        "template-partials: ['parts/*.tex']\n",
    );
    assert!(tex.contains("% GLOB-BEFORE-TITLE"), "{tex}");
    assert!(tex.contains("% GLOB-AFTER-BODY"), "{tex}");
    assert!(!tex.contains("NOT-A-PARTIAL"), "{tex}");
}

/// A glob that matches nothing is not an error, only a non-glob path is.
#[test]
fn a_glob_matching_nothing_is_not_an_error() {
    let tex = render_ok(&[], "template-partials: ['nothing/*.tex']\n");
    assert!(tex.contains("\\begin{document}"), "{tex}");
}

/// A non-glob path that matches nothing is an error that names the path, with Quarto 1's text.
#[test]
fn a_missing_non_glob_partial_is_an_error() {
    let err = render(&[], "template-partials: [no/such-partial.tex]\n")
        .expect_err("a missing partial must fail the render");
    assert!(
        err.contains(
            "Template partial no/such-partial.tex was not found. Please confirm that the path to the file is correct."
        ),
        "{err}"
    );
}

/// A partial given later wins over an earlier one of the same basename (`stageTemplate` copies
/// each partial by basename in order).
#[test]
fn a_later_partial_wins_by_basename() {
    let tex = render_ok(
        &[
            ("a/before-title.tex", "% FIRST\n"),
            ("b/before-title.tex", "% SECOND\n"),
        ],
        "template-partials: [a/before-title.tex, b/before-title.tex]\n",
    );
    assert!(tex.contains("% SECOND"), "{tex}");
    assert!(!tex.contains("% FIRST"), "{tex}");
}

/// A user `template` replaces `template.tex`; Quarto's partials stay staged beside it, so the
/// custom template can still call them. `tightlist.tex` exists only in Quarto's tree (Pandoc has
/// no partial of that name), so it resolves only if the template is staged with the partials and
/// no second `--template` names the user's file alone.
#[test]
fn a_custom_template_replaces_the_quarto_template() {
    let tex = render_ok(
        &[(
            "my.tex",
            "% CUSTOM-TEMPLATE\n$tightlist.tex()$\n\\begin{document}\n$body$\n\\end{document}\n",
        )],
        "template: my.tex\n",
    );
    assert!(tex.contains("% CUSTOM-TEMPLATE"), "{tex}");
    assert!(
        !tex.contains("\\documentclass"),
        "the Quarto template must not run:\n{tex}"
    );
    assert!(tex.contains("\\providecommand{\\tightlist}"), "{tex}");
}

/// A missing custom template is an error (Typst's silent skip is not copied).
#[test]
fn a_missing_custom_template_is_an_error() {
    let err = render(&[], "template: missing-template.tex\n")
        .expect_err("a missing template must fail the render");
    assert!(err.contains("missing-template.tex"), "{err}");
}
