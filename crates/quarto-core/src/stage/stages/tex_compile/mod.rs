/*
 * stage/stages/tex_compile/mod.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.5a of the TeX output epic: the success path of `format: pdf`.
 */

//! `TexCompileStage`: compiles the `.tex` that `PandocWriteStage` wrote beside the source into
//! the requested PDF, with the `tinytex` crate.
//!
//! The build follows Quarto 1's in-place recipe (`output-tex.ts`, `latexmk/pdf.ts` at
//! `v1.12.3`): Pandoc writes `<stem>.tex` beside the source, the engine runs there with the
//! document's directory as its working directory, the PDF is renamed to the requested path and
//! the `.tex` is deleted. Because the build is in place, relative paths (`../images/x.png`,
//! `\input{../shared/x}`) resolve from the engine's working directory.
//!
//! Native-only, like [`super::TypstCompileStage`]: the crate runs real processes. The stage is
//! appended to the `pdf` stage list only (finding B1) and passes through when the render has no
//! [`TexJob`](crate::stage::TexJob), that is when the route is not Ours or `output-ext` is not
//! `pdf`. Later plans add one module each beside this one (`output.rs` 6.5b, `config_map.rs`
//! 6.6, `exec_adapter.rs` and `compile_lock.rs` 6.7, `diagnostics.rs` 6.8a and 6.8b,
//! `pandoc_route.rs` 6.9, `tectonic.rs` 6.10). `context.rs` (plan 7.3) is the single `context`
//! run of `pdf-engine: context`.

mod compile_lock;
mod config_map;
mod context;
mod diagnostics;
mod exec_adapter;
mod output;
pub(crate) mod pandoc_route;
mod policy;
mod progress;
mod tectonic;
mod warnings;

pub use compile_lock::CompileLock;
pub use exec_adapter::{QuartoExec, StopReason, begin_compile};
pub use policy::{HostTexSettings, TexPolicy};
/// Whether this machine can run a TeX engine (`pdflatex`, found through TinyTeX or `PATH`). The
/// preview server uses it to say, at startup, that a shared preview compiles guests' documents.
///
/// An invalid TeX setting (a `TINYTEX_DIR` that names no TinyTeX) is `false`, logged at `warn`
/// with the setting and the path, so the startup line says why.
pub fn tex_engine_available() -> bool {
    match pandoc_route::resolve(Engine::PdfLatex, &Config::from_env()) {
        Ok(_) => true,
        Err(CompileError::Detect(e)) => {
            tracing::warn!("TeX is not available: {e}");
            false
        }
        Err(_) => false,
    }
}

pub use progress::{ProgressObserver, TexProgress, TexProgressSink, log_progress};
/// The auxiliary-file list the crate's cleanup uses (plan 8.2: the preview watch policy reads it
/// so it cannot drift from what the build creates).
pub use tinytex::AUX_EXTENSIONS;
pub use tinytex::Event as TexEvent;

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use tinytex::{CompileError, Compiler, Config, Engine};

use crate::pandoc_target::PandocTarget;
use crate::stage::{
    PipelineData, PipelineDataKind, PipelineError, PipelineStage, RenderedOutput, StageContext,
};
use crate::tex_dispatch::{
    DEFAULT_PDF_ENGINE, TexFamily, check_engine_agreement, explicit_merged_engine,
};

pub struct TexCompileStage;

impl TexCompileStage {
    pub fn new() -> Self {
        Self
    }
}

impl Default for TexCompileStage {
    fn default() -> Self {
        Self::new()
    }
}

/// The `tinytex` engine for a `pdf-engine` name the dispatch accepted, `None` for `context`.
pub(crate) fn engine_for(name: &str) -> Option<Engine> {
    Some(match name {
        "pdflatex" => Engine::PdfLatex,
        "xelatex" => Engine::XeLatex,
        "lualatex" => Engine::LuaLatex,
        "latexmk" => Engine::Latexmk,
        "tectonic" => Engine::Tectonic,
        _ => return None,
    })
}

/// The engine name the compile uses: an explicit merged value, else the early value, else the
/// format default.
pub(crate) fn engine_name(target_early: Option<&'static str>, merged: Option<String>) -> String {
    merged
        .or_else(|| target_early.map(str::to_string))
        .unwrap_or_else(|| DEFAULT_PDF_ENGINE.to_string())
}

