/*
 * tex_goldens/fixup_framework.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * The `fixup-framework` topic (plan 4.1): `TexFixupStage` through the real binary's stage list.
 */

//! `TexFixupStage` end to end (plan 4.1). The slot order and the line-processor contract are
//! unit-tested in `quarto_core::tex_fixup`; these tests check the stage's wiring: it is in the
//! `latex` list after `pandoc-write`, and with every slot empty its output equals the writer's.

use quarto_core::format::FormatIdentifier;
use quarto_core::pipeline::build_pandoc_pipeline_stages;

use super::*;

fn names(id: FormatIdentifier) -> Vec<String> {
    build_pandoc_pipeline_stages(id)
        .iter()
        .map(|s| s.name().to_string())
        .collect()
}

#[test]
fn the_latex_list_ends_pandoc_write_then_tex_fixup() {
    let n = names(FormatIdentifier::Latex);
    assert_eq!(&n[n.len() - 2..], ["pandoc-write", "tex-fixup"], "{n:?}");
}

#[test]
fn no_other_pandoc_list_has_the_stage_yet() {
    // Plans 6.5a and 7.2 add it to `pdf` and `beamer`.
    for id in [FormatIdentifier::Docx, FormatIdentifier::Typst] {
        assert!(!names(id).contains(&"tex-fixup".to_string()), "{id:?}");
    }
}

/// The two helpers differ exactly by the fixup; with all slots empty that is no difference.
#[test]
fn with_all_slots_empty_the_fixup_output_equals_the_writer_output() {
    let qmd = "---\ntitle: T\n---\n\nBody with a note.[^1]\n\n[^1]: The note.\n";
    let before = render_to_tex_before_fixup(qmd, "latex");
    let after = render_to_tex_with_fixup(qmd, "latex");
    assert!(before.ends_with('\n'));
    assert_eq!(after, before);
}
