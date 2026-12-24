//! `capture-pandoc-recordings --smoke <DIR>`: a breadth set of recordings from
//! Quarto 1's engine-free, non-HTML smoke documents (QPR plan 4b, for plan 6b).
//! It is a cache outside git, keyed by the baseline share tree; it is never
//! committed, is excluded from `corpus_id`, and no ledger row cites it
//! (decision 135). A document that q2 cannot render, or whose capture cannot be
//! rewritten, is skipped and counted.

use anyhow::{Context, Result, bail};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use crate::capture_pandoc_recordings::{FORMATS, SOURCE_DATE_EPOCH, check_pandoc, pinned_version};
use crate::switch_task::current_worktree_root;
use quarto_pandoc_recording::rewrite;

/// Whether the document runs no R, Python or Julia code.
fn is_engine_free(text: &str) -> bool {
    !text.lines().any(|l| {
        let l = l.trim_start();
        ["```{r", "```{python", "```{julia"]
            .iter()
            .any(|p| l.starts_with(p))
    })
}

/// The corpus formats the front matter names, under `format:` or
/// `_quarto.tests`. `pdf` shares `latex`'s pandoc leg.
fn formats_of(text: &str) -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    let Some(rest) = text.strip_prefix("---\n") else {
        return found;
    };
    let Some(end) = rest.find("\n---") else {
        return found;
    };
    let Ok(meta) = serde_yaml::from_str::<serde_yaml::Value>(&rest[..end]) else {
        return found;
    };
    let tests = meta.get("_quarto").and_then(|q| q.get("tests"));
    for source in [meta.get("format"), tests] {
        let names: Vec<&str> = match source {
            Some(serde_yaml::Value::String(s)) => vec![s.as_str()],
            Some(serde_yaml::Value::Mapping(m)) => {
                m.keys().filter_map(serde_yaml::Value::as_str).collect()
            }
            _ => Vec::new(),
        };
        for name in names {
            let name = if name == "pdf" { "latex" } else { name };
            if let Some(f) = FORMATS.iter().find(|f| **f == name) {
                found.insert(*f);
            }
        }
    }
    found
}

/// Documents in a project are skipped: the capture stages one directory.
fn in_project(qmd: &Path, root: &Path) -> bool {
    qmd.ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(root))
        .any(|d| d.join("_quarto.yml").exists())
}

fn copy_files(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

pub fn run(smoke: &Path, out_dir: &Path) -> Result<()> {
    if !cfg!(unix) {
        bail!("capture-pandoc-recordings is Unix-only");
    }
    let root = current_worktree_root()?;
    std::env::set_current_dir(&root)?;
    let pandoc = check_pandoc(&pinned_version(&root)?)?;
    if !Command::new("cargo")
        .args(["build", "--bin", "q2"])
        .status()?
        .success()
    {
        bail!("cargo build --bin q2 failed");
    }
    let q2 = root.join("target/debug/q2");
    let wrapper = root.join("scripts/pandoc-capture.sh");
    let smoke = std::path::absolute(smoke)?;
    let out = std::path::absolute(out_dir)?;
    if out.starts_with(&root) {
        bail!("--smoke output is a cache outside git, not under the worktree");
    }
    let scratch = tempfile::tempdir()?;
    let (mut documents, mut recorded, mut skipped) = (0, 0, 0);
    for entry in walkdir::WalkDir::new(&smoke).sort_by_file_name() {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "qmd") || in_project(path, &smoke) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let formats = formats_of(&text);
        if formats.is_empty() || !is_engine_free(&text) {
            continue;
        }
        documents += 1;
        let slug: String = path
            .strip_prefix(&smoke)?
            .with_extension("")
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        for format in formats {
            let name = format!("smoke_{slug}-{format}");
            let work = scratch.path().join("docs").join(&name);
            copy_files(path.parent().context("qmd has a parent")?, &work)?;
            let cap = scratch.path().join("cap").join(&name);
            let _ = Command::new(&q2)
                .current_dir(&work)
                .arg("render")
                .arg(path.file_name().expect("file name"))
                .args(["--to", format])
                .env("QUARTO_PANDOC", &wrapper)
                .env("PANDOC_CAPTURE_DIR", &cap)
                .env("PANDOC_CAPTURE_REAL", &pandoc)
                .env("SOURCE_DATE_EPOCH", SOURCE_DATE_EPOCH)
                .output()
                .with_context(|| format!("spawning q2 render for {name}"))?;
            let pandoc_ok = !cap.join("run-2").exists()
                && std::fs::read_to_string(cap.join("run-1/status.txt"))
                    .is_ok_and(|s| s.trim() == "0");
            if pandoc_ok
                && rewrite::rewrite_run(&cap.join("run-1"), &out, &name, Some(&pandoc)).is_ok()
            {
                recorded += 1;
            } else {
                let _ = std::fs::remove_dir_all(out.join(&name));
                skipped += 1;
            }
            let _ = std::fs::remove_dir_all(&work);
            let _ = std::fs::remove_dir_all(&cap);
        }
    }
    println!(
        "smoke set: {documents} documents, {recorded} recordings, {skipped} skipped, in {}",
        out.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_cells_are_not_engine_free() {
        assert!(is_engine_free("```python\nx\n```\n"));
        for cell in ["```{r}", "```{python}", "  ```{julia}"] {
            assert!(!is_engine_free(cell), "{cell}");
        }
    }

    #[test]
    fn formats_come_from_format_and_tests_keys() {
        let doc = "---\nformat:\n  pdf: default\n  html: default\n_quarto:\n  tests:\n    docx:\n      noErrors: true\n---\n";
        assert_eq!(
            formats_of(doc).into_iter().collect::<Vec<_>>(),
            ["docx", "latex"]
        );
        assert!(formats_of("no front matter").is_empty());
        assert_eq!(formats_of("---\nformat: typst\n---\n").len(), 1);
    }
}
