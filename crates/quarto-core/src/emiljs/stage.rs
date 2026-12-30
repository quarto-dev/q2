/*
 * emiljs/stage.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! The stage that ends an emil.js render: AST in, deck HTML out.
//!
//! It takes the place of `render-html-body` and `apply-template` (see
//! [`super::EMILJS_STAGE_EXCLUDED`]). The deck is a complete HTML document
//! from emil.js, so nothing after this stage adds to it.

use async_trait::async_trait;
use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

use super::deck::{DeckOptions, write_deck};
use crate::stage::{
    EventLevel, PipelineData, PipelineDataKind, PipelineError, PipelineStage, RenderedOutput,
    StageContext,
};
use crate::trace_event;

/// Name of the intermediate file for a document: `deck.qmd` → `deck-emiljs.md`
/// (Quarto's `-<format>.md` naming, as in Quarto 1).
pub fn intermediate_file_name(stem: &str) -> String {
    format!("{stem}-emiljs.md")
}

pub struct EmiljsRenderStage;

impl EmiljsRenderStage {
    pub fn new() -> Self {
        Self
    }
}

impl Default for EmiljsRenderStage {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait(?Send)]
impl PipelineStage for EmiljsRenderStage {
    fn name(&self) -> &str {
        "emiljs-render"
    }

    fn input_kind(&self) -> PipelineDataKind {
        PipelineDataKind::DocumentAst
    }

    fn output_kind(&self) -> PipelineDataKind {
        PipelineDataKind::RenderedOutput
    }

    async fn run(
        &self,
        input: PipelineData,
        ctx: &mut StageContext,
    ) -> Result<PipelineData, PipelineError> {
        let PipelineData::DocumentAst(doc) = input else {
            return Err(PipelineError::unexpected_input(
                self.name(),
                self.input_kind(),
                input.kind(),
            ));
        };

        let options = DeckOptions::from_meta(&doc.ast.meta);
        let source_context = &doc.source_context;
        let runtime = ctx.runtime.clone();
        let source_text = move |file_id: usize| -> Option<String> {
            let file = source_context.get_file(quarto_source_map::FileId(file_id))?;
            match &file.content {
                Some(content) => Some(content.clone()),
                None => runtime
                    .file_read(std::path::Path::new(&file.path))
                    .ok()
                    .and_then(|bytes| String::from_utf8(bytes).ok()),
            }
        };
        let intermediate = write_deck(&doc.ast, &options, &source_text);
        trace_event!(
            ctx,
            EventLevel::Debug,
            "wrote an emil.js deck of {} slides ({} bytes)",
            intermediate.slide_count,
            intermediate.markdown.len()
        );
        ctx.add_diagnostics(intermediate.diagnostics);

        let output_path = ctx.output_path();

        // `keep-emiljs: true` keeps the intermediate beside the deck. It is
        // what emil.js was given, so it is the file to look at when a deck
        // does not come out as expected.
        let keep = doc
            .ast
            .meta
            .get("keep-emiljs")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if keep {
            let stem = output_path
                .file_stem()
                .map_or_else(|| "deck".to_string(), |s| s.to_string_lossy().into_owned());
            let kept = output_path.with_file_name(intermediate_file_name(&stem));
            if let Some(parent) = kept.parent() {
                let _ = ctx.runtime.dir_create(parent, true);
            }
            ctx.runtime
                .file_write(&kept, intermediate.markdown.as_bytes())
                .map_err(|e| {
                    PipelineError::stage_error(
                        self.name(),
                        format!("Failed to write {}: {e}", kept.display()),
                    )
                })?;
        }

        let html = build(self.name(), &intermediate.markdown, ctx)?;

        Ok(PipelineData::RenderedOutput(RenderedOutput {
            input_path: doc.path,
            output_path,
            format: ctx.format.clone(),
            content: html,
            is_intermediate: false,
            tex_job: None,
            supporting_files: vec![],
            metadata: doc.ast.meta,
            source_context: doc.source_context,
        }))
    }
}

fn build_error(title: &str, code: &str, problem: String) -> DiagnosticMessageBuilder {
    DiagnosticMessageBuilder::error(title)
        .with_code(code)
        .problem(problem)
}

fn build_warning(message: &str) -> DiagnosticMessage {
    DiagnosticMessageBuilder::warning("emil.js reported a warning")
        .with_code("Q-30-7")
        .problem(message.to_string())
        .build()
}

#[cfg(not(target_arch = "wasm32"))]
fn build(stage: &str, markdown: &str, ctx: &mut StageContext) -> Result<String, PipelineError> {
    use super::build::{BuildError, build_deck};

    match build_deck(markdown) {
        Ok(deck) => {
            for warning in &deck.warnings {
                ctx.add_diagnostic(build_warning(warning));
            }
            Ok(deck.html)
        }
        Err(BuildError::Node(e)) => Err(PipelineError::stage_error_with_diagnostics(
            stage,
            vec![
                build_error(
                    "Node.js is needed to build an emil.js deck",
                    "Q-30-1",
                    e.to_string(),
                )
                .build(),
            ],
        )),
        Err(BuildError::Rejected { message, warnings }) => {
            for warning in &warnings {
                ctx.add_diagnostic(build_warning(warning));
            }
            Err(PipelineError::stage_error_with_diagnostics(
                stage,
                vec![
                    build_error("emil.js could not build the deck", "Q-30-2", message)
                        .add_hint(
                            "Render with `keep-emiljs: true` to keep the Markdown file emil.js was \
                         given, next to the output.",
                        )
                        .build(),
                ],
            ))
        }
        Err(BuildError::Failed(message)) => Err(PipelineError::stage_error_with_diagnostics(
            stage,
            vec![build_error("emil.js could not build the deck", "Q-30-2", message).build()],
        )),
    }
}

/// In the browser there is no subprocess. The deck is drawn there by
/// emil.js's own renderer from the intermediate file (plan Phase 4), not by
/// this stage.
#[cfg(target_arch = "wasm32")]
fn build(stage: &str, _markdown: &str, _ctx: &mut StageContext) -> Result<String, PipelineError> {
    Err(PipelineError::stage_error_with_diagnostics(
        stage,
        vec![
            build_error(
                "emil.js decks cannot be built here",
                "Q-30-2",
                "Building an emil.js deck needs Node.js, which is not available in the browser."
                    .to_string(),
            )
            .build(),
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intermediate_is_named_after_the_stem() {
        assert_eq!(intermediate_file_name("deck"), "deck-emiljs.md");
    }
}
