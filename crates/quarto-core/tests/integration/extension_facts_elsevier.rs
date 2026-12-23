/*
 * tests/integration/extension_facts_elsevier.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `elsevier` journal template (format-extensions epic, plan 8.4).
 */

//! `quarto-journals/elsevier` exercises `format-resources`, a `common` filter
//! that calls `quarto.doc.cite_method()`, `add_format_resource` and
//! `include_file` (G17), and template partials.
//!
//! G3 (an extension's `.cls` reaching the TeX compile) is covered by plan
//! 5.1's synthetic fixture, not here: TinyTeX ships `elsarticle.cls`, so a
//! real PDF compile cannot tell whether the extension's copy was found.

use super::extension_facts::check_facts_for;

#[test]
fn elsevier_html_matches_the_quarto_1_facts() {
    check_facts_for("elsevier", "elsevier-html");
}

/// The PDF render compiles with a TeX engine and keeps the `.tex`; the facts
/// are read from it. Skips visibly without an engine, and panics under
/// `QUARTO_REQUIRE_TEX=1`.
#[test]
fn elsevier_pdf_matches_the_quarto_1_facts() {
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
    check_facts_for("elsevier", "elsevier-pdf");
}
