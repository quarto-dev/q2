/*
 * tex_q1_ported.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Guard for the ported Quarto 1 smoke documents (plan 4.6).
 */

//! Each document of `smoke-all/tex/q1/` is a Quarto 1 document landed as it is.
//! This test diffs it against its corpus copy in
//! `claude-notes/research/2026-11-22-q1-latex-smoke-corpus/corpus/<feature>/`,
//! so a drive-by edit to a predicate cannot hide.
//!
//! The only differences allowed without a record are an `expect-fail` line and
//! a `tests.run` block (plan 4.6, "Allowed edits"). Any other edit needs a
//! `difference = "..."` entry in `manifest.toml`. (An entry may also describe an
//! allowed edit that is a deliberate departure, such as `run: skip`.)

use std::path::{Path, PathBuf};

fn q1_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/smoke-all/tex/q1")
}

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../claude-notes/research/2026-11-22-q1-latex-smoke-corpus/corpus")
}

/// Drop the two edits that need no record: `expect-fail:` lines, and the
/// `run:` mapping under `tests:` (its indented lines, up to the next key).
fn strip_allowed(text: &str) -> String {
    let mut out = Vec::new();
    let mut in_run = false;
    for line in text.lines() {
        if line.trim_start().starts_with("expect-fail:") {
            continue;
        }
        if line == "    run:" {
            in_run = true;
            continue;
        }
        if in_run {
            if line.starts_with("      ") {
                continue;
            }
            in_run = false;
        }
        out.push(line);
    }
    out.join("\n")
}

/// `(path, feature, has_difference)` for each ported `[[fixture]]` of the
/// manifest. An entry with `split-of` is an expected-failure twin written by
/// the LaTeX test audit (plan 3.2), not a ported document: it has no corpus
/// copy and is skipped here (`check_manifest_dir` checks its `split-of`).
fn manifest_entries() -> Vec<(String, String, bool)> {
    let text = std::fs::read_to_string(q1_dir().join("manifest.toml")).unwrap();
    let value = |block: &str, key: &str| -> Option<String> {
        block.lines().find_map(|l| {
            let rest = l.strip_prefix(key)?.trim_start().strip_prefix('=')?;
            Some(rest.trim().trim_matches('"').to_string())
        })
    };
    text.split("[[fixture]]")
        .skip(1)
        .filter(|block| value(block, "split-of").is_none())
        .map(|block| {
            (
                value(block, "path").expect("fixture has a path"),
                value(block, "feature").expect("fixture has a feature"),
                value(block, "difference").is_some(),
            )
        })
        .collect()
}

#[test]
fn ported_documents_equal_their_corpus_copies() {
    let entries = manifest_entries();
    assert_eq!(
        entries.len(),
        85,
        "plan 4.6 ports 51 documents, plan 7.5 adds 11, and the LaTeX test audit plan 3.3 adds 23"
    );
    let mut problems = Vec::new();
    for (path, feature, has_difference) in entries {
        let ported = std::fs::read_to_string(q1_dir().join(&path)).unwrap();
        let original = std::fs::read_to_string(corpus_dir().join(&feature).join(&path))
            .unwrap_or_else(|e| panic!("corpus copy of {path} ({feature}): {e}"));
        let same = strip_allowed(&ported) == strip_allowed(&original);
        if !same && !has_difference {
            problems.push(format!(
                "{path} differs from its corpus copy beyond expect-fail and run; \
                 revert the edit or record a `difference` in manifest.toml"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn strip_allowed_drops_only_expect_fail_and_run() {
    let doc = "---\n_quarto:\n  tests:\n    run:\n      requires: [knitr]\n      skip: x\n    pdf:\n      expect-fail: \"plan 1.1: x\"\n      noErrors: default\n---\nbody\n";
    assert_eq!(
        strip_allowed(doc),
        "---\n_quarto:\n  tests:\n    pdf:\n      noErrors: default\n---\nbody"
    );
}
