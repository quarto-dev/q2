/*
 * tex_engines.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.10 of the TeX output epic: tectonic, and engines without `tlmgr`.
 */

//! `pdf-engine: tectonic` (D17) and the engine-only mode for distributions without `tlmgr`
//! (D18), through the real `q2` binary.
//!
//! Tests that need a real tool pass through [`quarto_test::tex_gate`]: they skip with a visible
//! reason when it is missing, and fail when `QUARTO_REQUIRE_TEX=1`. `tectonic` is not installed on
//! every development machine; CI installs a pinned one (plan 6.1). The tests that need no tool
//! (a missing `tectonic`) run everywhere.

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

fn text_of(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The directory holding `pandoc`, found on the real `PATH`.
fn pandoc() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "pandoc.exe"
    } else {
        "pandoc"
    };
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// A `q2 render <doc> --to pdf` in `cwd` that cannot see any TeX installation of the machine:
/// `HOME` (and the Windows equivalents) is an empty directory, `TINYTEX_DIR` is unset, and `PATH`
/// is exactly `path_dirs`. Pandoc comes through `QUARTO_PANDOC`, so it needs no `PATH` entry.
fn render_isolated(
    cwd: &Path,
    home: &Path,
    path_dirs: &[PathBuf],
    pandoc: &Path,
    doc: &str,
) -> (bool, String) {
    let out = Command::new(Q2_BIN)
        .current_dir(cwd)
        .args(["render", doc, "--to", "pdf"])
        .env("PATH", std::env::join_paths(path_dirs).unwrap())
        .env("QUARTO_PANDOC", pandoc)
        .env("HOME", home)
        .env("APPDATA", home)
        .env_remove("TINYTEX_DIR")
        .output()
        .expect("spawn q2");
    (out.status.success(), text_of(&out))
}

/// A `q2 render` with the real environment, `extra_path` (when given) in front of `PATH`.
fn render(cwd: &Path, extra_path: &[PathBuf], doc: &str) -> (bool, String) {
    let mut cmd = Command::new(Q2_BIN);
    cmd.current_dir(cwd).args(["render", doc, "--to", "pdf"]);
    if !extra_path.is_empty() {
        let mut paths = extra_path.to_vec();
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(paths).unwrap());
    }
    let out = cmd.output().expect("spawn q2");
    (out.status.success(), text_of(&out))
}

fn is_pdf(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|b| b.starts_with(b"%PDF-"))
}

// ---- tectonic ----

fn tectonic() -> bool {
    quarto_test::tex_gate_or_skip(&[Tool::Tectonic]).is_some()
}

/// A callout, a citation and a crossref float (a table, so the fixture needs no image tool):
/// what Quarto's templates must survive under XeTeX.
const FIXTURE: &str = "---
title: Tectonic fixture
bibliography: refs.bib
format:
  pdf:
    pdf-engine: tectonic
---

::: {.callout-note}
## A note
A callout, with a citation [@knuth84].
:::

| a | b |
|---|---|
| 1 | 2 |

: A table {#tbl-one}

See @tbl-one.
";

const BIB: &str = "@book{knuth84,
  author = {Donald E. Knuth},
  title = {The {TeX}book},
  publisher = {Addison-Wesley},
  year = {1984}
}
";

