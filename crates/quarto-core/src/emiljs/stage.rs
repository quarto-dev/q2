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

use super::deck::{DeckOptions, write_deck_mapped};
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

/// The sidecar kept with the intermediate: `deck-emiljs.map.json`.
pub fn sidecar_file_name(stem: &str) -> String {
    format!("{stem}-emiljs.map.json")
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

        let mut options = DeckOptions::from_meta(&doc.ast.meta);
        let document_dir = doc
            .path
            .parent()
            .map_or_else(|| ctx.project.dir.clone(), std::path::Path::to_path_buf);
        let exists_runtime = ctx.runtime.clone();
        options.themes =
            super::deck::resolve_themes(&doc.ast.meta, &document_dir, &ctx.project.dir, &|p| {
                exists_runtime.path_exists(p, None).unwrap_or(false)
            });
        // `_brand.yml`, or a `brand:` in the metadata. A brand that cannot
        // be read fails an HTML render in `compile-theme-css`; a deck has no
        // such stage, so it fails here, with the same diagnostic.
        let brand_modes = crate::lua_brand::document_brand_modes(
            &doc.ast.meta,
            Some(&doc.source_context),
            &ctx.project,
            &ctx.document,
            ctx.runtime.as_ref(),
        )
        .map_err(|e| {
            PipelineError::Structured(crate::theme_diagnostic::sass_error_to_parse_error(&e, &[]))
        })?;
        options.brand = brand_modes
            .and_then(|modes| modes.light)
            .map(|brand| super::brand::brand_overlay(&brand, &document_dir))
            .filter(|overlay| !overlay.is_empty());
        // The brand's files are not in the document, so the resource
        // collector has not seen them. Where the deck is written somewhere
        // other than beside its source, they go along.
        if let Some(overlay) = &options.brand
            && let Some(resolver) = ctx.resource_resolver.as_ref()
            && !resolver.is_vfs_root_mode()
            && let Some(brand_key) = doc.ast.meta.get("brand")
        {
            let page_dir = resolver.page_dir().to_path_buf();
            for file in overlay.local_files() {
                let src = quarto_util::normalize_lexically(&document_dir.join(file));
                let dest = quarto_util::normalize_lexically(&page_dir.join(file));
                if src != dest {
                    ctx.resource_copies.push(crate::render::ResourceCopyIntent {
                        src,
                        dest,
                        origin: brand_key.source_info.clone(),
                    });
                }
            }
        }
        // Held until the build has read them.
        let (build_themes, _compiled) = match &options.themes {
            Some(themes) => {
                let (paths, compiled) = build_themes(self.name(), themes, ctx)?;
                (Some(paths), compiled)
            }
            None => (None, Vec::new()),
        };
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
        // The document's own file is the first one its source context
        // knows. Its text is what the deck copies from where it can.
        let main_file = source_context
            .get_file(quarto_source_map::FileId(0))
            .filter(|file| std::path::Path::new(&file.path).file_name() == doc.path.file_name())
            .map(|_| 0);
        let intermediate = write_deck_mapped(&doc.ast, &options, &source_text, main_file);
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
            // And the sidecar, which says where each range of that file
            // came from in the document.
            if let Some(source) = main_file.and_then(&source_text) {
                let name = |p: &std::path::Path| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                };
                let mut sidecar = super::sidecar::Sidecar::new(
                    &name(&doc.path),
                    &source,
                    &name(&kept),
                    &intermediate.markdown,
                    intermediate.segments.clone(),
                );
                sidecar.slide_level = options.slide_level;
                let map = kept.with_file_name(sidecar_file_name(&stem));
                ctx.runtime
                    .file_write(&map, sidecar.to_json().as_bytes())
                    .map_err(|e| {
                        PipelineError::stage_error(
                            self.name(),
                            format!("Failed to write {}: {e}", map.display()),
                        )
                    })?;
            }
        }

        // `embed-resources: true` (or its older name, `self-contained`)
        // inlines the deck's local files into the HTML.
        let embed = ["embed-resources", "self-contained"]
            .iter()
            .any(|key| doc.ast.meta.get(key).and_then(|v| v.as_bool()) == Some(true));
        let html = build(
            self.name(),
            &intermediate.markdown,
            build_themes.as_deref(),
            embed.then_some(document_dir.as_path()),
            ctx,
        )?;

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