/// The default of `latex-auto-install` (D45): on when the distribution the crate locates under
/// `config` is writable (a file can be created in its `tlpkg`, the check `tlmgr` makes), off
/// for a read-only tree or no distribution. An invalid TeX setting counts as not writable; the
/// compile reports it.
fn install_writable(config: &Config) -> bool {
    matches!(tinytex::detect::find(config), Ok(Some(d)) if d.is_writable())
}

/// The compiler for `config`, whether it has a package manager (a distribution was found), and the
/// distribution's root, which a format-load failure reports on.
fn locate_compiler(
    config: Config,
) -> Result<(Compiler, bool, Option<PathBuf>), tinytex::detect::DetectError> {
    let dist = tinytex::detect::find(&config)?;
    let package_manager = dist.is_some();
    let tex_root = dist.as_ref().and_then(|d| d.root.clone());
    Ok((Compiler::new(dist, config), package_manager, tex_root))
}

#[async_trait(?Send)]
impl PipelineStage for TexCompileStage {
    fn name(&self) -> &str {
        "tex-compile"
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
        let Some(job) = rendered.tex_job.clone() else {
            return Ok(PipelineData::RenderedOutput(rendered));
        };

        // The early-versus-merged mismatch (`tex` code 3). Only an explicit merged value can
        // disagree: plan 3.3's injected default has generated provenance.
        let (early_engine, early) = match ctx.format.pandoc_target {
            Some(PandocTarget::Tex(tex)) => (tex.early_engine, tex.early_settings()),
            _ => (None, Default::default()),
        };
        let merged_engine = explicit_merged_engine(&rendered.metadata);
        let merged_auto_mk = rendered
            .metadata
            .get("latex-auto-mk")
            .filter(|v| !matches!(v.source_info, quarto_source_map::SourceInfo::Generated(_)))
            .and_then(|v| v.as_bool());
        if let Err(diagnostic) =
            check_engine_agreement(&early, merged_engine.as_deref(), merged_auto_mk)
        {
            return Err(PipelineError::stage_error_with_diagnostics(
                self.name(),
                vec![diagnostic],
            ));
        }
        if job.selection.family == TexFamily::Context {
            return self.run_context(rendered, job, ctx);
        }
        if let Err(diagnostic) = config_map::check_cite_method(&rendered.metadata) {
            return Err(PipelineError::stage_error_with_diagnostics(
                self.name(),
                vec![diagnostic],
            ));
        }
        let name = engine_name(early_engine, merged_engine);
        let Some(engine) = engine_for(&name) else {
            return Err(PipelineError::stage_error(
                self.name(),
                format!("`pdf-engine: {name}` cannot build a PDF with the LaTeX compile"),
            ));
        };

        let doc_dir = job
            .tex_path
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let path_ctx = crate::config_paths::PathCtx {
            source_context: Some(&rendered.source_context),
            project_dir: &ctx.project.dir,
            document_dir: &doc_dir,
        };
        let mut opt_ins = output::OptIns::from_metadata(&rendered.metadata, &path_ctx);
        if ctx.tex_preview {
            // The preview server owns where a preview writes (D33).
            opt_ins.keep_tex = false;
            opt_ins.output_dir = None;
        }
        let (request, config) = config_map::build(&config_map::BuildInput {
            meta: &rendered.metadata,
            engine,
            job: &job,
            path_ctx: &path_ctx,
            install_writable: &install_writable,
        });
        let request = opt_ins.apply(request, &doc_dir);

        let (request, config) = ctx.tex_policy.cap(request, config);
        // The selected extension's class and style files (plan 5.1). Merged after the cap and
        // from the extension's own bundle, so a shared host's replacement of the document's
        // `latex-input-paths` does not drop them and a document cannot add to them.
        let is_book = ctx.project.config.project_kind == crate::project::ProjectKind::Book;
        let mut resources = crate::format_resources::selected_resources(
            &ctx.extensions,
            &ctx.format.target_format,
            is_book,
        );
        // Files a Lua filter registered with `quarto.doc.add_format_resource` (plan 5.4).
        resources.extend(ctx.filter_format_resources.iter().map(|p| {
            crate::format_resources::Resource {
                raw: p.display().to_string(),
                path: p.clone(),
            }
        }));
        let extension_dirs = crate::format_resources::input_dirs(&resources);
        let request = merge_input_dirs(request, &extension_dirs);
        let tectonic = engine == Engine::Tectonic;
        let shared = matches!(ctx.tex_policy, TexPolicy::Shared(_));
        let (compiler, package_manager, tex_root) = locate_compiler(config).map_err(|e| {
            diagnostics::detect_failure(self.name(), &job.tex_path, &ctx.project.dir, e)
        })?;
        let report = progress_reporter(ctx);
        // One TeX build at a time (D52). The clock for `tex_deadline` starts once the lock is
        // held, so waiting for another build does not spend the budget.
        let (_compile_guard, exec) = begin_compile(
            CompileLock::global(),
            &ctx.cancellation,
            ctx.tex_deadline,
            &report,
        )
        .map_err(|_| {
            // Cancelled while waiting for another build's lock: the same code 10 as a kill.
            let failure = diagnostics::FailureContext {
                tex_path: &job.tex_path,
                project_dir: &ctx.project.dir,
                auto_install: request.auto_install,
                shared,
                package_manager,
                tectonic,
                tex_root: tex_root.as_deref(),
                stop: Some(StopReason::Cancelled),
            };
            diagnostics::compile_failure(self.name(), &failure, &CompileError::Cancelled)
        })?;
        let observer = ProgressObserver::new(&report);
        let compiled = compiler
            .compile(&job.tex_path, &request, &exec, &observer)
            .map_err(|e| {
                let failure = diagnostics::FailureContext {
                    tex_path: &job.tex_path,
                    project_dir: &ctx.project.dir,
                    auto_install: request.auto_install,
                    shared,
                    package_manager,
                    tectonic,
                    tex_root: tex_root.as_deref(),
                    stop: exec.stop_reason(),
                };
                diagnostics::compile_failure(self.name(), &failure, &e)
            })?;

        ctx.add_diagnostics(warnings::success_warnings(
            &compiled.diagnostics,
            &warnings::WarningContext {
                max_runs: request.max_runs,
                clean: opt_ins.clean,
            },
        ));

        finish(self.name(), rendered, &job, &opt_ins, &compiled.pdf)
    }
}

