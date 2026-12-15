/*
 * stage/stages/tex_compile/tectonic.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.10 of the TeX output epic.
 */

//! The q2 side of `pdf-engine: tectonic` (D17).
//!
//! The `tinytex` crate owns the run: one `tectonic` call, then a check that the PDF exists, with
//! `latex-output-dir` mapped onto `--outdir` (plan 5.4b, D49). Tectonic writes no `.log`, so a
//! failed run reports no log path, and the crate's `stderr` is the only evidence; the generic
//! wording in [`super::diagnostics`] uses it when a failure carries no log summary. What stays
//! here is the one message that is specific to the engine: where `tectonic` was looked for.

use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

/// The engine name the crate reports in `CompileError::EngineNotFound` for tectonic.
pub(super) const TOOL: &str = "tectonic";

/// Code 4 for a `tectonic` that cannot be found, naming every place the compile looked.
///
/// The crate looks in the `bin` directory of the located distribution (a TinyTeX under
/// `TINYTEX_DIR` or its standard directory, found unless `latex-tinytex: false` puts `PATH`
/// first), then on `PATH`. Tectonic is not part of TinyTeX, so a bare TinyTeX does not have it.
pub(super) fn not_found() -> DiagnosticMessage {
    DiagnosticMessageBuilder::error("TeX engine not found")
        .with_code("Q-28-4")
        .problem("Could not find `tectonic`, so the PDF cannot be built.")
        .add_detail(
            "Looked in the `PATH`, and in the `bin` directory of the TinyTeX under `TINYTEX_DIR` \
             or in its standard location (skipped when `latex-tinytex: false`).",
        )
        .add_hint(
            "Install tectonic (https://tectonic-typesetting.github.io) and put it on your \
             `PATH`, or choose another `pdf-engine`. See the TeX installation guide in the \
             Quarto 2 documentation (`q2 agents-info guides/formats/pdf/installing-tex.md`).",
        )
        .build()
}
