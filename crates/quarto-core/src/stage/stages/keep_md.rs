/*
 * stage/stages/keep_md.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * keep-md: write the document as it leaves the engines.
 */

//! `keep-md` (plan `claude-notes/plans/2026-11-30-keep-md.md`): when the option is true,
//! write the QMD serialization of the document that leaves
//! [`EngineExecutionStage`](crate::stage::EngineExecutionStage) to `<stem>.<baseFormat>.md`
//! beside the source, as Quarto 1 does.
//!
//! The stage sits after the engine stage because that stage returns early on several paths
//! (markdown input, policy skip, nothing to run); a seam inside it would miss them. It writes
//! through `ctx.runtime`, never `std::fs`, so the stage is the same on every target: on WASM the
//! file lands in the VFS. Every problem degrades to a warning, and the render goes on.
//!
//! The text is canonical QMD, not Quarto 1's byte-identical engine output, and q2 never deletes
//! a kept file.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};

use super::engine_execution::{is_notebook_input, serialize_ast_to_qmd};
use crate::stage::{
    EventLevel, PipelineData, PipelineDataKind, PipelineError, PipelineStage, StageContext,
};
use crate::trace_event;

/// Writes the QMD serialization of the document after the engine stage.
pub struct KeepMdStage;

impl KeepMdStage {
    pub fn new() -> Self {
        Self
    }
}

impl Default for KeepMdStage {
    fn default() -> Self {
        Self::new()
    }
}

/// `<stem>.<base_format>.md` beside `input`, or `None` when `input` already has that name
/// (Quarto 1 writes nothing then: the file would overwrite its own source).
pub(crate) fn kept_md_path(input: &Path, base_format: &str) -> Option<PathBuf> {
    let suffix = format!(".{base_format}.md");
    let file_name = input.file_name()?.to_str()?;
    if file_name.ends_with(&suffix) {
        return None;
    }
    let stem = input.file_stem()?.to_str()?;
    Some(input.with_file_name(format!("{stem}{suffix}")))
}

