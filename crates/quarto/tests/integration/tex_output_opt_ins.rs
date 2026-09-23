/*
 * tex_output_opt_ins.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.5b of the TeX output epic: `keep-tex`, `latex-clean`, `latex-output-dir` and `--debug`
 * through the real `q2` binary.
 */

//! The opt-ins that decide which build files stay and where the PDF goes (plan 6.5b), with
//! Quarto 1's meaning for each (`output-tex.ts`, `latexmk/pdf.ts` at `v1.12.3`). Every test
//! builds a PDF, so each passes through [`quarto_test::tex_gate`]: it skips with a visible reason
//! when TeX is missing and fails when `QUARTO_REQUIRE_TEX=1`.

use std::path::{Path, PathBuf};
use std::process::Command;

use quarto_test::{TexGate, Tool, tex_gate};
use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

/// A 1x1 PNG, for the relative-image fixture.
const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc, 0xcf, 0xc0, 0x50,
    0x0f, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xa9, 0x8c, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn write(path: &Path, contents: impl AsRef<[u8]>) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn canonical(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

fn q2(cwd: &Path, engine_dir: Option<&Path>, args: &[&str]) -> std::process::Output {
    let mut cmd = Command::new(Q2_BIN);
    cmd.current_dir(cwd).arg("render").args(args);
    if let Some(dir) = engine_dir {
        let mut paths = vec![dir.to_path_buf()];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(paths).unwrap());
    }
    cmd.output().expect("spawn q2")
}

fn text(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The entries (files and directories) directly inside `dir`, sorted. The `.quarto` cache
/// directory that every render creates is not a build file and is left out.
fn entries_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != ".quarto")
        .collect();
    names.sort();
    names
}

fn has(dir: &Path, name: &str) -> bool {
    dir.join(name).exists()
}

fn pdf_text(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(bytes.starts_with(b"%PDF-"), "not a PDF: {}", path.display());
    pdf_extract::extract_text(path).expect("extract the PDF text")
}

fn engine() -> Option<Option<PathBuf>> {
    match tex_gate(&[Tool::TexEngine]) {
        TexGate::Run { engine_dir, .. } => Some(engine_dir),
        TexGate::Skip { .. } => None,
    }
}

/// A one-page document whose front matter carries `extra` (lines under `format: pdf:`).
fn doc(extra: &str) -> String {
    format!("---\ntitle: Opt\nformat:\n  pdf:\n{extra}---\n\nOptInMarker.\n")
}

/// Render `doc.qmd` in a fresh directory with `extra` front matter and `args`; returns the
/// directory (kept alive by the guard), the engine directory and the output.
fn render(extra: &str, args: &[&str]) -> Option<(TempDir, PathBuf, std::process::Output)> {
    let engine_dir = engine()?;
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(&dir.join("doc.qmd"), doc(extra));
    let mut full = vec!["doc.qmd", "--to", "pdf"];
    full.extend_from_slice(args);
    let out = q2(&dir, engine_dir.as_deref(), &full);
    Some((tmp, dir, out))
}

#[test]
fn keep_tex_true_leaves_the_tex_beside_the_source() {
    let Some((_t, dir, out)) = render("    keep-tex: true\n", &[]) else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        entries_in(&dir),
        ["doc.pdf", "doc.qmd", "doc.tex"],
        "{}",
        text(&out)
    );
    let tex = std::fs::read_to_string(dir.join("doc.tex")).unwrap();
    assert!(tex.contains("OptInMarker"), "{tex}");
}

#[test]
fn the_default_leaves_only_the_pdf() {
    let Some((_t, dir, out)) = render("", &[]) else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(entries_in(&dir), ["doc.pdf", "doc.qmd"], "{}", text(&out));
}

#[test]
fn latex_clean_false_leaves_the_auxiliary_files_and_the_log() {
    let Some((_t, dir, out)) = render("    latex-clean: false\n", &[]) else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    for name in ["doc.pdf", "doc.qmd", "doc.aux", "doc.log"] {
        assert!(has(&dir, name), "{name} missing: {:?}", entries_in(&dir));
    }
    // `keep-tex` is a separate key: the `.tex` is still removed.
    assert!(!has(&dir, "doc.tex"), "{:?}", entries_in(&dir));
}

