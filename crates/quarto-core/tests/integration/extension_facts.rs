/*
 * tests/integration/extension_facts.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Harness for the format-extension journal fixtures (format-extensions epic,
 * plan 8.2).
 */

//! Compare Q2's output for a fixture with facts captured once from Quarto 1.
//!
//! A fixture is a directory `tests/fixtures/extensions/<name>/` holding the
//! pinned extension files, a provenance README, the trimmed document, a
//! `facts.toml` ([`FixtureFacts`]) and the `.q1.facts` files it lists. Plans
//! 8.3 to 8.5 each add one fixture and call [`check_facts`] from their own
//! test file, behind the gate the format needs (`tex_gate_or_skip` for TeX,
//! `typst_gate_or_skip` for Typst PDFs).
//!
//! No rendered output is committed and Quarto 1 is never needed here; the
//! facts files are refreshed by hand with `cargo xtask capture-extension-facts`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use quarto_core::render_to_file::{RenderToFileOptions, render_to_file};
use quarto_output_extract::extension_facts::{
    FixtureFacts, Kind, compare_facts, extract_facts, typst_facts_from_pdf,
};
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

/// `tests/fixtures/extensions/<name>`.
pub fn fixture_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/extensions")
        .join(name)
}

fn copy_dir(src: &Path, dst: &Path) {
    for entry in walkdir::WalkDir::new(src) {
        let entry = entry.unwrap();
        let target = dst.join(entry.path().strip_prefix(src).unwrap());
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target).unwrap();
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Render every output a fixture lists, in a scratch copy of the fixture (so
/// the fixture is never written to), and compare each with its facts file.
/// All differences are reported together.
pub fn check_facts_dir(dir: &Path) -> Result<(), String> {
    check_facts_dir_for(dir, None)
}

/// [`check_facts_dir`] restricted to the outputs whose `to` is `only`, for a
/// fixture whose outputs need different gates (HTML always, a PDF only with a
/// TeX engine).
pub fn check_facts_dir_for(dir: &Path, only: Option<&str>) -> Result<(), String> {
    let manifest = FixtureFacts::load(dir)?;
    let temp = tempfile::TempDir::new().unwrap();
    copy_dir(dir, temp.path());
    let input = temp.path().join(&manifest.document);
    let mut failures = Vec::new();
    for entry in manifest
        .outputs
        .iter()
        .filter(|e| only.is_none_or(|t| e.to == t))
    {
        let expected = entry.read(dir)?;
        let options = RenderToFileOptions {
            quiet: true,
            ..Default::default()
        };
        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        let result = match render_to_file(&input, &entry.to, &options, runtime) {
            Ok(r) => r,
            Err(e) => {
                failures.push(format!("render to `{}` failed: {e:?}", entry.to));
                continue;
            }
        };
        let actual = if entry.kind == Kind::Tex {
            // A `keep-tex` PDF render leaves the `.tex` beside the PDF; read that.
            let tex = result.output_path.with_extension("tex");
            let text = std::fs::read_to_string(&tex).map_err(|e| {
                format!(
                    "{} (does the document set `keep-tex: true`?): {e}",
                    tex.display()
                )
            })?;
            extract_facts(entry.kind, &text)
        } else if result.output_path.extension().is_some_and(|e| e == "pdf") {
            typst_facts_from_pdf(&result.output_path)?
        } else {
            let text = std::fs::read_to_string(&result.output_path)
                .map_err(|e| format!("{}: {e}", result.output_path.display()))?;
            extract_facts(entry.kind, &text)
        };
        let actual = entry.select(&actual);
        if let Err(diff) = compare_facts(&expected, &actual) {
            failures.push(format!("`{}` vs {}: {diff}", entry.to, entry.facts));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// [`check_facts_dir`] for `tests/fixtures/extensions/<fixture>`; panics with
/// the diff on a mismatch.
pub fn check_facts(fixture: &str) {
    if let Err(e) = check_facts_dir(&fixture_dir(fixture)) {
        panic!("extension fixture `{fixture}`: {e}");
    }
}

/// [`check_facts`] for the single output rendered `--to <to>`.
pub fn check_facts_for(fixture: &str, to: &str) {
    if let Err(e) = check_facts_dir_for(&fixture_dir(fixture), Some(to)) {
        panic!("extension fixture `{fixture}` (--to {to}): {e}");
    }
}

fn scratch_fixture(facts: &str) -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("doc.qmd"),
        "---\ntitle: Scratch Doc\n---\n\nHello.\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("facts.toml"),
        "document = \"doc.qmd\"\n[[output]]\nto = \"html\"\nkind = \"html\"\nfacts = \"doc.q1.facts\"\n",
    )
    .unwrap();
    if !facts.is_empty() {
        std::fs::write(dir.path().join("doc.q1.facts"), facts).unwrap();
    }
    dir
}

#[test]
fn harness_passes_when_facts_match_and_names_a_changed_line() {
    // Capture the facts from Q2's own output once, to get a true baseline.
    let probe = scratch_fixture("title: x\n");
    let err = check_facts_dir(probe.path()).unwrap_err();
    assert!(err.contains("+ title: Scratch Doc"), "{err}");
    assert!(err.contains("- title: x"), "{err}");

    let exact = scratch_fixture("title: Scratch Doc\n");
    // Every other line of the page (classes, resources) is a fact too, so an
    // exact match is easiest to build from the reported extras.
    let err = check_facts_dir(exact.path()).unwrap_err();
    let facts: String = err
        .lines()
        .filter_map(|l| l.strip_prefix("+ "))
        .map(|l| format!("{l}\n"))
        .chain(std::iter::once("title: Scratch Doc\n".to_string()))
        .collect();
    let exact = scratch_fixture(&facts);
    check_facts_dir(exact.path()).unwrap();

    let altered = scratch_fixture(&facts.replace("title: Scratch Doc", "title: Other Doc"));
    let err = check_facts_dir(altered.path()).unwrap_err();
    assert!(err.contains("- title: Other Doc"), "{err}");
    assert!(err.contains("+ title: Scratch Doc"), "{err}");
}

#[test]
fn harness_missing_facts_file_names_the_recapture_command() {
    let dir = scratch_fixture("");
    let err = check_facts_dir(dir.path()).unwrap_err();
    assert!(err.contains("cargo xtask capture-extension-facts"), "{err}");
}
