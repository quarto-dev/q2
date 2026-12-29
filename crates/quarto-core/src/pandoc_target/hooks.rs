//! The per-target hooks of `PandocWriteStage::prepare` (plan 1.5).
//!
//! `prepare` is generic code that calls these hooks at fixed points. The
//! hooks take the target as `Option<PandocTarget>`: a format with no target
//! yet (`Pdf`) gets the hook-free generic behavior.
//!
//! # Frozen order of side effects in `prepare`
//!
//! Reordering any of these changes a golden or an error's precedence, so the
//! order is part of the contract (characterized by
//! `tests/integration/pandoc_prepare_hooks.rs`):
//!
//! 1. Metadata coercions (`title`/`subtitle` to inlines; standalone image alt
//!    text to `fig-alt`), then [`prepare_ast`] (typst section numbering
//!    mutates the metadata that is serialized later; the heading shift is
//!    computed from the same document).
//! 2. [`param_contributors`], in the order target-specific then the book
//!    single-file flag, then the user-filter entry points (generic).
//! 3. [`hide_for_wire`] before the JSON serialization and [`restore_after_wire`]
//!    right after it (epub `css`, typst `quarto.language`).
//! 4. [`output_plan`], the request's directories, the dependency file, then
//!    [`writer_suffix`].
//! 5. [`pre_write_checks`] (the typst citation check, which mutates nothing
//!    but can abort `prepare` with `Q-21-5`, so a failing document yields
//!    diagnostics and no request).
//! 6. [`extra_args_and_files`] (epub flags and files, typst template files),
//!    then the generic forwarded arguments, then [`forwarded_args_extras`]
//!    (typst highlight and the toc defaults file).
//! 7. [`resource_needs`] (only when the request collects resources).
//! 8. The argv, in three target-visible slots: the epub flags before the
//!    shared invocation, `--template` after `--shift-heading-level-by`, and
//!    the forwarded arguments after `-o`.

use std::path::{Path, PathBuf};

use quarto_error_reporting::DiagnosticMessage;
use quarto_pandoc_types::ConfigValue;

use super::PandocTarget;
use super::includes::{fold_body_includes, fold_header_includes};
use crate::pandoc_filters::brand_param::{BrandParamContributor, build_brand_param};
use crate::pandoc_filters::params::{
    BookSingleFileContributor, DocxCalloutIconsContributor, FilterParamsContributor,
};
use crate::pandoc_request::{PandocArg, PrepareOptions, RequestFile};
use crate::stage::stages::TypstPrepInputs;
use crate::stage::{DocumentAst, PipelineError, StageContext};

/// The typed results of the prestep (the part of preparation that may do I/O),
/// handed to the pure hooks. An enum rather than `Any`, so a hook cannot read
/// another target's inputs.
#[derive(Debug, Default, Clone)]
pub enum TargetInputs {
    /// The target has no prestep.
    #[default]
    None,
    /// Brand, logo, fonts and citation settings of a typst render.
    Typst(TypstPrepInputs),
}

static NO_TYPST_INPUTS: TypstPrepInputs = TypstPrepInputs {
    brand: None,
    logo: None,
    brand_mode: None,
    available_fonts: None,
    citation_location: None,
    reference_location: None,
    cite_method: None,
    code_block_bg: None,
    asset_files: Vec::new(),
};

impl TargetInputs {
    /// The typst inputs; empty for every other target.
    pub fn typst(&self) -> &TypstPrepInputs {
        match self {
            Self::Typst(inputs) => inputs,
            Self::None => &NO_TYPST_INPUTS,
        }
    }
}

/// The read-only inputs every hook receives. `prepare` builds one and passes
/// it by reference. Hooks that add output take a `&mut` to the accumulating
/// state as a separate argument, and a hook never reads state that a later
/// step of the order above writes.
pub struct PrepareCx<'a> {
    pub ctx: &'a StageContext,
    pub opts: &'a PrepareOptions,
    pub inputs: &'a TargetInputs,
    pub stage_name: &'a str,
    pub project_dir: &'a Path,
    pub temp_root: &'a Path,
    pub share: &'a Path,
    /// The document's directory, absolute: the wasm working directory is `/`,
    /// whereas native's is the q2 process cwd.
    pub doc_dir_abs: PathBuf,
}

