/*
 * tex_goldens/citations.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `citations` topic (plan 3.7): citation handling for the TeX family.
 */

//! The matrix `cite-method` (`citeproc`, `natbib`, `biblatex`) by `citation-location` (default,
//! `margin`), checked in the writer's `.tex` before any fixup. Until plan 4.3 resolves the
//! `{?quarto-cite:` placeholder, natbib and biblatex margin citations still carry it.

use super::*;

const BIB: &str = "@book{knuth84,\n  author = {Donald E. Knuth},\n  title = {The {TeX}book},\n  publisher = {Addison-Wesley},\n  year = {1984}\n}\n";
const PLACEHOLDER: &str = "{?quarto-cite:knuth84}";

fn render(
    cite_method: &str,
    location: &str,
    extra: &str,
) -> (String, Vec<quarto_error_reporting::DiagnosticMessage>) {
    let qmd = format!(
        "---\ntitle: T\nbibliography: refs.bib\ncite-method: {cite_method}\ncitation-location: {location}\n{extra}---\n\nAs Knuth wrote [@knuth84].\n"
    );
    render_to_tex_with_diagnostics(&qmd, "latex", &[("refs.bib", BIB)])
}

fn has_code(diagnostics: &[quarto_error_reporting::DiagnosticMessage], code: &str) -> bool {
    diagnostics.iter().any(|d| d.code.as_deref() == Some(code))
}

#[test]
fn citeproc_resolves_the_text_and_needs_no_bibliography_tool() {
    let (tex, _) = render("citeproc", "document", "");
    assert!(tex.contains("(Knuth 1984)"), "{tex}");
    // The citeproc preamble defines `\citep` itself; only a call with an argument is natbib's.
    assert!(!tex.contains("\\citep{"), "{tex}");
    assert!(!tex.contains(PLACEHOLDER), "{tex}");
}

#[test]
fn natbib_writes_citep_and_biblatex_writes_autocite() {
    let (tex, _) = render("natbib", "document", "");
    assert!(tex.contains("\\citep{knuth84}"), "{tex}");
    let (tex, _) = render("biblatex", "document", "");
    assert!(tex.contains("\\autocite{knuth84}"), "{tex}");
}

#[test]
fn natbib_and_biblatex_margin_citations_take_the_margin_path() {
    for method in ["natbib", "biblatex"] {
        let (tex, _) = render(method, "margin", "");
        assert!(tex.contains(PLACEHOLDER), "{method}:\n{tex}");
    }
}

/// Plan 3.1 (D42 reversed): citeproc with margin citations keeps the inline citation, as Quarto 1
/// does, and writes the margin placeholder (this topic checks the writer's text before the fixup,
/// which `fixup_bibliography` covers). No diagnostic is reported.
#[test]
fn citeproc_margin_citations_keep_the_inline_citation_and_write_the_placeholder() {
    let (tex, diagnostics) = render("citeproc", "margin", "");
    assert!(tex.contains("(Knuth 1984)"), "{tex}");
    assert!(tex.contains("\\marginpar"), "{tex}");
    assert!(tex.contains(PLACEHOLDER), "{tex}");
    assert!(!has_code(&diagnostics, "Q-28-9"), "{diagnostics:?}");
}

/// The `typst` citation checks (Q-21-5 and the unknown-key check) do not run for the TeX family.
#[test]
fn unknown_keys_do_not_trigger_the_typst_checks() {
    let qmd = "---\ntitle: T\nbibliography: refs.bib\ncite-method: natbib\n---\n\nSee [@nokey].\n";
    let (tex, diagnostics) = render_to_tex_with_diagnostics(qmd, "latex", &[("refs.bib", BIB)]);
    assert!(tex.contains("\\citep{nokey}"), "{tex}");
    assert!(!has_code(&diagnostics, "Q-21-5"), "{diagnostics:?}");
}