#[test]
fn debug_implies_keep_tex_and_latex_clean_false() {
    let Some((_t, dir, out)) = render("", &["--debug"]) else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    for name in ["doc.pdf", "doc.qmd", "doc.tex", "doc.aux", "doc.log"] {
        assert!(has(&dir, name), "{name} missing: {:?}", entries_in(&dir));
    }
}

#[test]
fn debug_wins_over_an_explicit_latex_clean_true() {
    let Some((_t, dir, out)) = render("    latex-clean: true\n", &["--debug"]) else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        has(&dir, "doc.tex") && has(&dir, "doc.aux"),
        "{:?}",
        entries_in(&dir)
    );
}

/// With no other output path requested the PDF stays where the engine wrote it, in
/// `latex-output-dir`, which is created; the source directory holds no PDF and no build file.
#[test]
fn latex_output_dir_holds_the_pdf_when_no_output_is_requested() {
    let Some((_t, dir, out)) = render("    latex-output-dir: build\n", &[]) else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(entries_in(&dir), ["build", "doc.qmd"], "{}", text(&out));
    assert_eq!(
        entries_in(&dir.join("build")),
        ["doc.pdf"],
        "{}",
        text(&out)
    );
    assert!(pdf_text(&dir.join("build/doc.pdf")).contains("OptInMarker"));
}

#[test]
fn latex_output_dir_with_latex_clean_false_keeps_the_auxiliary_files_there() {
    let Some((_t, dir, out)) = render("    latex-output-dir: build\n    latex-clean: false\n", &[])
    else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    for name in ["doc.pdf", "doc.aux", "doc.log"] {
        assert!(
            has(&dir.join("build"), name),
            "{:?}",
            entries_in(&dir.join("build"))
        );
    }
    assert!(
        !has(&dir, "doc.aux"),
        "the engine wrote beside the source: {:?}",
        entries_in(&dir)
    );
}

/// A requested output path receives the PDF by rename; the emptied `latex-output-dir` is then
/// removed.
#[test]
fn a_requested_output_receives_the_pdf_and_the_emptied_output_dir_is_removed() {
    let Some((_t, dir, out)) = render("    latex-output-dir: build\n", &["--output", "result.pdf"])
    else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        entries_in(&dir),
        ["doc.qmd", "result.pdf"],
        "{}",
        text(&out)
    );
    assert!(pdf_text(&dir.join("result.pdf")).contains("OptInMarker"));
}

/// The emptied directory is removed only when empty: kept auxiliary files keep it.
#[test]
fn a_non_empty_output_dir_is_kept_after_the_pdf_moves() {
    let Some((_t, dir, out)) = render(
        "    latex-output-dir: build\n    latex-clean: false\n",
        &["--output", "result.pdf"],
    ) else {
        return;
    };
    assert!(out.status.success(), "{}", text(&out));
    assert!(has(&dir, "result.pdf"));
    assert!(has(&dir.join("build"), "doc.aux"), "{:?}", entries_in(&dir));
    assert!(!has(&dir.join("build"), "doc.pdf"));
}

/// `latex-output-dir` set in a project `_quarto.yml` is project-relative (it resolves against
/// the file that declared it), not relative to each document.
#[test]
fn a_project_level_latex_output_dir_is_project_relative() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let root = canonical(tmp.path());
    write(
        &root.join("_quarto.yml"),
        "format:\n  pdf:\n    latex-output-dir: build\n",
    );
    write(
        &root.join("sub/doc.qmd"),
        "---\ntitle: P\nformat: pdf\n---\n\nProjMarker.\n",
    );
    let out = q2(
        &root,
        engine_dir.as_deref(),
        &["sub/doc.qmd", "--to", "pdf"],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        pdf_text(&root.join("build/doc.pdf")).contains("ProjMarker"),
        "{}: {:?}",
        text(&out),
        entries_in(&root)
    );
    assert!(
        !has(&root.join("sub"), "build"),
        "{:?}",
        entries_in(&root.join("sub"))
    );
}