impl<'a> PrepareCx<'a> {
    /// A path as the request names it (absolute, slash-normalized).
    pub fn request_path(&self, path: &Path) -> Result<String, PipelineError> {
        crate::stage::stages::request_path(self.stage_name, self.project_dir, path)
    }

    /// The base config-authored paths resolve against. Borrows `doc`, so it
    /// is built where it is used, not held across a mutation of `doc`.
    pub fn path_ctx<'b>(&'b self, doc: &'b DocumentAst) -> crate::config_paths::PathCtx<'b> {
        crate::config_paths::PathCtx {
            source_context: Some(&doc.source_context),
            project_dir: self.project_dir,
            document_dir: &self.doc_dir_abs,
        }
    }
}

/// A metadata value [`hide_for_wire`] took out or replaced, and where it goes back.
#[derive(Debug, Clone)]
pub struct HiddenMeta {
    pub path: &'static [&'static str],
    pub value: ConfigValue,
}

/// What [`prepare_ast`] decided.
#[derive(Debug, Default, Clone)]
pub struct AstPrep {
    /// `--shift-heading-level-by`, when the target computes one.
    pub shift_heading_level_by: Option<i64>,
    /// Warnings found while preparing the document (TeX `pdf-standard`, plan 3.6), reported
    /// with the request's other diagnostics.
    pub warnings: Vec<DiagnosticMessage>,
}

/// Argument and file additions that sit at fixed slots of the argv.
#[derive(Debug, Default)]
pub struct ExtraArgs {
    /// Flags placed before the shared invocation arguments (epub).
    pub before_invocation: Vec<PandocArg>,
    /// `--template <path>`, placed after `--shift-heading-level-by` (typst).
    pub template: Option<PathBuf>,
    /// Request files these flags name.
    pub files: Vec<RequestFile>,
}

/// What the request must carry for a later step to read.
#[derive(Debug, Default)]
pub struct ResourceNeeds {
    /// Whether the body's images travel with the request.
    pub images: bool,
    /// Other files (brand assets, bibliography, CSL), in collection order.
    pub files: Vec<PathBuf>,
}

/// Where pandoc writes, and whether that file is an intermediate a later
/// stage turns into the deliverable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputPlan {
    pub path: PathBuf,
    pub is_intermediate: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Typst,
    Epub,
    Tex,
    Plain,
}

fn kind(target: Option<PandocTarget>) -> Kind {
    match target {
        Some(PandocTarget::Typst) => Kind::Typst,
        Some(PandocTarget::Tex(_)) => Kind::Tex,
        Some(PandocTarget::Generic(g)) if g.id == crate::format::FormatIdentifier::Epub => {
            Kind::Epub
        }
        _ => Kind::Plain,
    }
}

/// Document edits that must happen immediately before the wire-format cut.
pub fn prepare_ast(
    target: Option<PandocTarget>,
    ctx: &StageContext,
    doc: &mut DocumentAst,
) -> AstPrep {
    match kind(target) {
        Kind::Typst => super::typst::prepare_ast(ctx, doc),
        Kind::Tex => match target {
            Some(PandocTarget::Tex(tex)) => super::tex::prepare_ast(ctx, doc, tex.dispatch.writer),
            _ => AstPrep::default(),
        },
        Kind::Epub => AstPrep::default(),
        Kind::Plain => {
            // A generic writer that prints the include variables gets the folded includes in
            // its own raw format (see `GenericTarget::include_raw_format`).
            if let Some(PandocTarget::Generic(g)) = target
                && let Some(raw_format) = g.include_raw_format()
            {
                fold_header_includes(
                    &mut doc.ast.meta,
                    Vec::new(),
                    &ctx.includes.header_includes,
                    raw_format,
                );
                fold_body_includes(
                    &mut doc.ast.meta,
                    &ctx.includes.include_before,
                    &ctx.includes.include_after,
                    raw_format,
                );
            }
            AstPrep::default()
        }
    }
}

