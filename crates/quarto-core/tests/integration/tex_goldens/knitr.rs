/*
 * tex_goldens/knitr.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `knitr` topic (plan 9.6): knitr and Jupyter documents rendered to PDF end to end.
 */

//! `knitr_pdf` and `jupyter_pdf` render the fixtures of `tests/fixtures/tex/knitr/` to a PDF
//! through `render_document_to_file` (the binary's own entry point) and assert on the PDF text
//! and on the kept `.tex`.
//!
//! **Gates.** Each fixture's manifest gates say what it needs (`compile` plus `r-knitr` or
//! `jupyter`). A closed gate skips the test with a printed `SKIP:` reason; `QUARTO_REQUIRE_TEX=1`
//! turns a missing TeX engine into a failure. A skipped run is not a pass. Set `R_LIBS` to a
//! scratch library (built by the corpus's `scratch-libs.R`) to pin knitr.

use std::path::PathBuf;
use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_document_to_file};
use quarto_system_runtime::NativeRuntime;
use quarto_test::fixture_manifest::load_manifest;

use super::{fixtures_dir, skip_reason};

const TOPIC: &str = "knitr";

/// A rendered fixture: the PDF, the kept `.tex` text and the temporary directory.
struct Rendered {
    _dir: tempfile::TempDir,
    pdf: PathBuf,
    tex: String,
}

/// Render the fixture `name` to PDF, or `None` (after printing `SKIP: <reason>`) when a gate
/// listed in its manifest entry is closed.
fn render(name: &str) -> Option<Rendered> {
    let file = format!("{name}.qmd");
    let manifest = load_manifest(&fixtures_dir().join(TOPIC)).expect("knitr manifest");
    let entry = manifest
        .iter()
        .find(|f| f.path == file)
        .unwrap_or_else(|| panic!("{file} is not in the knitr manifest"));
    let gates: Vec<&str> = entry.gates.iter().map(String::as_str).collect();
    if let Some(why) = skip_reason(&gates) {
        eprintln!("SKIP: {why}");
        return None;
    }
    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let input = root.join(&file);
    std::fs::copy(fixtures_dir().join(TOPIC).join(&file), &input).unwrap();
    let result = match render_document_to_file(
        &input,
        "pdf",
        &RenderToFileOptions::default(),
        None,
        Arc::new(NativeRuntime::new()),
        None,
        None,
        None,
    ) {
        Ok(r) => r,
        // The animation package (`animate`) is installed on demand; with no network or
        // `latex-auto-install` the compile reports a package-install failure. That is a missing
        // prerequisite, so the default tier skips; `QUARTO_REQUIRE_TEX=1` makes it a failure.
        Err(e)
            if e.to_string().contains("compile.package_install")
                && !quarto_test::tex_gate::require_tex_from_env() =>
        {
            eprintln!("SKIP: a LaTeX package the fixture needs is not installed: {e}");
            return None;
        }
        Err(e) => panic!("render {file}: {e}"),
    };
    let pdf = result.output_path.clone();
    assert!(pdf.extension().is_some_and(|e| e == "pdf"), "{pdf:?}");
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    let tex_path = input.with_extension("tex");
    let tex = std::fs::read_to_string(&tex_path)
        .unwrap_or_else(|e| panic!("keep-tex: {}: {e}", tex_path.display()));
    Some(Rendered {
        _dir: dir,
        pdf,
        tex,
    })
}

/// Every pattern must match the PDF's extracted text (the extractor the `quarto-test` PDF
/// assertions use; its assertion types are crate-private).
fn assert_pdf_matches(r: &Rendered, patterns: &[&str]) {
    let text = pdf_extract::extract_text(&r.pdf).expect("extract PDF text");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for p in patterns {
        let re = regex::Regex::new(p).unwrap();
        assert!(
            re.is_match(&text),
            "`{p}` not in the PDF text:\n{text}\n--- tex ---\n{}",
            r.tex
        );
    }
}

