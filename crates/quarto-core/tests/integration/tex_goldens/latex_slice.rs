/*
 * tex_goldens/latex_slice.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `latex-slice` topic (plan 3.2): `format: latex` as a thin slice.
 */

//! Goldens and checks for `--to latex` through Pandoc's default template, with no extras and no
//! fixups. Inputs: `tests/fixtures/tex/latex-slice/`; snapshots: `tex_latex-slice__*.snap`.
//!
//! The marker strings the fixup stage will consume (decision D13 and plans 4.2 to 4.5) must
//! appear in the raw `.tex`. Which of them appear in this slice is recorded by
//! [`markers_present_in_the_raw_tex`]; those that need a setting a later plan adds are listed as
//! deferred.

use super::*;

const TOPIC: &str = "latex-slice";

fn smoke_tex() -> String {
    render_fixture_to_tex_before_fixup(TOPIC, "smoke", "latex")
}

#[test]
fn smoke_document_golden() {
    assert_tex_snapshot(TOPIC, "smoke", &smoke_tex());
}

#[test]
fn the_tex_is_a_standalone_latex_document() {
    let tex = smoke_tex();
    assert!(tex.contains("\\documentclass"), "{tex}");
    assert!(tex.contains("\\begin{document}"), "{tex}");
    assert!(tex.contains("\\end{document}"), "{tex}");
    assert!(tex.contains("Thin slice smoke"), "{tex}");
}

/// The Lua filters ran for `FORMAT == latex`: the vendored callout, float, cross-reference,
/// margin and annotation machinery shaped the `.tex`, and the code-annotation marker the fixup
/// stage consumes (`5CB6E08D-list-annote-N`, plan 4.5) is in the raw text.
///
/// **Marker results of this slice** (plan 3.2, recorded for block 4):
///
/// - Present: `5CB6E08D-list-annote-N`.
/// - Absent, with the reason:
///   - `%bib-loc-124C8010` and `{?quarto-cite:key}` need `cite-method` (and
///     `citation-location`) to reach Lua; here q2's citeproc resolves the citation, so
///     `citeMethod` is `citeproc` (plans 3.3 and 3.7).
///   - `%quarto-define-uuid:` is written only for a `Cite` inside a float table, which
///     citeproc has already resolved here (the same plans).
///   - `% quarto-tables-in-margin-AB1927C9` and `%quartopost-sidecaption-206BE349` need a table
///     in a wide or margin column, or a table side caption; this smoke document has none (a
///     margin-column Div with a table, a `.column-page-right` caption attribute and a
///     `.sidecaption` table caption were tried and did not produce them in this slice: plan
///     4.4 checks them against its own fixtures).
#[test]
fn markers_present_in_the_raw_tex() {
    let tex = smoke_tex();
    assert!(tex.contains("5CB6E08D-list-annote-1"), "{tex}");
    assert!(tex.contains("5CB6E08D-list-annote-2"), "{tex}");
    // Evidence the Lua layer, not Pandoc alone, shaped the output.
    for shaped in [
        "\\begin{tcolorbox}",
        "\\label{fig-one}",
        "Figure~\\ref{fig-one}",
        "\\marginnote{",
        "\\sidecaption{",
        "\\label{tbl-one}",
    ] {
        assert!(tex.contains(shaped), "`{shaped}` missing:\n{tex}");
    }
}

/// GH #1721: `FORMAT` is Pandoc's writer name, so a user filter and a Lua shortcode see `latex`
/// under `format: pdf`, as in Quarto 1, and `is_format` still answers to both names.
#[test]
fn user_lua_sees_the_latex_writer_for_pdf() {
    let filter = "function Pandoc(doc)\n  \
        local s = 'FILTER-' .. FORMAT .. '-' .. tostring(quarto.doc.is_format('latex')) \
        .. '-' .. tostring(quarto.doc.is_format('pdf'))\n  \
        doc.blocks:insert(pandoc.Para{pandoc.Str(s)})\n  return doc\nend\n";
    let shortcode = "return { probe = function() return pandoc.Str('SHORTCODE-' .. FORMAT) end }\n";
    let qmd = "---\nfilters:\n  - probe.lua\nshortcodes:\n  - short.lua\n---\n\n{{< probe >}}\n";
    let (tex, _) = render_to_tex_with_diagnostics(
        qmd,
        "pdf",
        &[("probe.lua", filter), ("short.lua", shortcode)],
    );
    assert!(tex.contains("FILTER-latex-true-true"), "{tex}");
    assert!(tex.contains("SHORTCODE-latex"), "{tex}");
}

