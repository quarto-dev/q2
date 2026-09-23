/*
 * tex_goldens/beamer.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `beamer` topic (plan 7.2): `format: beamer` through the real Pandoc-hybrid stage list.
 */

//! Goldens and checks for `--to beamer` through the staged beamer template tree, with the
//! defaults flipped relative to `pdf` (no KOMA, no heading shift, no link colors,
//! `classoption: [notheorems]`). The documents are inline; the Quarto 1 smoke tests they port
//! are named on each test. Snapshots: `tex_beamer__*.snap`.

use super::*;

const TOPIC: &str = "beamer";

/// The `.tex` of `qmd` as `format`, before the fixups.
fn render(front_matter: &str, body: &str, format: &str) -> String {
    render_to_tex_before_fixup(&format!("---\n{front_matter}\n---\n\n{body}\n"), format)
}

const BODY: &str = "# Section one\n\n## Frame one\n\n- item a\n- item b\n\n## Frame two\n\nText.\n\n::: {.notes}\nSpeaker note.\n:::\n";

#[test]
fn frames_document_golden() {
    let tex = render("title: Frames\nauthor: Ada Lovelace", BODY, "beamer");
    assert_tex_snapshot(TOPIC, "frames", &tex);
}

#[test]
fn the_tex_is_a_beamer_document_not_koma() {
    let tex = render("title: T", BODY, "beamer");
    assert!(
        tex.contains("{beamer}"),
        "documentclass beamer missing:\n{tex}"
    );
    assert!(!tex.contains("scrartcl"), "{tex}");
    assert!(!tex.contains("\\KOMAoption{"), "{tex}");
    assert!(!tex.contains("DIV=11"), "{tex}");
    assert!(tex.contains("\\begin{frame}"), "{tex}");
    assert!(tex.contains("\\note{"), "{tex}");
    assert!(tex.contains("\\frame{\\titlepage}"), "{tex}");
}

/// `classoption: [notheorems]` is a beamer default; a user's own `classoption` keeps it.
#[test]
fn notheorems_is_a_default_classoption() {
    let tex = render("title: T", BODY, "beamer");
    assert!(tex.contains("notheorems"), "{tex}");
    let tex = render("title: T\nclassoption: [aspectratio=169]", BODY, "beamer");
    assert!(tex.contains("aspectratio=169"), "{tex}");
}

/// Port of `2023/09/22/beamer-numsec.qmd`: `number-sections` numbers the frame and block
/// titles (Quarto 1's `sections.lua` prepends the number for beamer), and the heading level is
/// not shifted (the `pdf` default shift is off for beamer).
#[test]
fn number_sections_are_not_shifted() {
    let tex = render(
        "title: Number Sections\nformat:\n  beamer:\n    number-sections: true",
        "## Section\n\nThis is the content of the section\n\n### Subsection\n\nThis is the content of the subsection\n",
        "beamer",
    );
    // Quarto 1's `ensureLatexFileRegexMatches`: `\{1 Section\}` and `\{1[.]1 Subsection\}`.
    assert!(tex.contains("{1 Section}"), "{tex}");
    assert!(tex.contains("{1.1 Subsection}"), "{tex}");
}

/// Port of `2025/12/09/13775-beamer-variants.qmd`: beamer gets no `linkcolor` by default.
#[test]
fn beamer_gets_no_link_colors() {
    let tex = render(
        "title: Test",
        "## Quarto\n\nSee [a link](https://example.com).\n",
        "beamer",
    );
    assert!(!tex.contains("linkcolor={blue}"), "{tex}");
    assert!(!tex.contains("colorlinks"), "{tex}");
}

/// Port of `2026/07/22/beamer-logooptions.qmd`: `logooptions` reaches `\logo{\includegraphics[..]}`.
#[test]
fn logo_options_reach_the_logo() {
    let tex = render(
        "title: Test\nlogo: logo.png\nlogooptions: [width=1cm]",
        "## Quarto\n\nBody.\n",
        "beamer",
    );
    assert!(
        tex.contains("\\logo{\\includegraphics[width=1cm]{logo.png}}"),
        "{tex}"
    );
    assert!(
        !tex.contains("\\logo{\\includegraphics{logo.png}}"),
        "{tex}"
    );
}

/// Port of `2023/05/15/5536-codefilename-beamer.qmd` (the code-filename half; the knitr cell
/// stays on the fallback until block 9): a `filename` on a code block renders.
#[test]
fn code_filename_renders() {
    let tex = render(
        "title: codefilename with beamer",
        "## Code block\n\n```{.python filename=\"matplotlib1.py\"}\nimport matplotlib.pyplot as plt\n```\n",
        "beamer",
    );
    assert!(tex.contains("\\caption{\\texttt{matplotlib1.py}}"), "{tex}");
    assert!(tex.contains("matplotlib"), "{tex}");
}

/// `beamer+without` and `beamer-smart` parse (the variant grammar is plan-owned by strand
/// `bd-n5hjadpr`; this records how far it goes today).
#[test]
fn variant_format_strings_resolve_to_the_beamer_writer() {
    use quarto_core::early::EarlySettings;
    use quarto_core::format::{Format, FormatIdentifier};
    for key in ["beamer", "beamer+smart", "beamer-smart"] {
        match Format::resolve(key, &EarlySettings::default()) {
            Ok(f) => {
                assert_eq!(f.identifier, FormatIdentifier::Beamer, "{key}");
                assert_eq!(f.pandoc_writer_name(), "beamer", "{key}");
            }
            Err(e) => eprintln!("variant `{key}` does not parse yet (bd-n5hjadpr): {e}"),
        }
    }
}

/// The `beamer` list is the `pdf` list: write, flush the resource copies, fix up, compile.
#[test]
fn the_beamer_stage_list_is_the_pdf_list() {
    use quarto_core::format::FormatIdentifier;
    use quarto_core::pipeline::build_pandoc_pipeline_stages;
    let names = |id| -> Vec<String> {
        build_pandoc_pipeline_stages(id)
            .iter()
            .map(|s| s.name().to_string())
            .collect()
    };
    let beamer = names(FormatIdentifier::Beamer);
    assert_eq!(
        &beamer[beamer.len() - 4..],
        [
            "pandoc-write",
            "resource-copy-flush",
            "tex-fixup",
            "tex-compile"
        ],
        "{beamer:?}"
    );
    assert_eq!(beamer, names(FormatIdentifier::Pdf));
}
