/*
 * tests/integration/extension_facts_acm.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `acm` journal template, which contributes its formats under the singular
 * `format:` key (format-extensions epic, plan 8.5).
 */

//! `quarto-journals/acm` is the regression fixture for G4 (the singular
//! `contributes.format`), G19 (a document's own `acm-pdf:` key, set under
//! `format:`) and G20 (the extension's `csl`, and a one-file `bibliography:`
//! read as a list by `add-bibliography.lua`).
//!
//! Before G4 the extension was not found at all: `acm-html` rendered bare with
//! a Q-16-1 warning. The facts compared here are extension effects only (the
//! document class, the classes the extension's theme and CSL produce), not
//! YAML-derived text, which differs by design (Q-1-20).

use super::extension_facts::check_facts_for;

#[test]
fn acm_html_matches_the_quarto_1_facts() {
    check_facts_for("acm", "acm-html");
}

/// The PDF render compiles with a TeX engine and keeps the `.tex`; the facts
/// are read from it. Skips visibly without an engine, and panics under
/// `QUARTO_REQUIRE_TEX=1`.
#[test]
fn acm_pdf_matches_the_quarto_1_facts() {
    use quarto_test::Tool;
    let Some(engine_dir) = quarto_test::tex_gate_or_skip(&[Tool::TexEngine]) else {
        return;
    };
    if let Some(dir) = engine_dir {
        let mut paths = vec![dir];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        // SAFETY: nextest runs each test in its own process, so no other thread reads the
        // environment.
        unsafe { std::env::set_var("PATH", std::env::join_paths(paths).unwrap()) };
    }
    check_facts_for("acm", "acm-pdf");
}