/// GH #1714: with no `pdf-engine`, a user filter and a Lua shortcode see the engine that builds
/// the PDF, `lualatex`, as in Quarto 1; a `pdf-engine` the document sets still wins.
#[test]
fn user_lua_sees_the_engine_that_builds_the_pdf() {
    let filter = "function Pandoc(doc)\n  \
        doc.blocks:insert(pandoc.Para{pandoc.Str('FILTER-' .. quarto.doc.pdf_engine() .. '.')})\n  \
        return doc\nend\n";
    let shortcode = "return { probe = function() \
        return pandoc.Str('SHORTCODE-' .. quarto.doc.pdf_engine() .. '.') end }\n";
    for (setting, engine) in [("", "lualatex"), ("pdf-engine: xelatex\n", "xelatex")] {
        let qmd = format!(
            "---\n{setting}filters:\n  - probe.lua\nshortcodes:\n  - short.lua\n---\n\n{{{{< probe >}}}}\n"
        );
        let (tex, _) = render_to_tex_with_diagnostics(
            &qmd,
            "pdf",
            &[("probe.lua", filter), ("short.lua", shortcode)],
        );
        assert!(tex.contains(&format!("FILTER-{engine}.")), "{tex}");
        assert!(tex.contains(&format!("SHORTCODE-{engine}.")), "{tex}");
    }
}

/// An engine's header includes reach the preamble, between `\documentclass` and
/// `\begin{document}`, exactly once.
#[test]
fn engine_header_includes_reach_the_preamble() {
    use quarto_core::engine::{
        EngineRegistry, ExecuteResult, ExecutionContext, ExecutionEngine, ExecutionError,
        LanguageClaim,
    };

    struct IncludeEngine;
    impl ExecutionEngine for IncludeEngine {
        fn name(&self) -> &str {
            "include-probe"
        }
        fn is_available(&self) -> bool {
            true
        }
        fn claims_language(&self, language: &str, _first_class: Option<&str>) -> LanguageClaim {
            if language == "python" {
                LanguageClaim::Primary(1)
            } else {
                LanguageClaim::None
            }
        }
        fn execute(
            &self,
            input: &str,
            _ctx: &ExecutionContext,
        ) -> Result<ExecuteResult, ExecutionError> {
            let mut result = ExecuteResult::new(input);
            result
                .includes
                .header_includes
                .push("\\usepackage{engineprobe}".to_string());
            Ok(result)
        }
    }

    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        temp.path().join("doc.qmd"),
        "---\nengine: include-probe\n---\n\n```{python}\nx = 1\n```\n",
    )
    .unwrap();
    let mut registry = EngineRegistry::new();
    registry.register(Arc::new(IncludeEngine));
    let tex =
        render_dir_to_tex_before_fixup(temp.path(), "doc.qmd", "latex", Some(Arc::new(registry)));
    let at = tex
        .find("\\usepackage{engineprobe}")
        .unwrap_or_else(|| panic!("engine include missing:\n{tex}"));
    assert_eq!(tex.matches("\\usepackage{engineprobe}").count(), 1, "{tex}");
    let begin = tex.find("\\begin{document}").unwrap();
    assert!(at < begin, "include must sit in the preamble:\n{tex}");
}

/// An authored `include-in-header` file and a raw `header-includes` block each reach the
/// preamble once (Pandoc reads `header-includes` natively, so the target must not emit it twice).
#[test]
fn authored_header_includes_reach_the_preamble_once() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("pre.tex"), "\\usepackage{fromfile}\n").unwrap();
    std::fs::write(
        temp.path().join("doc.qmd"),
        "---\ninclude-in-header: pre.tex\nheader-includes: |\n  \\usepackage{fromheader}\n---\n\nBody.\n",
    )
    .unwrap();
    let tex = render_dir_to_tex_before_fixup(temp.path(), "doc.qmd", "latex", None);
    for pkg in ["fromfile", "fromheader"] {
        let needle = format!("\\usepackage{{{pkg}}}");
        assert_eq!(tex.matches(&needle).count(), 1, "{needle}:\n{tex}");
    }
}

// ---------------------------------------------------------------------------
// Plan 3.3: format defaults and the Lua params
// ---------------------------------------------------------------------------

