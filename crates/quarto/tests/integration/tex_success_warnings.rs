/*
 * tex_success_warnings.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.8b of the TeX output epic: a PDF build that succeeds with warnings, through the real
 * `q2` binary.
 */

//! A success with warnings prints them with the hint to set `latex-clean: false` and keeps
//! nothing beside the source (D29). Every test builds a PDF, so each passes through
//! [`quarto_test::tex_gate`].

use std::path::{Path, PathBuf};
use std::process::Command;

use quarto_test::{TexGate, Tool, tex_gate};
use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

/// A document that builds, with one `Package ... Warning:` from raw LaTeX.
const DOC: &str = "---\ntitle: Warn\nformat:\n  pdf:\nEXTRA---\n\nBody.\n\n```{=latex}\n\\PackageWarningNoLine{q2probe}{WarnMarker}\n```\n";

fn render(extra: &str) -> Option<(TempDir, PathBuf, String)> {
    let TexGate::Run { engine_dir, .. } = tex_gate(&[Tool::TexEngine]) else {
        return None;
    };
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    std::fs::write(dir.join("doc.qmd"), DOC.replace("EXTRA", extra)).unwrap();
    let mut cmd = Command::new(Q2_BIN);
    cmd.current_dir(&dir)
        .args(["render", "doc.qmd", "--to", "pdf"]);
    if let Some(e) = engine_dir {
        let mut paths = vec![e];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(paths).unwrap());
    }
    let out = cmd.output().expect("spawn q2");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Some((tmp, dir, text))
}

fn entries(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != ".quarto")
        .collect();
    v.sort();
    v
}

#[test]
fn a_success_with_warnings_prints_them_with_the_hint_and_keeps_nothing() {
    let Some((_t, dir, text)) = render("") else {
        return;
    };
    assert!(text.contains("WarnMarker"), "{text}");
    assert!(text.contains("latex-clean: false"), "{text}");
    assert_eq!(entries(&dir), ["doc.pdf", "doc.qmd"], "{text}");
}

#[test]
fn latex_clean_false_keeps_the_log_and_drops_the_hint() {
    let Some((_t, dir, text)) = render("    latex-clean: false\n") else {
        return;
    };
    assert!(text.contains("WarnMarker"), "{text}");
    assert!(!text.contains("Set `latex-clean: false`"), "{text}");
    assert!(entries(&dir).contains(&"doc.log".to_string()), "{text}");
}
