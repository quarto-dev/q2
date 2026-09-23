/*
 * tex_goldens/pdf_standard.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `pdf-standard` topic (plan 3.6): the `\DocumentMetadata` block.
 */

//! `pdf-standard` through `document-metadata.latex`. Inputs: `tests/fixtures/tex/pdf-standard/`;
//! snapshots: `tex_pdf-standard__*.snap`. The environment-variable precedence is covered by
//! unit tests of `tex_pdf_standard::raw_entries`, and end to end in the plan's record.

use super::*;

const TOPIC: &str = "pdf-standard";

#[test]
fn a_2b_golden() {
    let tex = render_fixture_to_tex_before_fixup(TOPIC, "a-2b", "latex");
    assert_tex_snapshot(TOPIC, "a-2b", &tex);
}

#[test]
fn the_document_metadata_block_precedes_the_document_class() {
    let tex = render_fixture_to_tex_before_fixup(TOPIC, "a-2b", "latex");
    let meta = tex
        .find("\\DocumentMetadata{")
        .unwrap_or_else(|| panic!("no \\DocumentMetadata:\n{tex}"));
    assert!(meta < tex.find("\\documentclass").unwrap(), "{tex}");
    for want in [
        "pdfversion=1.7,",
        "pdfstandard={a-2b,ua-2},",
        "tagging=on,",
        "lang=en,",
    ] {
        assert!(tex.contains(want), "`{want}` missing:\n{tex}");
    }
    assert!(!tex.contains("bogus"), "{tex}");
}

#[test]
fn no_standard_means_no_document_metadata() {
    let tex = render_to_tex_before_fixup("---\ntitle: T\n---\n\nBody.\n", "latex");
    assert!(!tex.contains("\\DocumentMetadata"), "{tex}");
}

/// An unsupported standard warns (uncoded) and the render still succeeds.
#[test]
fn an_unsupported_standard_warns_and_the_render_succeeds() {
    let tex =
        render_to_tex_before_fixup("---\npdf-standard: [a-2b, nope]\n---\n\nBody.\n", "latex");
    assert!(tex.contains("pdfstandard={a-2b},"), "{tex}");
}