impl TexCompileStage {
    /// The ConTeXt family (plan 7.3): one `context <file> <opts> --purgeall --batchmode` run from
    /// the document's directory, then the same delivery as the LaTeX compile. `latex-output-dir`
    /// does not apply (Quarto 1's ConTeXt recipe passes no output directory), and no LaTeX key
    /// (`latex-*`, `cite-method`) is read: the run has no driver, no bibliography tool and no
    /// package installation.
    fn run_context(
        &self,
        rendered: RenderedOutput,
        job: crate::stage::TexJob,
        ctx: &mut StageContext,
    ) -> Result<PipelineData, PipelineError> {
        let doc_dir = job
            .tex_path
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let path_ctx = crate::config_paths::PathCtx {
            source_context: Some(&rendered.source_context),
            project_dir: &ctx.project.dir,
            document_dir: &doc_dir,
        };
        let mut opt_ins = output::OptIns::from_metadata(&rendered.metadata, &path_ctx);
        opt_ins.output_dir = None;
        let engine_args = ctx
            .tex_policy
            .cap_engine_args(config_map::engine_args(&rendered.metadata));
        let program = context::locate_program().map_err(|e| {
            diagnostics::detect_failure(self.name(), &job.tex_path, &ctx.project.dir, e)
        })?;
        let spec = context::command(program, &job.tex_path, &engine_args);
        let pdf = context::pdf_path(&job.tex_path);
        let compiled = context::run(
            CompileLock::global(),
            &ctx.cancellation,
            ctx.tex_deadline,
            &progress_reporter(ctx),
            &spec,
            &pdf,
        )
        .map_err(|e| diagnostics::context_failure(self.name(), &e))?;
        finish(self.name(), rendered, &job, &opt_ins, &compiled)
    }
}

/// Where this compile's progress goes: the host's sink when it supplied one (the preview's
/// progress endpoint), else the log lines of `q2 render`.
fn progress_reporter(ctx: &StageContext) -> impl Fn(TexProgress) + Send + Sync + use<> {
    let sink = ctx.tex_progress.clone();
    move |p| match &sink {
        Some(sink) => sink.report(p),
        None => log_progress(p),
    }
}

