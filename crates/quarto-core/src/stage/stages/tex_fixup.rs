/*
 * stage/stages/tex_fixup.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 4.1 of the TeX output epic: the `.tex` fixup stage.
 */

//! `TexFixupStage`: the text pass over Pandoc's LaTeX output that Quarto 1 runs as
//! `pdfLatexPostProcessor` (`format-pdf.ts:387-522`).
//!
//! It sits after [`super::PandocWriteStage`] in the `latex` stage list, reads the file Pandoc
//! wrote, runs [`crate::tex_fixup`]'s two passes over it, and writes it back. It runs for a
//! TeX-family target whose family is LaTeX, except on the Pandoc route (Pandoc builds the PDF
//! itself, so there is nothing to fix: Quarto 1 applies its processors to the PDF's `.tex`,
//! which this port does not copy). It is the one sanctioned text pass over a writer's output;
//! see the "No DOM postprocessor" note in `AGENTS.md`.
//!
//! On a processor failure the file keeps the lines processed so far (Quarto 1's debugging aid)
//! and the render ends with the processor's error.

use async_trait::async_trait;

use crate::pandoc_target::PandocTarget;
use crate::stage::{PipelineData, PipelineDataKind, PipelineError, PipelineStage, StageContext};
use crate::tex_dispatch::{TexFamily, TexRoute};
use crate::tex_fixup::{FixupFlags, fixup_tex};

pub struct TexFixupStage;

impl TexFixupStage {
    pub fn new() -> Self {
        Self
    }
}

impl Default for TexFixupStage {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether the fixup runs for this target: a LaTeX-family TeX target, unless Pandoc builds the
/// PDF.
fn runs_for(target: Option<&PandocTarget>) -> bool {
    match target {
        Some(PandocTarget::Tex(t)) => {
            t.dispatch.family == TexFamily::Latex && t.dispatch.route != TexRoute::Pandoc
        }
        _ => false,
    }
}

#[async_trait(?Send)]
impl PipelineStage for TexFixupStage {
    fn name(&self) -> &str {
        "tex-fixup"
    }

    fn input_kind(&self) -> PipelineDataKind {
        PipelineDataKind::RenderedOutput
    }

    fn output_kind(&self) -> PipelineDataKind {
        PipelineDataKind::RenderedOutput
    }

    async fn run(
        &self,
        input: PipelineData,
        ctx: &mut StageContext,
    ) -> Result<PipelineData, PipelineError> {
        let PipelineData::RenderedOutput(rendered) = input else {
            return Err(PipelineError::unexpected_input(
                self.name(),
                self.input_kind(),
                input.kind(),
            ));
        };
        if !runs_for(ctx.format.pandoc_target.as_ref()) {
            return Ok(PipelineData::RenderedOutput(rendered));
        }

        let path = &rendered.output_path;
        let text = std::fs::read_to_string(path).map_err(|e| {
            PipelineError::stage_error(
                self.name(),
                format!("failed to read {}: {e}", path.display()),
            )
        })?;
        let flags = FixupFlags::from_meta(&rendered.metadata);
        let (fixed, result) = fixup_tex(&text, &flags);
        // On failure the partial output replaces the input, as in Quarto 1.
        std::fs::write(path, fixed).map_err(|e| {
            PipelineError::stage_error(
                self.name(),
                format!("failed to write {}: {e}", path.display()),
            )
        })?;
        result.map_err(|e| PipelineError::stage_error(self.name(), e.to_string()))?;
        Ok(PipelineData::RenderedOutput(rendered))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Format;
    use crate::tex_dispatch::TexRoute;

    #[test]
    fn runs_for_latex_unless_the_route_is_pandoc() {
        for (route, want) in [
            (TexRoute::None, true),
            (TexRoute::Ours, true),
            (TexRoute::Pandoc, false),
        ] {
            let format = Format::latex_with_route(route);
            assert_eq!(runs_for(format.pandoc_target.as_ref()), want, "{route:?}");
        }
        assert!(!runs_for(None));
        let docx = Format::from_format_string("docx").unwrap();
        assert!(!runs_for(docx.pandoc_target.as_ref()));
    }
}