/// D17: Quarto's templates under tectonic. Run twice: in place, then with `latex-output-dir`,
/// because the crate maps `output_dir` onto `--outdir` and the PDF must land in that directory
/// (plan 5.4b).
#[test]
fn tectonic_builds_the_fixture_in_place_and_with_an_output_dir() {
    if !tectonic() {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let dir = dunce::canonicalize(tmp.path()).unwrap();
    write(&dir.join("refs.bib"), BIB);
    write(&dir.join("doc.qmd"), FIXTURE);
    let (ok, out) = render(&dir, &[], "doc.qmd");
    assert!(ok, "{out}");
    assert!(is_pdf(&dir.join("doc.pdf")), "{out}");

    let dir2 = dir.join("second");
    write(&dir2.join("refs.bib"), BIB);
    write(
        &dir2.join("doc.qmd"),
        &FIXTURE.replace(
            "    pdf-engine: tectonic\n",
            "    pdf-engine: tectonic\n    latex-output-dir: out\n",
        ),
    );
    let (ok, out) = render(&dir2, &[], "doc.qmd");
    assert!(ok, "{out}");
    // With no `--output`, the PDF stays in `latex-output-dir` (Quarto 1's behavior;
    // `deliver` in tex_compile/output.rs), so it is `out/doc.pdf`, not beside the source.
    assert!(
        is_pdf(&dir2.join("out/doc.pdf")),
        "the requested path: {out}"
    );
    assert!(!dir2.join("doc.pdf").exists(), "{out}");
}

/// A failed tectonic compile is code 6 and names no log: tectonic writes none. The tool's own
/// stderr is the excerpt.
#[test]
fn a_failed_tectonic_compile_is_code_6_without_a_log_path() {
    if !tectonic() {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let dir = dunce::canonicalize(tmp.path()).unwrap();
    write(
        &dir.join("bad.qmd"),
        "---\ntitle: Bad\nformat:\n  pdf:\n    pdf-engine: tectonic\n---\n\n```{=latex}\n\\q2undefinedmacro\n```\n",
    );
    let (ok, out) = render(&dir, &[], "bad.qmd");
    assert!(!ok, "{out}");
    assert!(out.contains("Q-28-6"), "{out}");
    assert!(
        out.contains("Undefined control sequence"),
        "stderr excerpt: {out}"
    );
    // Tectonic's own stderr says "Transcript written on bad.log." (it keeps no such file), so the
    // name can appear as the tool's words. What q2 must not add is its generic "See `<log>`
    // for more information" line, which points at a log that does not exist.
    assert!(
        !out.contains("for more information"),
        "no invented log path: {out}"
    );
    assert!(!dir.join("bad.log").exists());
}

/// Code 4 without tectonic: `PATH` is empty and no TinyTeX is visible. Needs no tool but pandoc.
#[test]
fn a_missing_tectonic_is_code_4_naming_the_places_searched() {
    let Some(pandoc) = pandoc() else {
        quarto_test::skip_tex("pandoc", "pandoc is not on PATH");
        return;
    };
    let tmp = TempDir::new().unwrap();
    let dir = dunce::canonicalize(tmp.path()).unwrap();
    write(
        &dir.join("doc.qmd"),
        "---\ntitle: T\nformat:\n  pdf:\n    pdf-engine: tectonic\n---\n\nHi.\n",
    );
    let (ok, out) = render_isolated(&dir, &dir, &[], &pandoc, "doc.qmd");
    assert!(!ok, "{out}");
    assert!(out.contains("Q-28-4"), "{out}");
    for place in ["PATH", "latex-tinytex", "TINYTEX_DIR"] {
        assert!(out.contains(place), "names {place}: {out}");
    }
}

// ---- engines without tlmgr ----

/// Fills `shim` with every program of `source` except `tlmgr`: the engines, and nothing that
/// could install a package. Unix links them; elsewhere they are copied (a Windows TeX Live
/// program finds its DLLs beside it, so a link would not resolve them).
#[cfg(unix)]
fn link_program(from: &Path, to: &Path) {
    std::os::unix::fs::symlink(from, to).unwrap();
}

#[cfg(not(unix))]
fn link_program(from: &Path, to: &Path) {
    std::fs::copy(from, to).unwrap();
}

fn engine_only_bin(source: &Path, shim: &Path) {
    std::fs::create_dir_all(shim).unwrap();
    for entry in std::fs::read_dir(source).unwrap().flatten() {
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_lowercase();
        if lower == "tlmgr" || lower.starts_with("tlmgr.") || !entry.path().is_file() {
            continue;
        }
        link_program(&entry.path(), &shim.join(&name));
    }
}

/// The directory that holds the engines: the gate's `engine_dir`, else the `PATH` entry with
/// `pdflatex`.
fn engine_source() -> Option<PathBuf> {
    match quarto_test::tex_gate_or_skip(&[Tool::TexEngine])? {
        Some(d) => Some(d),
        None => {
            let name = if cfg!(windows) {
                "pdflatex.exe"
            } else {
                "pdflatex"
            };
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .find(|d| d.join(name).is_file())
        }
    }
}

struct EngineOnly {
    _tmp: TempDir,
    dir: PathBuf,
    shim: PathBuf,
    pandoc: PathBuf,
}

fn engine_only() -> Option<EngineOnly> {
    if cfg!(windows) {
        // A Windows TeX tree finds its `texmf.cnf` and formats from the executable's own
        // location, so copies of the engines in a directory without `tlmgr` cannot run.
        quarto_test::skip_allowed(
            "engine-without-tlmgr",
            "a Windows TeX tree cannot be reached through copies that omit tlmgr",
        );
        return None;
    }
    let source = engine_source()?;
    let Some(pandoc) = pandoc() else {
        quarto_test::skip_tex("pandoc", "pandoc is not on PATH");
        return None;
    };
    let tmp = TempDir::new().unwrap();
    let dir = dunce::canonicalize(tmp.path()).unwrap();
    let shim = dir.join("shim-bin");
    engine_only_bin(&source, &shim);
    assert!(!shim.join("tlmgr").exists(), "the shim has no tlmgr");
    Some(EngineOnly {
        _tmp: tmp,
        dir,
        shim,
        pandoc,
    })
}

fn qmd(header_extra: &str, body: &str) -> String {
    format!(
        "---\ntitle: T\nformat:\n  pdf:\n    pdf-engine: pdflatex\n{header_extra}---\n\n{body}\n"
    )
}

/// D18: with the engines on `PATH` and no `tlmgr`, a document that needs no missing package
/// builds, with installation left at its default and with `latex-auto-install: true` (which is
/// skipped without an error because there is nothing to install with).
#[test]
fn without_tlmgr_a_document_that_needs_no_missing_package_builds() {
    let Some(env) = engine_only() else { return };
    for (name, extra) in [
        ("default", ""),
        ("explicit", "    latex-auto-install: true\n"),
    ] {
        write(
            &env.dir.join(format!("{name}.qmd")),
            &qmd(extra, "Plain text."),
        );
        let (ok, out) = render_isolated(
            &env.dir,
            &env.dir,
            std::slice::from_ref(&env.shim),
            &env.pandoc,
            &format!("{name}.qmd"),
        );
        assert!(ok, "{name}: {out}");
        assert!(
            is_pdf(&env.dir.join(format!("{name}.pdf"))),
            "{name}: {out}"
        );
    }
}

/// D18: a document that needs a missing package fails with code 7, saying that no package manager
/// was found, whether `latex-auto-install` is unset or on.
#[test]
fn without_tlmgr_a_missing_package_is_code_7_naming_the_package_manager() {
    let Some(env) = engine_only() else { return };
    for (name, extra) in [("unset", ""), ("on", "    latex-auto-install: true\n")] {
        let header = format!(
            "{extra}    include-in-header:\n      - text: \\usepackage{{q2nosuchpackage}}\n"
        );
        write(&env.dir.join(format!("{name}.qmd")), &qmd(&header, "Body."));
        let (ok, out) = render_isolated(
            &env.dir,
            &env.dir,
            std::slice::from_ref(&env.shim),
            &env.pandoc,
            &format!("{name}.qmd"),
        );
        assert!(!ok, "{name}: {out}");
        assert!(out.contains("Q-28-7"), "{name}: {out}");
        assert!(
            out.contains("no package manager found for this distribution"),
            "{name}: {out}"
        );
        assert!(out.contains("q2nosuchpackage.sty"), "{name}: {out}");
    }
}
