/*
 * scoped_diagnostic_suppression_cli.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * bd-i72u0l3v (GH #1436) — end-to-end CLI tests for scope-based
 * `diagnostics:` suppression.
 */

//! End-to-end CLI tests for scope-based `diagnostics:` suppression
//! (bd-i72u0l3v, GH #1436).
//!
//! A warning is silenced when the project, the document being rendered,
//! or the file the warning's location points into turns its code off.
//! `Q-5-6` is the probe for most of these: it is appended to a
//! document's diagnostics after the document's pipeline has returned, so
//! before this change no `diagnostics:` entry could reach it.
//! Plan: claude-notes/plans/2026-12-01-issue-1436-scoped-diagnostic-suppression.md

use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

const PROJECT: &str = "project:\n  type: website\nquarto-required: \"^2\"\nwebsite:\n  title: T\n";

fn write_file(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

/// A project directory holding the given `(relative path, contents)`
/// files.
fn project(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let temp = TempDir::new().unwrap();
    let dir = temp
        .path()
        .canonicalize()
        .unwrap_or_else(|_| temp.path().to_path_buf());
    for (relative, contents) in files {
        let mut path = dir.clone();
        path.extend(relative.split('/'));
        write_file(&path, contents);
    }
    (temp, dir)
}

/// Run `q2 render` in `cwd`; returns stderr. The render must succeed.
fn render(cwd: &Path) -> String {
    let output = Command::new(Q2_BIN)
        .current_dir(cwd)
        .arg("render")
        .env("NO_COLOR", "1")
        .output()
        .expect("spawn q2 binary");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "render should succeed:\n{stderr}");
    stderr
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

const MISSING_IMAGE_DOC: &str = "---\ntitle: A\n---\n\n![x](gone.png)\n";

/// The control: without a policy the probe warning is reported.
#[test]
fn missing_resource_warns_without_a_policy() {
    let (_temp, dir) = project(&[("_quarto.yml", PROJECT), ("index.qmd", MISSING_IMAGE_DOC)]);
    let stderr = render(&dir);
    assert_eq!(count(&stderr, "[Q-5-6]"), 1, "{stderr}");
}

#[test]
fn project_policy_silences_a_warning_added_after_the_pipeline() {
    let quarto_yml = format!("{PROJECT}diagnostics:\n  Q-5-6: off\n");
    let (_temp, dir) = project(&[
        ("_quarto.yml", &quarto_yml),
        ("index.qmd", MISSING_IMAGE_DOC),
    ]);
    let stderr = render(&dir);
    assert_eq!(count(&stderr, "Q-5-6"), 0, "{stderr}");
}

#[test]
fn front_matter_silences_a_warning_added_after_the_pipeline() {
    let (_temp, dir) = project(&[
        ("_quarto.yml", PROJECT),
        (
            "index.qmd",
            "---\ntitle: A\ndiagnostics:\n  Q-5-6: off\n---\n\n![x](gone.png)\n",
        ),
        ("other.qmd", "---\ntitle: B\n---\n\n![y](also-gone.png)\n"),
    ]);
    let stderr = render(&dir);
    // Only the document that did not opt out still warns.
    assert_eq!(count(&stderr, "[Q-5-6]"), 1, "{stderr}");
    assert!(stderr.contains("also-gone.png"), "{stderr}");
    assert!(
        !stderr.contains("`gone.png`") && !stderr.contains("/gone.png"),
        "{stderr}"
    );
}

/// The issue's repro, configuration B: a listing page plus a post with a
/// missing image. Both `Q-5-6` warnings (the post's own, and the one
/// raised while building the listing) go quiet.
#[test]
fn project_policy_silences_the_issue_repro() {
    let quarto_yml =
        format!("{PROJECT}diagnostics:\n  Q-2-49: off\n  Q-5-6: off\n  Q-12-13: off\n");
    let (_temp, dir) = project(&[
        ("_quarto.yml", &quarto_yml),
        (
            "index.qmd",
            "---\ntitle: Posts\nlisting:\n  contents: \"posts/*/index.qmd\"\n  type: default\n---\n",
        ),
        (
            "posts/first/index.qmd",
            "---\ntitle: First post\ndate: 2024-01-01\n---\n\nA [bracket] here.\n\n![A missing image](missing.png)\n",
        ),
        (
            "posts/second/index.qmd",
            "---\ntitle: Second post\ndate: 2024-01-02\n---\n\n`<div>`{=html}Only content.`</div>`{=html}\n",
        ),
    ]);
    let stderr = render(&dir);
    assert!(!stderr.contains("Warning"), "{stderr}");
}

/// The location's scope: a `_metadata.yml` governs warnings located in
/// files of its directory, even when the document that includes the file
/// lives elsewhere.
#[test]
fn directory_policy_silences_a_warning_located_in_an_included_file() {
    let (_temp, dir) = project(&[
        ("_quarto.yml", PROJECT),
        (
            "index.qmd",
            "---\ntitle: A\n---\n\n{{< include sub/_part.qmd >}}\n",
        ),
        ("sub/_part.qmd", "![x](gone.png)\n"),
        ("sub/_metadata.yml", "diagnostics:\n  Q-5-6: off\n"),
    ]);
    let stderr = render(&dir);
    assert_eq!(count(&stderr, "Q-5-6"), 0, "{stderr}");
}

/// The rendering document's scope still reaches warnings located in a
/// file it includes.
#[test]
fn front_matter_silences_a_warning_located_in_an_included_file() {
    let (_temp, dir) = project(&[
        ("_quarto.yml", PROJECT),
        (
            "index.qmd",
            "---\ntitle: A\ndiagnostics:\n  Q-2-49: off\n  Q-5-6: off\n---\n\n{{< include sub/_part.qmd >}}\n",
        ),
        (
            "sub/_part.qmd",
            "An [included] bracket.\n\n![x](gone.png)\n",
        ),
    ]);
    let stderr = render(&dir);
    assert!(!stderr.contains("Warning"), "{stderr}");
}

/// A scope that does not contain the warning does not silence it.
#[test]
fn an_unrelated_directory_policy_does_not_silence() {
    let (_temp, dir) = project(&[
        ("_quarto.yml", PROJECT),
        ("index.qmd", MISSING_IMAGE_DOC),
        ("sub/other.qmd", "---\ntitle: B\n---\n\nbeta\n"),
        ("sub/_metadata.yml", "diagnostics:\n  Q-5-6: off\n"),
    ]);
    let stderr = render(&dir);
    assert_eq!(count(&stderr, "[Q-5-6]"), 1, "{stderr}");
}

/// A lone document outside any project: its front matter is the only
/// scope there is.
#[test]
fn front_matter_silences_in_a_single_file_render() {
    let (_temp, dir) = project(&[(
        "doc.qmd",
        "---\ntitle: A\ndiagnostics:\n  Q-5-6: off\n---\n\n![x](gone.png)\n",
    )]);
    let output = Command::new(Q2_BIN)
        .current_dir(&dir)
        .args(["render", "doc.qmd"])
        .env("NO_COLOR", "1")
        .output()
        .expect("spawn q2 binary");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{stderr}");
    assert_eq!(count(&stderr, "Q-5-6"), 0, "{stderr}");
}

/// Config diagnostics are printed before the render starts and never
/// reach the render summary; the project policy governs them too.
#[test]
fn project_policy_silences_a_config_diagnostic() {
    let typo = "project:\n  type: default\n  pre_render: echo hi\nquarto-required: \"^2\"\n";
    let doc = ("a.qmd", "---\ntitle: A\n---\n\nalpha\n");

    let (_temp, dir) = project(&[("_quarto.yml", typo), doc]);
    let stderr = render(&dir);
    assert_eq!(count(&stderr, "[Q-5-11]"), 1, "{stderr}");

    let silenced = format!("{typo}diagnostics:\n  Q-5-11: off\n");
    let (_temp, dir) = project(&[("_quarto.yml", &silenced), doc]);
    let stderr = render(&dir);
    assert_eq!(count(&stderr, "Q-5-11"), 0, "{stderr}");
}
