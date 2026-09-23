//! Plan 6.2: the ConTeXt recipe plan 7.3 runs, tested against a real `context`.
//!
//! Quarto 1 compiles a ConTeXt file with `context <input> --purgeall
//! --batchmode` (`output-tex.ts:198-228` at v1.11.6). `--purgeall` replicates
//! Pandoc, which runs ConTeXt in a temporary directory and so never leaves
//! ConTeXt's auxiliary files behind; the test asserts that the PDF appears
//! beside the input and that `<stem>.tuc` and `<stem>.log` do not.
//!
//! Gated by `tex_gate(&[Tool::Context])`: a missing `context` skips with a
//! notice, and fails when `QUARTO_REQUIRE_TEX=1` (set by CI, which installs
//! ConTeXt into the pinned TinyTeX tree, and by `cargo xtask verify` when it
//! finds the full toolset).

use quarto_test::{TexGate, Tool, tex_gate};

const DOC: &str = "\\starttext\nHello ConTeXt recipe\n\\stoptext\n";

#[test]
fn context_recipe_produces_pdf_and_purges_auxiliary_files() {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::Context]) else {
        return; // skipped; the gate printed why
    };
    let tmp = tempfile::tempdir().unwrap();
    let pdf = quarto_test::tex_gate::compile_context(tmp.path(), DOC, engine_dir.as_deref())
        .expect("context compiles the minimal document with Quarto 1's recipe");

    assert_eq!(pdf, tmp.path().join("doc.pdf"));
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"), "not a PDF: {}", pdf.display());
    for aux in ["doc.tuc", "doc.log"] {
        assert!(
            !tmp.path().join(aux).exists(),
            "--purgeall left {aux} behind; directory holds {:?}",
            std::fs::read_dir(tmp.path())
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect::<Vec<_>>()
        );
    }
}