/// `reference-location: margin` reaches Lua through the params blob (Pandoc rejects the value,
/// so it must not reach Pandoc), and `layout/meta.lua` injects the sidenote packages. The
/// rewrite of `\footnote` to `\sidenote` is Quarto 1's `.tex` postprocessor (plan 4.4), so the
/// raw text still has `\footnote{`.
///
/// `reference-location: block` and `section` with a footnote do not render for any Pandoc
/// format today (`FootnotesTransform` is incomplete: `bd-1kly`), so only the forwarding rule is
/// tested for them (`test_tex_does_not_forward_reference_location_margin`).
#[test]
fn margin_footnotes_load_the_sidenote_packages() {
    let tex = render_to_tex_before_fixup(
        "---\nreference-location: margin\n---\n\nText with a note.[^1]\n\n[^1]: The note.\n",
        "latex",
    );
    let begin = tex.find("\\begin{document}").unwrap();
    for package in ["sidenotes", "marginnote"] {
        let needle = format!("\\usepackage{{{package}}}");
        let at = tex
            .find(&needle)
            .unwrap_or_else(|| panic!("package `{package}` missing:\n{tex}"));
        assert!(
            at < begin,
            "package `{package}` must load in the preamble:\n{tex}"
        );
    }
    assert!(tex.contains("\\footnote{The note.}"), "{tex}");
    // Without the setting the packages are not loaded.
    let plain = render_to_tex_before_fixup("Text with a note.[^1]\n\n[^1]: The note.\n", "latex");
    assert!(!plain.contains("\\usepackage{sidenotes}"), "{plain}");
}

/// `code-annotations: none` strips the markers (`quarto-pre/code-annotation.lua` reads the
/// param); by default the marker stays for the fixup stage.
#[test]
fn code_annotations_none_leaves_no_marker() {
    let doc =
        |setting: &str| format!("---\n{setting}\n---\n\n```python\nx = 1 # <1>\n```\n1. Sets x.\n");
    let on = render_to_tex_before_fixup(&doc("title: T"), "latex");
    assert!(on.contains("5CB6E08D-list-annote-1"), "{on}");
    let off = render_to_tex_before_fixup(&doc("code-annotations: none"), "latex");
    assert!(!off.contains("5CB6E08D-list-annote"), "{off}");
}

/// Quarto 1's defaults (`format-pdf.ts`, `pandoc.ts:1259-1277`, `defaults.ts:92-98`) reach the
/// template: link colors (hidden links otherwise), and `number-depth` as `secnumdepth` (Pandoc's
/// template reads it only when `number-sections` is on, which therefore has to reach Pandoc).
#[test]
fn format_defaults_reach_the_template() {
    let tex = render_to_tex_before_fixup("---\ntitle: T\n---\n\nBody.\n", "latex");
    assert!(tex.contains("colorlinks=true"), "{tex}");
    assert!(tex.contains("linkcolor={blue}"), "{tex}");
    assert!(!tex.contains("hidelinks"), "{tex}");

    let book = render_to_tex_before_fixup("---\ndocumentclass: book\n---\n\nBody.\n", "latex");
    assert!(
        book.contains("hidelinks"),
        "a book class keeps hidden links:\n{book}"
    );

    let depth = render_to_tex_before_fixup(
        "---\nnumber-sections: true\nnumber-depth: 2\n---\n\n# H\n\nBody.\n",
        "latex",
    );
    assert!(depth.contains("\\setcounter{secnumdepth}{2}"), "{depth}");
}

/// Format defaults hold for every engine: the same defaults under an explicit `pdf-engine`.
#[test]
fn format_defaults_hold_for_an_explicit_engine() {
    let tex = render_to_tex_before_fixup("---\npdf-engine: xelatex\n---\n\nBody.\n", "latex");
    assert!(tex.contains("colorlinks=true"), "{tex}");
}

/// The caption-location keys are not Pandoc options; they reach Lua through the metadata q2
/// already serializes (`option_as_string` in `floatreftarget.lua`), so `fig-cap-location: top`
/// moves the caption above the image.
#[test]
fn caption_location_keys_reach_lua() {
    let doc = |setting: &str| format!("---\n{setting}\n---\n\n![A caption](fig.png){{#fig-one}}\n");
    let order = |tex: &str| {
        (
            tex.find("\\caption{").expect("caption"),
            tex.find("\\includegraphics").expect("image"),
        )
    };
    let bottom = render_to_tex_before_fixup(&doc("title: T"), "latex");
    let (caption, image) = order(&bottom);
    assert!(
        image < caption,
        "default: caption below the figure:\n{bottom}"
    );
    let top = render_to_tex_before_fixup(&doc("fig-cap-location: top"), "latex");
    let (caption, image) = order(&top);
    assert!(
        caption < image,
        "fig-cap-location: top puts the caption first:\n{top}"
    );
    let all = render_to_tex_before_fixup(&doc("cap-location: top"), "latex");
    let (caption, image) = order(&all);
    assert!(
        caption < image,
        "cap-location: top applies to figures:\n{all}"
    );
}