/// A failed build keeps the log, the `.tex` and the auxiliary files its run created (Quarto 1
/// parity under `Clean::OnSuccess`), and never removes a file that existed before the build.
#[test]
fn a_failed_compile_keeps_the_log_the_tex_and_the_aux_and_spares_other_files() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: Bad\nformat: pdf\n---\n\n```{=latex}\n\\thiscommanddoesnotexist\n```\n",
    );
    write(&dir.join("notes.txt"), "user file\n");
    let out = q2(&dir, engine_dir.as_deref(), &["doc.qmd", "--to", "pdf"]);
    assert!(!out.status.success(), "{}", text(&out));
    for name in ["doc.log", "doc.tex", "notes.txt", "doc.qmd"] {
        assert!(has(&dir, name), "{name} missing: {:?}", entries_in(&dir));
    }
    assert!(!has(&dir, "doc.pdf"));
}

#[test]
fn a_failed_compile_with_latex_output_dir_keeps_the_log_there() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: Bad\nformat:\n  pdf:\n    latex-output-dir: build\n---\n\n```{=latex}\n\\thiscommanddoesnotexist\n```\n",
    );
    let out = q2(&dir, engine_dir.as_deref(), &["doc.qmd", "--to", "pdf"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(has(&dir.join("build"), "doc.log"), "{:?}", entries_in(&dir));
    assert!(has(&dir, "doc.tex"), "{:?}", entries_in(&dir));
}

/// A file that existed before the build is never removed by the cleanup.
#[test]
fn a_pre_existing_auxiliary_file_survives_a_successful_build() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = canonical(tmp.path());
    write(&dir.join("doc.qmd"), doc(""));
    write(&dir.join("doc.toc"), "% user toc\n");
    let out = q2(&dir, engine_dir.as_deref(), &["doc.qmd", "--to", "pdf"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(has(&dir, "doc.toc"), "{:?}", entries_in(&dir));
}

/// The case the in-place build exists for: a relative `\input`, a relative image, a bibliography
/// and an index, built with and without `latex-output-dir`.
fn relative_fixture(output_dir: bool) {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let root = canonical(tmp.path());
    write(&root.join("shared/part.tex"), "SharedPartMarker.\n");
    write(&root.join("sub/figs/a.png"), PNG_1X1);
    write(
        &root.join("sub/refs.bib"),
        "@book{knuth, author={Knuth, Donald}, title={The TeXbook}, year={1984}, publisher={AW}}\n",
    );
    let dir_key = if output_dir {
        "    latex-output-dir: build\n"
    } else {
        ""
    };
    write(
        &root.join("sub/doc.qmd"),
        format!(
            "---\ntitle: Rel\nbibliography: refs.bib\nformat:\n  pdf:\n{dir_key}    include-in-header:\n      text: |\n        \\usepackage{{makeidx}}\n        \\makeindex\n---\n\nCited @knuth.\n\n```{{=latex}}\n\\input{{../shared/part}}\n\\index{{zebra}}\n```\n\n![A figure](figs/a.png)\n\n```{{=latex}}\n\\printindex\n```\n"
        ),
    );
    let out = q2(
        &root,
        engine_dir.as_deref(),
        &["sub/doc.qmd", "--to", "pdf"],
    );
    assert!(out.status.success(), "{}", text(&out));
    let pdf = if output_dir {
        root.join("sub/build/doc.pdf")
    } else {
        root.join("sub/doc.pdf")
    };
    let words = pdf_text(&pdf);
    assert!(words.contains("SharedPartMarker"), "{words}");
    assert!(words.contains("zebra"), "the index was built: {words}");
    assert!(
        words.contains("Knuth"),
        "the bibliography was built: {words}"
    );
}

#[test]
fn relative_paths_resolve_in_place() {
    relative_fixture(false);
}

#[test]
fn relative_paths_resolve_with_latex_output_dir() {
    relative_fixture(true);
}
