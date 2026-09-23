/*
 * tex_goldens/layout.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Canary tests for the layout of the TeX fixture corpus (plan 6.3a).
 */

//! The `layout` topic: placeholders that pin the corpus layout.
//!
//! - `placeholder.qmd` in `tests/fixtures/tex/layout/` is the placeholder
//!   input, and `tex_layout__placeholder.snap` the placeholder golden. The
//!   golden test snapshots the fixture's own source text, because no TeX
//!   writer exists yet; it proves the path, name and normalization rules of
//!   [`super::assert_tex_snapshot`]. Plan 3.2 adds the first real goldens.
//! - The manifest check walks every topic directory of the corpus.

use super::*;
use quarto_test::fixture_manifest::{check_manifest_tree, load_manifest};

#[test]
fn placeholder_golden_uses_the_layout_paths() {
    let path = fixture_path("layout", "placeholder");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("placeholder fixture {}: {e}", path.display()));
    assert_tex_snapshot("layout", "placeholder", &text);
}

#[test]
fn every_topic_directory_has_a_consistent_manifest() {
    let (topics, problems) = check_manifest_tree(&fixtures_dir());
    assert!(
        problems.is_empty(),
        "manifest problems:\n{}",
        problems.join("\n")
    );
    assert!(
        topics.iter().any(|t| t == "layout"),
        "the layout topic is missing; topics: {topics:?}"
    );
}

#[test]
fn placeholder_is_ungated_and_the_default_tier_runs_it() {
    let entries = load_manifest(&fixtures_dir().join("layout")).unwrap();
    let placeholder = entries
        .iter()
        .find(|e| e.path == "placeholder.qmd")
        .expect("placeholder.qmd is listed");
    let gates: Vec<&str> = placeholder.gates.iter().map(String::as_str).collect();
    assert_eq!(skip_reason(&gates), None);
    assert!(gates.is_empty());
}

#[test]
fn skip_reason_names_a_closed_gate() {
    // `QUARTO_NO_NETWORK=1` closes the network gate without probing. Set it
    // on a child process only: the test must not change this process's
    // environment (nextest runs each test in its own process, but a plain
    // `cargo test` shares one).
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe)
        .args([
            "--exact",
            "tex_goldens::layout::closed_network_child",
            "--nocapture",
        ])
        .env("QUARTO_NO_NETWORK", "1")
        .env("TEX_LAYOUT_CHILD", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn closed_network_child() {
    if std::env::var("TEX_LAYOUT_CHILD").is_err() {
        return; // only meaningful inside skip_reason_names_a_closed_gate
    }
    let why = skip_reason(&["network"]).expect("network gate is closed");
    assert!(why.contains("QUARTO_NO_NETWORK"), "{why}");
}
