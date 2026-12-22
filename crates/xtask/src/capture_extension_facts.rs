//! `cargo xtask capture-extension-facts` — dev-only capture of Quarto 1 facts
//! for the format-extension journal fixtures.
//!
//! For each fixture directory under `crates/quarto-core/tests/fixtures/extensions/`
//! that has a `facts.toml`, renders its document with a real Quarto 1 `quarto`
//! (`quarto render <document> --to <to>`) in a scratch copy, reduces each
//! output with `quarto_output_extract::extension_facts` and writes the facts
//! file the manifest names, headed by a comment recording the Quarto 1
//! version, binary, commit, date and the pinned extension commit. The
//! assertion half (`check_facts` in
//! `crates/quarto-core/tests/integration/extension_facts.rs`) reduces Q2's
//! output with the same functions and compares.
//!
//! Runs only by hand: CI never runs it and needs no Quarto 1 (see `mod tests`).
//!
//! Plan: `claude-notes/plans/2026-12-21-format-extensions-epic/08.2-extension-facts-plumbing.md`.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::capture_dashboard_goldens::{copy_dir, provenance, strip_ansi};
use crate::switch_task::current_worktree_root;
use quarto_output_extract::extension_facts::{
    FACTS_MANIFEST, FactsEntry, FixtureFacts, Kind, extract_facts, typst_facts_from_pdf,
};

/// The fixture root, relative to the worktree root.
pub const FIXTURES_DIR_RELATIVE: &str = "crates/quarto-core/tests/fixtures/extensions";

pub struct Options {
    /// The Quarto 1 binary (default: `quarto` on `PATH`).
    pub quarto: String,
    /// Fixture names to capture; empty means every fixture with a `facts.toml`.
    pub fixtures: Vec<String>,
}

/// The extension Q1 writes for an output of `kind`.
fn output_extension(kind: Kind) -> &'static str {
    match kind {
        Kind::Html => "html",
        Kind::Tex => "tex",
        Kind::Typst => "pdf",
    }
}

/// Facts of the Q1 output at `path`.
fn facts_of(kind: Kind, path: &Path) -> Result<String> {
    if kind == Kind::Typst {
        return typst_facts_from_pdf(path).map_err(anyhow::Error::msg);
    }
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(extract_facts(kind, &text))
}

/// Render one output with Q1 in `staged_dir` and return its facts.
fn capture_one(
    quarto: &str,
    staged_dir: &Path,
    document: &str,
    entry: &FactsEntry,
) -> Result<String> {
    let output = Command::new(quarto)
        .current_dir(staged_dir)
        .arg("render")
        .arg(document)
        .arg("--to")
        .arg(&entry.to)
        .output()
        .with_context(|| format!("spawning `{quarto} render`"))?;
    if !output.status.success() {
        let stderr = strip_ansi(&String::from_utf8_lossy(&output.stderr));
        let first = stderr
            .lines()
            .find(|l| l.contains("ERROR") || l.contains("FATAL") || l.contains("Error"))
            .unwrap_or("(no error line)");
        bail!("exit {:?}: {}", output.status.code(), first.trim());
    }
    let produced = staged_dir
        .join(document)
        .with_extension(output_extension(entry.kind));
    Ok(entry.select(&facts_of(entry.kind, &produced)?))
}

fn header(prov: &str, extension: &str, entry: &FactsEntry) -> String {
    let mut h =
        String::from("# Facts captured from Quarto 1 by `cargo xtask capture-extension-facts`.\n");
    h.push_str(&format!("# format: {} ({:?})\n", entry.to, entry.kind));
    for l in prov.lines() {
        h.push_str(&format!("# {l}\n"));
    }
    if !extension.is_empty() {
        h.push_str(&format!("# extension: {extension}\n"));
    }
    let date = time::OffsetDateTime::now_utc()
        .format(&time::macros::format_description!("[year]-[month]-[day]"))
        .unwrap_or_else(|_| "unknown".to_string());
    h.push_str(&format!("# captured: {date}\n"));
    h
}