/// The filter-param contributors, target-specific first, then the book
/// single-file flag (every target).
pub fn param_contributors(
    target: Option<PandocTarget>,
    cx: &PrepareCx<'_>,
    doc: &DocumentAst,
) -> Result<Vec<Box<dyn FilterParamsContributor>>, PipelineError> {
    let mut out: Vec<Box<dyn FilterParamsContributor>> = Vec::new();
    match kind(target) {
        Kind::Typst => out.extend(super::typst::param_contributor(cx, doc)),
        Kind::Tex => {
            let writer = match target {
                Some(PandocTarget::Tex(tex)) => tex.dispatch.writer,
                _ => crate::tex_dispatch::TexWriter::Latex,
            };
            out.extend(super::tex::param_contributor(doc, writer));
        }
        Kind::Epub | Kind::Plain => {
            // The 5 docx callout-icon params. Keyed on the output extension,
            // not the identifier; pptx has no callout-icon consumer in the
            // vendored filters.
            if cx.ctx.format.output_extension == "docx" {
                out.push(Box::new(DocxCalloutIconsContributor {
                    share_dir: cx.share.to_path_buf(),
                }));
            }
        }
    }
    // Typst's contributor carries the brand itself.
    if kind(target) != Kind::Typst
        && let Some(modes) =
            crate::stage::stages::resolve_brand_modes(&doc.ast.meta, &doc.source_context, cx.ctx)?
        && let Some(brand) =
            build_brand_param(modes.light.as_ref(), modes.dark.as_ref(), cx.project_dir)
    {
        out.push(Box::new(BrandParamContributor {
            brand,
            brand_mode: doc
                .ast
                .meta
                .get("brand-mode")
                .and_then(|v| v.as_plain_text()),
        }));
    }
    // book-projects P2: the merge step hands "this render is a book
    // single-file merge" down as a plain metadata flag on the merged
    // document. Gates `book-cleanup.lua`'s part handling,
    // `book-numbering.lua`'s counter-reset generation, and (moot once links
    // are already `#<id>`-shaped) `book-links.lua`.
    if doc
        .ast
        .meta
        .get("single-file-book")
        .and_then(|v| v.as_bool())
        == Some(true)
    {
        out.push(Box::new(BookSingleFileContributor));
    }
    Ok(out)
}

/// Metadata the wire format must not carry as it is; restored by
/// [`restore_after_wire`]. Epub's `css` travels as absolute `--css=` flags, and
/// typst's `quarto.language` strings travel as raw typst.
pub fn hide_for_wire(target: Option<PandocTarget>, doc: &mut DocumentAst) -> Option<HiddenMeta> {
    match kind(target) {
        Kind::Epub => {
            let value = doc.ast.meta.get("css").cloned();
            doc.ast.meta.remove("css");
            value.map(|value| HiddenMeta {
                path: &["css"],
                value,
            })
        }
        Kind::Typst => super::typst::raw_language_strings(&mut doc.ast.meta),
        Kind::Tex | Kind::Plain => None,
    }
}

/// Put back what [`hide_for_wire`] took out.
pub fn restore_after_wire(doc: &mut DocumentAst, hidden: Option<HiddenMeta>) {
    if let Some(HiddenMeta { path, value }) = hidden {
        doc.ast.meta.insert_path(path, value);
    }
}

/// Where pandoc writes and whether it is an intermediate file.
pub fn output_plan(target: Option<PandocTarget>, ctx: &StageContext) -> OutputPlan {
    match (kind(target), target) {
        (Kind::Typst, _) => super::typst::output_plan(ctx),
        (Kind::Tex, Some(PandocTarget::Tex(tex))) => super::tex::output_plan(ctx, &tex),
        _ => OutputPlan {
            path: ctx.output_path(),
            is_intermediate: false,
        },
    }
}