/// Deliver the built PDF to the requested path and hand the render on (both compile routes).
fn finish(
    stage: &str,
    rendered: RenderedOutput,
    job: &crate::stage::TexJob,
    opt_ins: &output::OptIns,
    compiled_pdf: &Path,
) -> Result<PipelineData, PipelineError> {
    let requested = job.output_requested.then_some(job.final_path.as_path());
    let final_path = output::deliver(
        opt_ins,
        compiled_pdf,
        requested,
        &job.final_path,
        &job.tex_path,
    )
    .map_err(|e| {
        PipelineError::stage_error(
            stage,
            format!(
                "failed to move {} to {}: {e}",
                compiled_pdf.display(),
                job.final_path.display()
            ),
        )
    })?;

    Ok(PipelineData::RenderedOutput(RenderedOutput {
        input_path: rendered.input_path,
        output_path: final_path,
        format: rendered.format,
        content: String::new(),
        is_intermediate: false,
        tex_job: None,
        supporting_files: rendered.supporting_files,
        metadata: rendered.metadata,
        source_context: rendered.source_context,
    }))
}

/// Append `dirs` to the request's input paths, skipping any already present. Called right after
/// `TexPolicy::cap`, so the extension's directories survive the shared-host replacement.
fn merge_input_dirs(
    mut request: tinytex::CompileRequest,
    dirs: &[PathBuf],
) -> tinytex::CompileRequest {
    for d in dirs {
        if !request.input_paths.contains(d) {
            request.input_paths.push(d.clone());
        }
    }
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An invalid `TINYTEX_DIR` stops the compile with the detect error, not a fall back to
    /// another TeX, and the `latex-auto-install` default reads it as "not writable"
    /// (robustness plan, Phase 4's q2 half).
    #[test]
    fn an_invalid_install_dir_stops_the_compile() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut config = Config::default();
        config.install_dir = Some(tmp.path().join("no-such-tinytex"));
        assert!(!install_writable(&config));
        let Err(err) = locate_compiler(config) else {
            panic!("an invalid install directory must be an error");
        };
        assert!(
            matches!(err, tinytex::detect::DetectError::InvalidSetting { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn engine_names_map_and_context_has_no_latex_engine() {
        assert_eq!(engine_for("xelatex"), Some(Engine::XeLatex));
        assert_eq!(engine_for("tectonic"), Some(Engine::Tectonic));
        assert_eq!(engine_for("context"), None);
    }

    #[test]
    fn engine_name_prefers_the_explicit_merged_value_then_early_then_the_default() {
        assert_eq!(
            engine_name(Some("xelatex"), Some("pdflatex".into())),
            "pdflatex"
        );
        assert_eq!(engine_name(Some("xelatex"), None), "xelatex");
        assert_eq!(engine_name(None, None), "lualatex");
    }

    // Plan 5.1: the extension directories survive the shared-host cap (moved with `merge_input_dirs`).
    use tinytex::Config;
    fn request_with(paths: &[&str]) -> tinytex::CompileRequest {
        let mut r = tinytex::CompileRequest::default();
        r.input_paths = paths.iter().map(PathBuf::from).collect();
        r
    }

    #[test]
    fn merged_after_the_cap_under_both_policies() {
        let dirs = vec![PathBuf::from("/ext/acme")];
        // Permissive: the document's own paths stay, the extension's are appended.
        let (req, _) = TexPolicy::default().cap(request_with(&["/doc/dir"]), Config::default());
        let req = merge_input_dirs(req, &dirs);
        assert_eq!(
            req.input_paths,
            vec![PathBuf::from("/doc/dir"), PathBuf::from("/ext/acme")]
        );
        // Shared host: the cap replaces the document's paths (here `/etc`) with the host's
        // (none), and the extension's directory is still there afterward.
        let shared = TexPolicy::Shared(HostTexSettings::default());
        let (req, _) = shared.cap(request_with(&["/etc"]), Config::default());
        assert!(req.input_paths.is_empty());
        let req = merge_input_dirs(req, &dirs);
        assert_eq!(req.input_paths, vec![PathBuf::from("/ext/acme")]);
        // No duplicates.
        let req = merge_input_dirs(req, &dirs);
        assert_eq!(req.input_paths.len(), 1);
    }
}
