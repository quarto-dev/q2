/*
 * tex_smoke_layout.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Layout canary for the smoke documents of the TeX corpus (plan 6.3a).
 */

//! `smoke-all/tex/<topic>/<name>.qmd` is where the TeX smoke documents live
//! (the harness in `smoke_all.rs` walks every `.qmd` under `smoke-all/`).
//!
//! The rules this test pins: every document sits in a topic directory (never
//! directly in `smoke-all/tex/`), topic names are lowercase words joined by
//! `-`, and a topic directory that holds documents needing a gate (`new/` and
//! `q1/`, plan 6.12) carries a `manifest.toml` that
//! `quarto_test::fixture_manifest` accepts. Ungated topic directories need no
//! manifest: their documents are `format: latex` renders with no TeX engine,
//! no network and no `rsvg-convert`.

use std::path::{Path, PathBuf};

use quarto_test::fixture_manifest::{
    MANIFEST_NAME, check_document_records, check_manifest_dir, is_topic_name,
};

fn tex_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/smoke-all/tex")
}

fn has_qmd(dir: &Path) -> bool {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .any(|e| e.path().extension().is_some_and(|x| x == "qmd"))
}

#[test]
fn smoke_tex_directory_follows_the_layout() {
    let root = tex_dir();
    assert!(root.is_dir(), "{} does not exist", root.display());
    let mut topics = Vec::new();
    let mut problems = Vec::new();
    for entry in std::fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if path.is_dir() {
            if !is_topic_name(&name) {
                problems.push(format!("`{name}` is not a topic name"));
            }
            // A manifest, when present, must be consistent. It is required
            // for the gated directories.
            if path.join(MANIFEST_NAME).exists() || matches!(name.as_str(), "new" | "q1") {
                problems.extend(check_manifest_dir(&path));
                problems.extend(check_document_records(&path));
            }
            if has_qmd(&path) {
                topics.push(name);
            }
        } else if path.extension().is_some_and(|e| e == "qmd") {
            problems.push(format!("{name} sits directly in smoke-all/tex/"));
        }
    }
    assert!(
        problems.is_empty(),
        "layout problems:\n{}",
        problems.join("\n")
    );
    assert!(
        topics.iter().any(|t| t == "layout"),
        "smoke-all/tex/layout/placeholder.qmd is missing; topics with documents: {topics:?}"
    );
}
