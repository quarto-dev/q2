/*
 * tests/integration/extension_facts_ieee.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `ieee` Typst journal template, offline (format-extensions epic, plan 8.3).
 */

//! `quarto-ext/typst-templates` `ieee` requests `@preview/charged-ieee:0.1.4`
//! and ships it under its own `typst/packages`. Q2 stages those packages
//! itself (G21), so the render works with the network closed; the PDF text is
//! compared with the lines captured from Quarto 1.

use super::extension_facts::check_facts_for;

/// Compiles with the `typst` binary: skips visibly without one, and panics
/// under `QUARTO_REQUIRE_TYPST=1`. The package cache is an empty scratch
/// directory and every proxy points at a closed port, so a download attempt
/// fails and only the extension's staged copy of `charged-ieee` can satisfy the
/// import (a machine-wide cache would otherwise hide a missing staging).
#[test]
fn ieee_typst_matches_the_quarto_1_facts_offline() {
    if !quarto_test::typst_gate_or_skip() {
        return;
    }
    let cache = tempfile::TempDir::new().unwrap();
    // SAFETY: nextest runs each test in its own process, so no other thread reads the
    // environment.
    unsafe {
        std::env::set_var("TYPST_PACKAGE_CACHE_PATH", cache.path());
        for var in [
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "ALL_PROXY",
        ] {
            std::env::set_var(var, "http://127.0.0.1:9");
        }
    }
    check_facts_for("ieee", "ieee-typst");
}