/// The `theme` option for the build. A Sass theme is compiled here and its
/// CSS written beside it under a temporary name, so that the relative
/// `url()`s in it keep resolving; the returned files are removed when
/// dropped.
#[cfg(not(target_arch = "wasm32"))]
fn build_themes(
    stage: &str,
    themes: &[super::deck::Theme],
    ctx: &StageContext,
) -> Result<(Vec<String>, Vec<tempfile::NamedTempFile>), PipelineError> {
    use std::io::Write;
    use std::path::Path;

    let mut paths = Vec::new();
    let mut compiled = Vec::new();
    for theme in themes {
        if !theme.is_scss() {
            paths.push(theme.build.clone());
            continue;
        }
        let source = Path::new(&theme.build);
        let dir = source.parent().unwrap_or(Path::new("."));
        let fail = |problem: String| {
            PipelineError::stage_error_with_diagnostics(
                stage,
                vec![
                    build_error("The deck's Sass theme did not compile", "Q-30-8", problem).build(),
                ],
            )
        };
        let scss = ctx
            .runtime
            .file_read(source)
            .map_err(|e| fail(format!("Could not read {}: {e}", source.display())))?;
        let css = quarto_system_runtime::sass_native::compile_scss(
            ctx.runtime.as_ref(),
            &String::from_utf8_lossy(&scss),
            &[dir.to_path_buf()],
            false,
        )
        .map_err(|e| fail(format!("{}: {e}", source.display())))?
        .css;
        let mut file = tempfile::Builder::new()
            .prefix(".quarto-emiljs-")
            .suffix(".css")
            .tempfile_in(dir)
            .map_err(|e| fail(format!("Could not write to {}: {e}", dir.display())))?;
        file.write_all(css.as_bytes())
            .and_then(|()| file.flush())
            .map_err(|e| fail(format!("Could not write to {}: {e}", dir.display())))?;
        paths.push(file.path().to_string_lossy().into_owned());
        compiled.push(file);
    }
    Ok((paths, compiled))
}

/// There is no build in the browser, so nothing to compile a theme for.
#[cfg(target_arch = "wasm32")]
fn build_themes(
    _stage: &str,
    themes: &[super::deck::Theme],
    _ctx: &StageContext,
) -> Result<(Vec<String>, Vec<()>), PipelineError> {
    Ok((themes.iter().map(|t| t.build.clone()).collect(), Vec::new()))
}

/// emil.js notes that a deck with a web font (`provider: google`) needs the
/// network to show it. That is what such a font means, in a deck as in any
/// other Quarto HTML output, and nothing for the author to act on.
#[cfg(not(target_arch = "wasm32"))]
fn is_expected_warning(warning: &str) -> bool {
    warning.starts_with("Self-contained:") && warning.contains("provider font")
}

#[cfg(not(target_arch = "wasm32"))]
fn build(
    stage: &str,
    markdown: &str,
    themes: Option<&[String]>,
    embed_from: Option<&std::path::Path>,
    ctx: &mut StageContext,
) -> Result<String, PipelineError> {
    use super::build::{BuildError, build_deck};

    match build_deck(markdown, themes, embed_from) {
        Ok(deck) => {
            for warning in deck.warnings.iter().filter(|w| !is_expected_warning(w)) {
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
fn build(
    stage: &str,
    _markdown: &str,
    _themes: Option<&[String]>,
    _embed_from: Option<&std::path::Path>,
    _ctx: &mut StageContext,
) -> Result<String, PipelineError> {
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