/// Whether q2's citeproc resolved the document's citations upstream of Pandoc (plan 3.7).
///
/// `filters` are the resolved filters of both positions. Margin-citation mode is excluded for a
/// target whose margin handler owns citation rendering
/// ([`PandocTarget::margin_citations_handled_elsewhere`]: Typst). The value chooses the typst
/// `-citations` writer suffix and, for the TeX family, the `Bib` policy of the compile job
/// (plan 6.5a copies it into `TexJob.citeproc_resolved`); it is not a TeX writer suffix, because
/// Pandoc has no `citations` extension for `latex`, `beamer` or `context`.
pub fn citeproc_resolved<'a>(
    target: Option<PandocTarget>,
    meta: &ConfigValue,
    mut filters: impl Iterator<Item = &'a pampa::unified_filter::FilterSpec>,
) -> bool {
    let margin_owned = target.is_none_or(|t| t.margin_citations_handled_elsewhere())
        && crate::filter_resolve::margin_citations(meta);
    !margin_owned && filters.any(|f| *f == pampa::unified_filter::FilterSpec::Citeproc)
}

/// Suffix appended to the writer name when q2's citeproc already resolved the
/// citations.
pub fn writer_suffix(target: Option<PandocTarget>, citeproc_resolved: bool) -> &'static str {
    match kind(target) {
        // Q1's `typstResolveFormat` equivalent: with citations already
        // resolved, turn off the writer's `citations` extension so it prints
        // the resolved `Cite.content` instead of re-deriving native
        // `@key`/`#cite()` syntax, and so the `$citations$` template
        // variable `biblio.typ` gates `#bibliography()` on is unset (no
        // second, redundant bibliography).
        Kind::Typst if citeproc_resolved => "-citations",
        _ => "",
    }
}

/// Checks that can abort `prepare` before the request is built. Returns the
/// warnings to report with a successful request.
pub fn pre_write_checks(
    target: Option<PandocTarget>,
    cx: &PrepareCx<'_>,
    doc: &mut DocumentAst,
) -> Result<Vec<DiagnosticMessage>, PipelineError> {
    match kind(target) {
        Kind::Typst => super::typst::pre_write_checks(cx, doc),
        Kind::Epub | Kind::Tex | Kind::Plain => Ok(Vec::new()),
    }
}

/// Flags and request files a target adds ahead of the generic forwarded
/// arguments.
pub fn extra_args_and_files(
    target: Option<PandocTarget>,
    cx: &PrepareCx<'_>,
    doc: &DocumentAst,
) -> Result<ExtraArgs, PipelineError> {
    match kind(target) {
        Kind::Epub => {
            let (before_invocation, files) = crate::stage::stages::epub_extra_args(
                cx.temp_root,
                &cx.path_ctx(doc),
                &doc.ast.meta,
                |p| cx.request_path(p),
            )?;
            Ok(ExtraArgs {
                before_invocation,
                template: None,
                files,
            })
        }
        Kind::Typst => super::typst::extra_args_and_files(cx, doc),
        Kind::Tex => {
            let writer = match target {
                Some(PandocTarget::Tex(tex)) => tex.dispatch.writer,
                _ => crate::tex_dispatch::TexWriter::Latex,
            };
            super::tex::extra_args_and_files(cx, doc, writer)
        }
        Kind::Plain => Ok(ExtraArgs::default()),
    }
}

/// Arguments (and their request files) appended to the forwarded arguments,
/// after the generic ones were built: typst's highlight arguments and the
/// `--defaults` file carrying `toc`/`toc-depth`.
pub fn forwarded_args_extras(
    target: Option<PandocTarget>,
    cx: &PrepareCx<'_>,
    doc: &DocumentAst,
    forwarded_args: &mut Vec<PandocArg>,
    files: &mut Vec<RequestFile>,
) -> Result<(), PipelineError> {
    match kind(target) {
        Kind::Typst => super::typst::forwarded_args_extras(cx, doc, forwarded_args, files),
        Kind::Epub | Kind::Tex | Kind::Plain => Ok(()),
    }
}

/// What a later step reads that the request must therefore carry.
pub fn resource_needs(
    target: Option<PandocTarget>,
    cx: &PrepareCx<'_>,
    doc: &DocumentAst,
) -> ResourceNeeds {
    match kind(target) {
        Kind::Typst => super::typst::resource_needs(cx, doc),
        Kind::Epub | Kind::Tex | Kind::Plain => ResourceNeeds {
            images: true,
            files: Vec::new(),
        },
    }
}

