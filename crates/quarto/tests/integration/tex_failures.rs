/*
 * tex_failures.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.8a of the TeX output epic: failed PDF builds through the real binary.
 */

//! What a user sees when `format: pdf` fails (plan 6.8a): the code, the wording, the
//! project-relative log path, and the files a failed build leaves behind. Tests that need an
//! engine pass through [`quarto_test::tex_gate`].

use std::path::{Path, PathBuf};
use std::process::Command;

use quarto_test::Tool;
use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn engine() -> Option<Option<PathBuf>> {
    quarto_test::tex_gate_or_skip(&[Tool::TexEngine])
}

fn text_of(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn render(cwd: &Path, engine_dir: Option<&Path>, doc: &str) -> (bool, String) {
    let mut cmd = Command::new(Q2_BIN);
    cmd.current_dir(cwd).args(["render", doc, "--to", "pdf"]);
    if let Some(dir) = engine_dir {
        let mut paths = vec![dir.to_path_buf()];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(paths).unwrap());
    }
    let out = cmd.output().expect("spawn q2");
    (out.status.success(), text_of(&out))
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

const BAD_TEX: &str = "---\ntitle: Bad\nformat:\n  pdf:\n    latex-auto-install: false\n---\n\n```{=latex}\nx_1 outside math\n```\n";

/// Code 6, with the log beside the source and the `.tex` kept.
#[test]
fn a_failed_compile_is_code_6_and_leaves_the_log_and_tex_beside_the_source() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = dunce::canonicalize(tmp.path()).unwrap();
    write(&dir.join("_quarto.yml"), "project:\n  type: default\n");
    write(&dir.join("sub/bad.qmd"), BAD_TEX);
    let (ok, text) = render(&dir, engine_dir.as_deref(), "sub/bad.qmd");
    assert!(!ok, "{text}");
    assert!(text.contains("Q-28-6"), "{text}");
    assert!(text.contains("Missing $ inserted"), "{text}");
    assert!(text.contains("around an expression"), "the hint: {text}");
    let log = Path::new("sub").join("bad.log").display().to_string();
    assert!(text.contains(&log), "the project-relative log path: {text}");
    let left = names(&dir.join("sub"));
    for f in ["bad.log", "bad.tex", "bad.qmd"] {
        assert!(left.contains(&f.to_string()), "{f} kept: {left:?}");
    }
    assert!(!left.contains(&"bad.pdf".to_string()), "{left:?}");
}

/// The same failure with `latex-output-dir`: the message names the log inside it.
#[test]
fn a_failed_compile_with_an_output_dir_names_the_log_there() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = dunce::canonicalize(tmp.path()).unwrap();
    write(
        &dir.join("bad.qmd"),
        &BAD_TEX.replace("  pdf:\n", "  pdf:\n    latex-output-dir: out\n"),
    );
    let (ok, text) = render(&dir, engine_dir.as_deref(), "bad.qmd");
    assert!(!ok, "{text}");
    assert!(text.contains("Q-28-6"), "{text}");
    let log = Path::new("out").join("bad.log").display().to_string();
    assert!(text.contains(&log), "{text}");
    assert!(dir.join("out/bad.log").exists());
    assert!(dir.join("bad.tex").exists());
}

/// Code 7 (`disabled`): a missing package with installation off names the package.
#[test]
fn a_missing_package_with_installation_disabled_is_code_7() {
    let Some(engine_dir) = engine() else { return };
    let tmp = TempDir::new().unwrap();
    let dir = dunce::canonicalize(tmp.path()).unwrap();
    write(
        &dir.join("pkg.qmd"),
        "---\ntitle: P\nformat:\n  pdf:\n    latex-auto-install: false\n    include-in-header:\n      - text: \\usepackage{q2nosuchpackage}\n---\n\nBody.\n",
    );
    let (ok, text) = render(&dir, engine_dir.as_deref(), "pkg.qmd");
    assert!(!ok, "{text}");
    assert!(text.contains("Q-28-7"), "{text}");
    assert!(text.contains("automatic installation disabled"), "{text}");
    assert!(text.contains("q2nosuchpackage.sty"), "{text}");
    assert!(text.contains("latex-auto-install: true"), "{text}");
}

/// Codes 4 and 5 need no engine: with `PATH` empty and `HOME` an empty directory the compile
/// cannot find TeX. Which of the two the crate reports depends on what it finds, so accept
/// either; the point is that the failure is coded and names the installation guide.
#[test]
fn no_tex_at_all_is_code_4_or_5() {
    // Pandoc is still needed to write the `.tex`; only TeX is hidden.
    let Some(pandoc) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| {
            d.join(if cfg!(windows) {
                "pandoc.exe"
            } else {
                "pandoc"
            })
        })
        .find(|p| p.is_file())
    else {
        quarto_test::skip_tex("pandoc", "pandoc is not on PATH");
        return;
    };
    let tmp = TempDir::new().unwrap();
    let dir = dunce::canonicalize(tmp.path()).unwrap();
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nformat: pdf\n---\n\nHi.\n",
    );
    let out = Command::new(Q2_BIN)
        .current_dir(&dir)
        .args(["render", "doc.qmd", "--to", "pdf"])
        .env("PATH", "")
        .env("QUARTO_PANDOC", pandoc)
        .env("HOME", &dir)
        // Windows looks for TinyTeX under `%APPDATA%\TinyTeX`, where CI installs it.
        .env("USERPROFILE", &dir)
        .env("APPDATA", &dir)
        .env_remove("TINYTEX_DIR")
        .output()
        .expect("spawn q2");
    let text = text_of(&out);
    assert!(!out.status.success(), "{text}");
    // Each code comes with its own cause text and the way out, not the code alone.
    if text.contains("Q-28-5") {
        assert!(
            text.contains("No TeX installation was found, so the PDF cannot be built."),
            "{text}"
        );
        assert!(text.contains("Install TinyTeX"), "the hint: {text}");
    } else {
        assert!(text.contains("Q-28-4"), "{text}");
        assert!(
            text.contains("Could not find `") && text.contains("so the PDF cannot be built."),
            "{text}"
        );
        assert!(
            text.contains("Install a TeX distribution"),
            "the hint: {text}"
        );
    }
    assert!(
        text.contains("installing-tex"),
        "the guide is named: {text}"
    );
}
