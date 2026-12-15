//! The Typst target: `-t typst` with the invocation flags of Q1's
//! `format-typst.ts` and the Typst-specific forwarded-argument rules.

use std::path::PathBuf;

use quarto_error_reporting::DiagnosticMessage;
use quarto_pandoc_types::ConfigValue;

use super::hooks::{AstPrep, ExtraArgs, OutputPlan, PrepareCx, ResourceNeeds};
use crate::pandoc_filters::params::FilterParamsContributor;
use crate::pandoc_request::{PandocArg, RequestFile};
use crate::stage::stages::{
    insert_typst_section_numbering, meta_path_files, shift_heading_level_by_for,
    typst_bibliography_files, typst_template_files,
};
use crate::stage::{DocumentAst, PipelineError, StageContext};

/// Extra pandoc flags (`pandoc.standalone = true`, `wrap: none`,
/// `default-image-extension: svg`). `citeproc: false` needs no entry:
/// Q2 never passes `--citeproc` to pandoc for any hybrid format.
pub(super) fn invocation_args() -> Vec<String> {
    [
        "--standalone",
        "--wrap",
        "none",
        "--default-image-extension",
        "svg",
    ]
    .map(String::from)
    .to_vec()
}

/// Build the content of a pandoc `--defaults` file carrying `toc`/`toc-depth`
/// for Typst, bypassing the `--toc-depth` CLI flag's 1-6 range validation
/// (`build_forwarded_args` skips those two flags for Typst; see its comment
/// for why). Returns `None` when the document sets neither key — nothing to
/// override pandoc's built-in `toc_depth` default of 3 with.
///
/// Caller-owned I/O: this is a pure string builder so it stays unit-testable
/// without a filesystem; [`crate::stage::stages::PandocWriteStage`] writes
/// the returned content to a temp file and appends `--defaults=<path>`.
pub fn toc_defaults_yaml(meta: &ConfigValue) -> Option<String> {
    let toc = meta.get("toc").and_then(|v| v.as_bool());
    let toc_depth = meta.get("toc-depth").and_then(|v| v.as_int());
    if toc.is_none() && toc_depth.is_none() {
        return None;
    }
    let mut yaml = String::new();
    if let Some(t) = toc {
        yaml.push_str(&format!("toc: {t}\n"));
    }
    if let Some(d) = toc_depth {
        yaml.push_str(&format!("toc-depth: {d}\n"));
    }
    Some(yaml)
}

/// Section numbering and the heading shift (`format-typst.ts:82-100`), both
/// resolved immediately before the wire-format cut: `section-numbering`
/// mutates the metadata that is serialized next, and the shift is computed
/// from the same fully resolved `Block` list, not from
/// `DocumentProfile.outline`.
pub(super) fn prepare_ast(doc: &mut DocumentAst) -> AstPrep {
    insert_typst_section_numbering(&mut doc.ast.meta);
    AstPrep {
        shift_heading_level_by: shift_heading_level_by_for(&doc.ast.blocks, &doc.ast.meta),
        ..AstPrep::default()
    }
}

/// The typst params contributor. It registers when any optional input is
/// set, and `root_dir` is always set, so it always registers.
pub(super) fn param_contributor(
    cx: &PrepareCx<'_>,
    doc: &DocumentAst,
) -> Option<Box<dyn FilterParamsContributor>> {
    let typst = cx.inputs.typst();
    let root_dir = Some(cx.ctx.project.dir.clone());
    let code_line_numbers = doc
        .ast
        .meta
        .get("code-line-numbers")
        .and_then(|v| v.as_bool());
    let css_property_processing = doc
        .ast
        .meta
        .get("css-property-processing")
        .and_then(|v| v.as_plain_text());
    if typst.brand.is_some()
        || css_property_processing.is_some()
        || typst.logo.is_some()
        || typst.brand_mode.is_some()
        || typst.available_fonts.is_some()
        || typst.citation_location.is_some()
        || typst.reference_location.is_some()
        || root_dir.is_some()
        || typst.cite_method.is_some()
        || code_line_numbers.is_some()
    {
        Some(Box::new(
            crate::pandoc_filters::typst_params::TypstFilterParamsContributor {
                brand: typst.brand.clone(),
                logo: typst.logo.clone(),
                brand_mode: typst.brand_mode.clone(),
                css_property_processing,
                available_fonts: typst.available_fonts.clone(),
                citation_location: typst.citation_location.clone(),
                reference_location: typst.reference_location.clone(),
                root_dir,
                cite_method: typst.cite_method.clone(),
                code_line_numbers,
            },
        ))
    } else {
        None
    }
}

/// For typst, `ctx.output_path()` is the *final* PDF path, but this stage
/// only produces pandoc's `.typ` source; `TypstCompileStage` compiles that
/// intermediate into the PDF. An `output-ext` other than `pdf` means "stop
/// after pandoc": the typst source is the deliverable, written at
/// `ctx.output_path()`. Either way the output counts as intermediate.
pub(super) fn output_plan(ctx: &StageContext) -> OutputPlan {
    let path = if ctx.format.output_extension == "pdf" {
        ctx.output_path().with_extension("typ")
    } else {
        ctx.output_path()
    };
    OutputPlan {
        path,
        is_intermediate: true,
    }
}