fn fixture_dirs(root: &Path, names: &[String]) -> Result<Vec<PathBuf>> {
    let base = root.join(FIXTURES_DIR_RELATIVE);
    if !names.is_empty() {
        return names
            .iter()
            .map(|n| {
                let d = base.join(n);
                if d.join(FACTS_MANIFEST).is_file() {
                    Ok(d)
                } else {
                    bail!("{} has no {FACTS_MANIFEST}", d.display())
                }
            })
            .collect();
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&base)
        .with_context(|| format!("reading {}", base.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join(FACTS_MANIFEST).is_file())
        .collect();
    dirs.sort();
    Ok(dirs)
}

pub fn run(options: &Options) -> Result<()> {
    let root = current_worktree_root()?;
    let prov = provenance(&options.quarto)?;
    println!("Capturing with:\n{prov}");
    let dirs = fixture_dirs(&root, &options.fixtures)?;
    if dirs.is_empty() {
        bail!("no fixture under {FIXTURES_DIR_RELATIVE} has a {FACTS_MANIFEST}");
    }
    let mut failures = Vec::new();
    let mut written = 0usize;
    for dir in &dirs {
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        let manifest = FixtureFacts::load(dir).map_err(anyhow::Error::msg)?;
        let work = tempfile::tempdir().context("creating capture work dir")?;
        copy_dir(dir, work.path())?;
        for entry in &manifest.outputs {
            print!("{name} --to {} ... ", entry.to);
            match capture_one(&options.quarto, work.path(), &manifest.document, entry) {
                Ok(facts) => {
                    let text = format!("{}{facts}", header(&prov, &manifest.extension, entry));
                    std::fs::write(entry.path(dir), text)?;
                    written += 1;
                    println!("ok");
                }
                Err(e) => {
                    println!("FAILED");
                    failures.push(format!("{name} --to {}: {e:#}", entry.to));
                }
            }
        }
    }
    println!("Wrote {written} facts file(s).");
    if !failures.is_empty() {
        eprintln!("{} capture(s) failed with Quarto 1:", failures.len());
        for f in &failures {
            eprintln!("  {f}");
        }
        bail!("{} capture failure(s)", failures.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_extensions_match_what_q1_writes() {
        assert_eq!(output_extension(Kind::Html), "html");
        assert_eq!(output_extension(Kind::Tex), "tex");
        assert_eq!(output_extension(Kind::Typst), "pdf");
    }

    #[test]
    fn header_is_all_comments_and_names_the_provenance() {
        let entry = FactsEntry {
            to: "html".into(),
            kind: Kind::Html,
            facts: "x.q1.facts".into(),
            keep: Vec::new(),
        };
        let h = header(
            "quarto --version: 99.9.9\nbinary: /x/quarto\n",
            "ext@abc123",
            &entry,
        );
        assert!(h.lines().all(|l| l.starts_with('#')), "{h}");
        assert!(h.contains("99.9.9") && h.contains("ext@abc123"), "{h}");
    }

    #[test]
    fn unknown_fixture_name_is_an_error() {
        let root = current_worktree_root().unwrap();
        assert!(fixture_dirs(&root, &["no-such-fixture".to_string()]).is_err());
    }

    #[test]
    fn capture_not_wired_into_verify_or_build_all() {
        let root = current_worktree_root().unwrap();
        for rel in [
            "crates/xtask/src/verify.rs",
            "crates/xtask/src/build_all.rs",
        ] {
            let text = std::fs::read_to_string(root.join(rel)).unwrap();
            assert!(
                !text.contains("capture_extension_facts")
                    && !text.contains("capture-extension-facts"),
                "{rel} must not invoke capture-extension-facts \u{2014} it is dev-only"
            );
        }
    }
}