/// `execute.keep-md` in the merged metadata. The top-level `keep-md` form is folded into
/// `execute:` per layer by the config merge, and a runtime `-M keep-md:true` overlay arrives the
/// same way.
fn keep_md_requested(meta: &quarto_pandoc_types::ConfigValue) -> bool {
    meta.get_path(&["execute", "keep-md"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn warning(problem: String, hint: &str) -> DiagnosticMessage {
    DiagnosticMessageBuilder::warning("keep-md: no kept file written")
        .problem(problem)
        .add_hint(hint)
        .build()
}

#[async_trait(?Send)]
impl PipelineStage for KeepMdStage {
    fn name(&self) -> &str {
        "keep-md"
    }

    fn input_kind(&self) -> PipelineDataKind {
        PipelineDataKind::DocumentAst
    }

    fn output_kind(&self) -> PipelineDataKind {
        PipelineDataKind::DocumentAst
    }

    async fn run(
        &self,
        input: PipelineData,
        ctx: &mut StageContext,
    ) -> Result<PipelineData, PipelineError> {
        let PipelineData::DocumentAst(doc_ast) = input else {
            return Err(PipelineError::unexpected_input(
                self.name(),
                self.input_kind(),
                input.kind(),
            ));
        };

        if !keep_md_requested(&doc_ast.ast.meta) {
            return Ok(PipelineData::DocumentAst(doc_ast));
        }
        // A preview's server owns where it writes, as it does for `keep-tex`. A notebook is
        // replayed, not executed, so there is no engine output to keep.
        if ctx.tex_preview || is_notebook_input(&ctx.document.input) {
            return Ok(PipelineData::DocumentAst(doc_ast));
        }
        let Some(target) = kept_md_path(&ctx.document.input, ctx.format.base_format()) else {
            return Ok(PipelineData::DocumentAst(doc_ast));
        };

        // The cells passed through unexecuted, so the file would mislead someone debugging
        // engine output.
        if ctx.execution_skipped {
            ctx.add_diagnostic(warning(
                "The execution policy excluded this document, so its code cells were not run."
                    .to_string(),
                "Render with execution enabled to keep the document as the engines leave it.",
            ));
            return Ok(PipelineData::DocumentAst(doc_ast));
        }
        // The conventional name is this render's own output file (Quarto 1: GH 14669).
        if ctx.output_path() == target {
            ctx.add_diagnostic(warning(
                format!(
                    "The conventional location {} is this render's output file.",
                    target.display()
                ),
                "Choose a different output file name.",
            ));
            return Ok(PipelineData::DocumentAst(doc_ast));
        }

        let text = match serialize_ast_to_qmd(&doc_ast.ast) {
            Ok((text, _)) => text,
            Err(e) => {
                ctx.add_diagnostic(warning(
                    format!("The document could not be serialized to QMD: {e}"),
                    "The render is unaffected.",
                ));
                return Ok(PipelineData::DocumentAst(doc_ast));
            }
        };
        match ctx.runtime.file_write(&target, text.as_bytes()) {
            Ok(()) => trace_event!(ctx, EventLevel::Debug, "keep-md wrote {}", target.display()),
            Err(e) => ctx.add_diagnostic(warning(
                format!("Writing {} failed: {e}", target.display()),
                "The render is unaffected.",
            )),
        }
        Ok(PipelineData::DocumentAst(doc_ast))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::format::Format;
    use crate::presenter::recording_runtime::{Call, RecordingRuntime};
    use crate::project::{DocumentInfo, ProjectContext};
    use crate::stage::DocumentAst;
    use quarto_error_reporting::DiagnosticKind;
    use quarto_pandoc_types::{Block, CaptionBlock};

    #[test]
    fn name_uses_the_base_format() {
        let p = |input: &str, fmt: &str| kept_md_path(Path::new(input), fmt);
        assert_eq!(
            p("/p/doc.qmd", "html"),
            Some(PathBuf::from("/p/doc.html.md"))
        );
        assert_eq!(p("/p/doc.qmd", "pdf"), Some(PathBuf::from("/p/doc.pdf.md")));
        assert_eq!(
            p("/p/notes.v2.qmd", "revealjs"),
            Some(PathBuf::from("/p/notes.v2.revealjs.md"))
        );
    }

    #[test]
    fn no_name_when_the_input_already_ends_in_it() {
        assert_eq!(kept_md_path(Path::new("/p/doc.html.md"), "html"), None);
        // Another format's kept file is a different name.
        assert_eq!(
            kept_md_path(Path::new("/p/doc.pdf.md"), "html"),
            Some(PathBuf::from("/p/doc.pdf.html.md"))
        );
    }

    fn parse(content: &str, path: &str) -> DocumentAst {
        let mut source_context = quarto_source_map::SourceContext::new();
        source_context.add_file(path.to_string(), Some(content.to_string()));
        let (ast, ast_context, warnings) = pampa::readers::qmd::read(
            content.as_bytes(),
            false,
            path,
            &mut std::io::sink(),
            true,
            None,
        )
        .expect("parse");
        DocumentAst {
            path: PathBuf::from(path),
            ast,
            ast_context,
            source_context,
            warnings,
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        }
    }

    fn ctx_with(runtime: Arc<RecordingRuntime>) -> StageContext {
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            is_single_file: true,
            output_dir: PathBuf::from("/project"),
            ..Default::default()
        };
        StageContext::new(
            runtime,
            Format::html(),
            project,
            DocumentInfo::from_path("/project/doc.qmd"),
        )
        .unwrap()
    }

    // The `execute:` form: the top-level form is folded into it by the metadata merge, which
    // these tests do not run.
    const KEEP: &str = "---\nexecute:\n  keep-md: true\n---\n\nHello.\n";

    /// The WASM-safety property: the file goes through `ctx.runtime`, never `std::fs`. The
    /// recording runtime touches no files, and `/project` does not exist on disk.
    #[tokio::test]
    async fn writes_through_the_runtime_only() {
        let runtime = Arc::new(RecordingRuntime::default());
        let mut ctx = ctx_with(runtime.clone());
        let out = KeepMdStage::new()
            .run(
                PipelineData::DocumentAst(parse(KEEP, "/project/doc.qmd")),
                &mut ctx,
            )
            .await
            .expect("stage runs");
        assert!(out.into_document_ast().is_some(), "AST is handed on");
        let calls = runtime.calls.lock().unwrap();
        let wrote: Vec<&PathBuf> = calls
            .iter()
            .filter_map(|c| match c {
                Call::FileWrite(p, _) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(wrote, vec![&PathBuf::from("/project/doc.html.md")]);
        assert!(!Path::new("/project/doc.html.md").exists());
    }

    #[tokio::test]
    async fn serializer_error_warns_and_hands_the_ast_on() {
        let runtime = Arc::new(RecordingRuntime::default());
        let mut ctx = ctx_with(runtime.clone());
        let mut doc = parse(KEEP, "/project/doc.qmd");
        // The QMD writer rejects a stray caption block.
        doc.ast.blocks.push(Block::CaptionBlock(CaptionBlock {
            content: Vec::new(),
            source_info: quarto_source_map::SourceInfo::for_test(),
        }));
        let out = KeepMdStage::new()
            .run(PipelineData::DocumentAst(doc), &mut ctx)
            .await
            .expect("a serializer error must not fail the render");
        assert!(out.into_document_ast().is_some());
        assert!(runtime.calls.lock().unwrap().is_empty(), "nothing written");
        let warnings: Vec<_> = ctx
            .diagnostics
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::Warning))
            .collect();
        assert_eq!(warnings.len(), 1, "{:?}", ctx.diagnostics);
    }
}