/// bd-yjf99rzx: a citation that reaches Typst as `@key` with a key defined
/// only in front-matter `references:` fails `typst compile` with a bare
/// label error. Stop here with Q-21-5 instead, and warn (Q-21-6) about inline
/// entries a `bibliography:` file shadows. Returns the warnings.
pub(super) fn pre_write_checks(
    cx: &PrepareCx<'_>,
    doc: &mut DocumentAst,
) -> Result<Vec<DiagnosticMessage>, PipelineError> {
    let files = typst_bibliography_files(
        &doc.ast.meta,
        &cx.path_ctx(doc),
        cx.project_dir,
        cx.ctx.runtime.as_ref(),
    );
    // With a non-`pdf` `output-ext` the `.typ` is the output and Typst never
    // runs, so Q-21-5 is a warning there.
    let typst_compiles =
        crate::output_ext::is_typst_compile_ext(Some(&cx.ctx.format.output_extension));
    let check =
        crate::typst_citations::check(&mut doc.ast.blocks, &doc.ast.meta, &files, typst_compiles);
    if !check.errors.is_empty() {
        let mut diagnostics = check.errors;
        diagnostics.extend(check.warnings);
        return Err(PipelineError::stage_error_with_diagnostics(
            cx.stage_name,
            diagnostics,
        ));
    }
    Ok(check.warnings)
}

/// The vendored typst doctemplate as request files, with `--template`.
pub(super) fn extra_args_and_files(
    cx: &PrepareCx<'_>,
    doc: &DocumentAst,
) -> Result<ExtraArgs, PipelineError> {
    let (template, template_files) = typst_template_files(
        cx.stage_name,
        cx.temp_root,
        &cx.path_ctx(doc),
        &doc.ast.meta,
        cx.ctx.runtime.as_ref(),
    )?;
    let mut files = Vec::new();
    for (path, bytes) in template_files {
        files.push(RequestFile {
            path: cx.request_path(&path)?,
            bytes,
        });
    }
    Ok(ExtraArgs {
        before_invocation: Vec::new(),
        template: Some(template),
        files,
    })
}

/// Highlight arguments, then the `--defaults` file for `toc`/`toc-depth`.
///
/// `build_forwarded_args` deliberately skips a bare `--toc-depth` CLI flag
/// for Typst (pandoc's CLI hard-validates it to 1-6, which Typst's own
/// uncapped `#outline(depth: ...)` doesn't need), but the vendored
/// `typst.lua` filter reads the real value back out of
/// `PANDOC_WRITER_OPTIONS.toc_depth`, which only reflects the document's
/// metadata when threaded through a `--defaults` file (see
/// [`toc_defaults_yaml`]).
pub(super) fn forwarded_args_extras(
    cx: &PrepareCx<'_>,
    doc: &DocumentAst,
    forwarded_args: &mut Vec<PandocArg>,
    files: &mut Vec<RequestFile>,
) -> Result<(), PipelineError> {
    let typst = cx.inputs.typst();
    let args = crate::pandoc_filters::typst_highlight::typst_highlight_args(
        &cx.path_ctx(doc),
        &doc.ast.meta,
        typst.brand_mode.as_deref(),
        typst.code_block_bg.as_deref(),
        cx.ctx.runtime.as_ref(),
    )
    .map_err(|e| PipelineError::stage_error(cx.stage_name, e.to_string()))?;
    forwarded_args.extend(
        args.into_iter()
            .map(|a| PandocArg::text(a.to_string_lossy())),
    );
    if let Some(yaml) = toc_defaults_yaml(&doc.ast.meta) {
        let defaults_path = cx.temp_root.join("pandoc-typst-toc-defaults.yaml");
        files.push(RequestFile {
            path: cx.request_path(&defaults_path)?,
            bytes: yaml.into_bytes(),
        });
        forwarded_args.push(PandocArg::text("--defaults"));
        forwarded_args.push(PandocArg::Path(defaults_path));
    }
    Ok(())
}

/// Pandoc's typst writer only names an image in the `.typ`; it never reads
/// the file. So a `.typ` download leaves images and brand assets out (they
/// would count against the size limits for nothing), and the PDF request,
/// whose compile reads them, carries them, along with the `bibliography` and
/// `csl` files Typst reads itself (`#bibliography(...)`).
pub(super) fn resource_needs(cx: &PrepareCx<'_>, doc: &DocumentAst) -> ResourceNeeds {
    if cx.opts.post != crate::pandoc_request::RequestPost::CompileTypst {
        return ResourceNeeds::default();
    }
    let mut files: Vec<PathBuf> = cx.inputs.typst().asset_files.clone();
    // A leading `/` is project-root-relative for typst, as for the other
    // config paths.
    let path_ctx = cx.path_ctx(doc);
    for key in ["bibliography", "csl"] {
        files.extend(meta_path_files(&doc.ast.meta, key, &path_ctx));
    }
    ResourceNeeds {
        images: true,
        files,
    }
}
