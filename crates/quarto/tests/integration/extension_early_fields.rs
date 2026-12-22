/*
 * tests/integration/extension_early_fields.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 3.2 of the format-extensions epic: an extension format's early fields, through `q2`.
 */

//! An extension `pdf` format that sets `pdf-engine` no longer fails with `Q-28-3`.
//!
//! Early resolution used to read no extension layer, so it said `lualatex` while the merged
//! metadata said `xelatex`. The first test stops at the `.tex` (`output-ext: tex`), so it needs
//! no TeX engine and runs everywhere; the second builds the PDF and passes the TeX gate.

use std::path::{Path, PathBuf};
use std::process::Command;

use quarto_test::Tool;
use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn project(pdf_format_body: &str) -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    write(
        &root.join("_extensions/acme/_extension.yml"),
        &format!(
            "title: Acme\nversion: 1.0.0\ncontributes:\n  formats:\n    pdf:\n{pdf_format_body}"
        ),
    );
    write(&root.join("doc.qmd"), "---\ntitle: T\n---\n\nBody.\n");
    (tmp, root)
}

fn render(root: &Path, engine_dir: Option<&Path>) -> (bool, String) {
    let mut cmd = Command::new(Q2_BIN);
    cmd.current_dir(root)
        .args(["render", "doc.qmd", "--to", "acme-pdf"]);
    if let Some(dir) = engine_dir {
        let mut paths = vec![dir.to_path_buf()];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(paths).unwrap());
    }
    let out = cmd.output().expect("spawn q2");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn an_extension_pdf_engine_does_not_disagree_with_early_resolution() {
    let (_t, root) = project("      pdf-engine: xelatex\n      output-ext: tex\n");
    let (ok, out) = render(&root, None);
    assert!(!out.contains("Q-28-3"), "{out}");
    assert!(ok, "{out}");
    assert!(root.join("doc.tex").is_file(), "{out}");
}

#[test]
fn an_extension_pdf_engine_builds_a_pdf() {
    let Some(engine_dir) = quarto_test::tex_gate_or_skip(&[Tool::TexEngine]) else {
        return;
    };
    let (_t, root) = project("      pdf-engine: xelatex\n");
    let (ok, out) = render(&root, engine_dir.as_deref());
    assert!(!out.contains("Q-28-3"), "{out}");
    assert!(ok, "{out}");
    assert!(root.join("doc.pdf").is_file(), "{out}");
}