#[test]
fn knitr_pdf() {
    let Some(r) = render("knitr-pdf") else { return };
    // The PDF: the tables' text, both captions, the cross-reference numbers, the raw block.
    assert_pdf_matches(
        &r,
        &[
            "ZZCELLA",
            "ZZCELLB",
            "ZZTBLCAP",
            "ZZFIGCAP",
            "Table 1",
            "Figure 1",
            "ZZRAWLATEX",
        ],
    );
    // The `.tex`: a PDF figure, a table environment, the animation package.
    let tex = &r.tex;
    assert!(
        tex.contains("\\includegraphics") && tex.contains(".pdf}"),
        "no PDF \\includegraphics:\n{tex}"
    );
    assert!(
        tex.contains("\\begin{longtable}") || tex.contains("\\begin{tabular}"),
        "no table environment:\n{tex}"
    );
    assert!(tex.contains("\\usepackage{animate}"), "no animate:\n{tex}");
    assert!(
        tex.contains("\\animategraphics"),
        "no animation block:\n{tex}"
    );
}

/// The post-engine markdown of `knitr-pdf.qmd`, as `keep-md: true` captured it from a real knitr
/// run (2026-11-30; `q2 render knitr-pdf.qmd --to pdf` with `keep-md: true`, in a disposable
/// TinyTeX copy). The fixture keeps the body of `knitr-pdf.pdf.md` verbatim and replaces the
/// merged front matter (a dump of `quarto.language`, `rendered` and `listing-item`) with the
/// title alone, so that the `latex` target below is the only format in play. The kept file is QMD text from the AST, so blank lines reflect the QMD
/// writer, not knitr; the structure is what knitr made.
///
/// Feeding it back through the Pandoc-hybrid LaTeX leg (the PDF pipeline without the TeX compile)
/// must give the shape the real run gives: it needs only `pandoc`, so no gate applies.
#[test]
fn captured_post_engine_markdown_renders_to_the_same_tex_shape() {
    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let input = root.join("knitr-pdf.post-engine.md");
    std::fs::copy(
        fixtures_dir().join(TOPIC).join("knitr-pdf.post-engine.md"),
        &input,
    )
    .unwrap();
    let result = render_document_to_file(
        &input,
        "latex",
        &RenderToFileOptions::default(),
        None,
        Arc::new(NativeRuntime::new()),
        None,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("render the captured markdown: {e}"));
    let tex = std::fs::read_to_string(&result.output_path).unwrap();
    // The same facts `knitr_pdf` asserts on the real run's `.tex`.
    for needle in [
        "\\includegraphics",
        ".pdf}",
        "\\label{fig-line}",
        "\\label{tbl-x}",
        "ZZFIGCAP",
        "ZZTBLCAP",
        "ZZCELLA",
        "ZZRAWLATEX",
        "\\animategraphics",
    ] {
        assert!(tex.contains(needle), "`{needle}` missing from:\n{tex}");
    }
    assert!(
        tex.contains("\\begin{longtable}") || tex.contains("\\begin{tabular}"),
        "no table environment:\n{tex}"
    );
}

#[test]
fn jupyter_pdf() {
    let Some(r) = render("jupyter-pdf") else {
        return;
    };
    assert_pdf_matches(&r, &["ZZDFCELL", "colA", "ZZMPLCAP"]);
    let tex = &r.tex;
    assert!(
        tex.contains("\\includegraphics") && tex.contains(".pdf}"),
        "the Matplotlib figure is not a PDF:\n{tex}"
    );
}

#[test]
fn the_knitr_manifest_lists_both_fixtures_with_their_gates() {
    let manifest = load_manifest(&fixtures_dir().join(TOPIC)).unwrap();
    let gates = |p: &str| {
        manifest
            .iter()
            .find(|f| f.path == p)
            .unwrap_or_else(|| panic!("{p} missing"))
            .gates
            .clone()
    };
    assert_eq!(gates("knitr-pdf.qmd"), ["compile", "r-knitr"]);
    assert_eq!(gates("jupyter-pdf.qmd"), ["compile", "jupyter"]);
}
