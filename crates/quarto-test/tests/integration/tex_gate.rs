//! The trivial gated test of plan 6.1: compile a PDF with a real TeX engine.
//!
//! Skips (with a notice) when TeX is absent, unless `QUARTO_REQUIRE_TEX=1`,
//! where the gate panics. CI and `cargo xtask verify` (when it finds a
//! toolset) set the variable.

use quarto_test::{TexGate, Tool, tex_gate};

#[test]
fn gate_compiles_a_trivial_pdf() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return; // skipped; the gate printed why
    };
    let tmp = tempfile::tempdir().unwrap();
    let pdf = quarto_test::tex_gate::compile_pdf(
        tmp.path(),
        "\\documentclass{article}\\begin{document}Hello gate\\end{document}\n",
        engine_dir.as_deref(),
    )
    .expect("pdflatex compiles the trivial document");
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"), "not a PDF: {}", pdf.display());
}