/// Inputs only the host can supply (the browser's `typst fonts` list).
pub fn apply_host_inputs(
    target: Option<PandocTarget>,
    inputs: &mut TargetInputs,
    opts: &PrepareOptions,
) {
    if let (Kind::Typst, TargetInputs::Typst(typst)) = (kind(target), inputs) {
        typst.available_fonts = opts.typst_available_fonts.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::FormatIdentifier;

    fn generic(id: FormatIdentifier) -> Option<PandocTarget> {
        PandocTarget::for_identifier(id)
    }

    #[test]
    fn writer_suffix_is_typst_only_and_needs_resolved_citations() {
        let typst = generic(FormatIdentifier::Typst);
        assert_eq!(writer_suffix(typst, true), "-citations");
        assert_eq!(writer_suffix(typst, false), "");
        for id in [FormatIdentifier::Docx, FormatIdentifier::Epub] {
            assert_eq!(writer_suffix(generic(id), true), "");
        }
        assert_eq!(writer_suffix(None, true), "");
    }

    #[test]
    fn citeproc_defaults_follow_the_target() {
        let typst = generic(FormatIdentifier::Typst).unwrap();
        let docx = generic(FormatIdentifier::Docx).unwrap();
        assert!(!typst.citeproc_defaults(false).from_bibliography);
        assert!(docx.citeproc_defaults(false).from_bibliography);
        assert!(!docx.citeproc_defaults(true).from_bibliography);
        assert!(typst.citeproc_defaults(false).margin_handled_elsewhere);
    }

    /// Plan 3.7: margin-citation mode belongs to a Lua handler only on Typst (and the generic
    /// writers); the TeX family keeps q2's citeproc.
    #[test]
    fn margin_citations_are_handled_elsewhere_only_off_the_tex_family() {
        let tex = PandocTarget::for_identifier(FormatIdentifier::Latex).unwrap();
        assert!(!tex.citeproc_defaults(false).margin_handled_elsewhere);
        assert!(tex.citeproc_defaults(false).from_bibliography);
        assert!(!tex.citeproc_defaults(true).from_bibliography);
        let typst = generic(FormatIdentifier::Typst).unwrap();
        assert!(typst.citeproc_defaults(false).margin_handled_elsewhere);
        let docx = generic(FormatIdentifier::Docx).unwrap();
        assert!(docx.citeproc_defaults(false).margin_handled_elsewhere);
    }

    /// Plan 3.7: the carrier is "q2's citeproc is in the resolved list", with the margin
    /// exclusion only for a target whose margin handler owns the citations.
    #[test]
    fn citeproc_resolved_reads_the_filter_list_and_the_margin_rule() {
        use pampa::unified_filter::FilterSpec;
        let meta = |margin: bool| {
            let yaml = if margin {
                "citation-location: margin\n"
            } else {
                "title: T\n"
            };
            let parsed = quarto_yaml::parse(yaml).unwrap();
            let mut d = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
            pampa::pandoc::yaml_to_config_value(
                parsed,
                quarto_config::InterpretationContext::DocumentMetadata,
                &mut d,
            )
        };
        let with = [FilterSpec::Citeproc];
        let without: [FilterSpec; 0] = [];
        let tex = PandocTarget::for_identifier(FormatIdentifier::Latex);
        let typst = generic(FormatIdentifier::Typst);
        assert!(citeproc_resolved(tex, &meta(false), with.iter()));
        assert!(citeproc_resolved(tex, &meta(true), with.iter()));
        assert!(!citeproc_resolved(tex, &meta(false), without.iter()));
        assert!(citeproc_resolved(typst, &meta(false), with.iter()));
        assert!(!citeproc_resolved(typst, &meta(true), with.iter()));
    }

    #[test]
    fn target_inputs_default_to_empty_typst_inputs() {
        let inputs = TargetInputs::None;
        assert!(inputs.typst().brand.is_none());
        assert!(inputs.typst().asset_files.is_empty());
    }
}
