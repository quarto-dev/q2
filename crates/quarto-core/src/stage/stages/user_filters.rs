/*
 * stage/stages/user_filters.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Apply user-specified filters (Lua, JSON, citeproc) to the document.
 */

use async_trait::async_trait;

use crate::filter_resolve::resolve_filters;
use crate::pandoc_target::PandocTarget;
use crate::stage::{
    EventLevel, PipelineData, PipelineDataKind, PipelineError, PipelineStage, StageContext,
};
use crate::trace_event;

/// Pipeline position for user filters.
#[derive(Debug, Clone, Copy)]
enum FilterPosition {
    /// Runs before `AstTransformsStage`
    Pre,
    /// Runs after `AstTransformsStage`
    Post,
}

/// Apply user-specified filters from the `filters` metadata key.
///
/// This stage reads the `filters` key from merged document metadata,
/// resolves filter paths, and applies them via pampa's filter engine.
///
/// Two instances are used in the pipeline:
/// - `UserFiltersStage::pre()` — runs before `AstTransformsStage`
/// - `UserFiltersStage::post()` — runs after `AstTransformsStage`
///
/// The `quarto` sentinel in the filters list controls which filters
/// run at each position. Filters can also use the `at` field to
/// specify an explicit entry point.
///
/// This stage is a no-op when no filters are configured for its position.
pub struct UserFiltersStage {
    position: FilterPosition,
}

impl UserFiltersStage {
    /// Create a stage that runs user filters before AST transforms.
    pub fn pre() -> Self {
        Self {
            position: FilterPosition::Pre,
        }
    }

    /// Create a stage that runs user filters after AST transforms.
    pub fn post() -> Self {
        Self {
            position: FilterPosition::Post,
        }
    }
}

/// Whether `format` renders through a real `pandoc` subprocess with Q1's
/// `main.lua` filter chain (docx, pptx, typst, …), as opposed to Q2's
/// native HTML writer. book-projects P2b: only Pandoc-hybrid targets have
/// a `main.lua` entry-point mechanism for `UserFiltersStage::post()` to
/// redirect `Position::Post` filters into — HTML has no `main.lua` leg at
/// all, so it must keep running them via pampa exactly as before.
/// Whether this render defaults `link-citations` to true, as Q1's
/// Bootstrap HTML (dashboards included) and revealjs formats do
/// (`format-html-bootstrap.ts`, `format-reveal.ts`). Citeproc reads the key with a `false` default,
/// Pandoc's, which every other format keeps.
///
/// Minimal HTML is not Bootstrap HTML, so it keeps `false`.
///
/// Book chapters follow the same rule. In a multi-file HTML book the
/// entry a citation links to is on the references chapter's page, so
/// `render_book_multi_file_html` rewrites each `#ref-` target to point
/// there (or removes the link when the book has no references chapter).
fn links_citations_by_default(ctx: &StageContext, meta: &quarto_pandoc_types::ConfigValue) -> bool {
    use crate::format::PipelineProfile;

    match PipelineProfile::from_format(&ctx.format.target_format) {
        PipelineProfile::RevealjsRender | PipelineProfile::RevealjsPreview => true,
        // Q1 dashboards build on its Bootstrap HTML format, so they share
        // its default.
        PipelineProfile::HtmlRender
        | PipelineProfile::HtmlPreview
        | PipelineProfile::DashboardRender
        | PipelineProfile::DashboardPreview => !crate::format::is_minimal_html(meta),
        PipelineProfile::Pandoc(_) => false,
    }
}

/// Set `link-citations: true` unless the document already sets it.
fn default_link_citations(meta: &mut quarto_pandoc_types::ConfigValue) {
    if meta.get("link-citations").is_none() {
        meta.insert_path(
            &["link-citations"],
            quarto_pandoc_types::ConfigValue::new_bool(
                true,
                quarto_source_map::SourceInfo::generated(
                    quarto_source_map::By::programmatic_config(),
                ),
            ),
        );
    }
}

/// The citeproc defaults this render applies (see
/// [`crate::filter_resolve::apply_citeproc_default`]), or `None` when it
/// adds no citeproc entry at all.
///
/// - Typst keeps Q1's `citeproc: false` format default: only an explicit
///   `citeproc: true` runs citeproc (bd-ysqekrm2).
/// - Every other format follows Q1's `citeMethod()`: a bibliography alone
///   runs citeproc (GH #1026).
/// - On the Pandoc-hybrid leg, margin-citation mode belongs to the Lua
///   margin handler. HTML has no such handler, so its margin citations
///   still need citeproc.
/// - An HTML book chapter gets the same default as any HTML page, but
///   placed in `.pre` (`before_quarto`). A multi-file HTML book merges
///   its bibliography from the citations each chapter's citeproc has
///   resolved by the time the chapter pauses, and `.post` runs after
///   that point (`Q-23-1`). Before GH #1157 these chapters got no entry
///   at all, and every citation stayed a literal `@key`.
/// - A Pandoc-hybrid book (Typst, EPUB) runs citeproc once on the merged
///   document, so its chapters get an entry only for `citeproc: true`.
fn citeproc_defaults(ctx: &StageContext) -> Option<crate::filter_resolve::CiteprocDefaults> {
    use crate::filter_resolve::CiteprocDefaults;

    let in_book = ctx.project.project_kind() == crate::project::ProjectKind::Book;
    if is_pandoc_hybrid(&ctx.format) {
        // The target owns its defaults; a format with no target yet keeps
        // the generic hybrid ones.
        Some(match ctx.format.pandoc_target {
            Some(target) => target.citeproc_defaults(in_book),
            None => CiteprocDefaults {
                from_bibliography: !in_book,
                margin_handled_elsewhere: true,
                before_quarto: false,
            },
        })
    } else {
        Some(CiteprocDefaults {
            from_bibliography: true,
            margin_handled_elsewhere: false,
            before_quarto: in_book,
        })
    }
}

/// Whether q2's citeproc must keep the resolved `Cite` nodes: `citation-location: margin` on a
/// LaTeX-written TeX target (`cites.lua` runs when `isLatexOutput()` and margin citations are on).
fn keeps_cites_for_margin(
    format: &crate::format::Format,
    meta: &quarto_pandoc_types::ConfigValue,
) -> bool {
    matches!(
        format.pandoc_target,
        Some(PandocTarget::Tex(tex)) if tex.dispatch.writer != crate::tex_dispatch::TexWriter::Context
    ) && crate::filter_resolve::margin_citations(meta)
}

/// Whether `filter` is a filter file, not Quarto's own citeproc.
fn is_user_filter(filter: &pampa::unified_filter::FilterSpec) -> bool {
    matches!(
        filter,
        pampa::unified_filter::FilterSpec::Lua(_) | pampa::unified_filter::FilterSpec::Json(_)
    )
}

fn is_pandoc_hybrid(format: &crate::format::Format) -> bool {
    matches!(
        crate::format::PipelineProfile::from_format(&format.target_format),
        crate::format::PipelineProfile::Pandoc(_)
    )
}

#[async_trait(?Send)]
impl PipelineStage for UserFiltersStage {
    fn name(&self) -> &str {
        match self.position {
            FilterPosition::Pre => "user-filters-pre",
            FilterPosition::Post => "user-filters-post",
        }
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
        let PipelineData::DocumentAst(mut doc) = input else {
            return Err(PipelineError::unexpected_input(
                self.name(),
                self.input_kind(),
                input.kind(),
            ));
        };

        // book-projects P2 citeproc deferral: a render that defers
        // citeproc (the book single-file merge runs it once on the
        // merged document instead of per chapter) strips `"citeproc"`
        // from the metadata *before* filter resolution reads it — the
        // stage that owns resolution owns the deferral point.
        if matches!(self.position, FilterPosition::Pre) && ctx.defer_citeproc {
            crate::project::book::strip_citeproc_from_filters(&mut doc.ast.meta);
        }

        // Citation settings (`citeproc: true`, or a bibliography alone)
        // reach citeproc only through the `filters` list `resolve_filters`
        // reads, so spell the entry out there. This runs after the
        // deferral strip above: a deferred render must leave citeproc to
        // its driver.
        if matches!(self.position, FilterPosition::Pre)
            && !ctx.defer_citeproc
            && let Some(defaults) = citeproc_defaults(ctx)
        {
            // `citeproc: true` with `cite-method: natbib|biblatex` is an error
            // for every format (Q1's `citeMethod()`).
            crate::filter_resolve::apply_citeproc_default(&mut doc.ast.meta, defaults).map_err(
                |diagnostic| {
                    PipelineError::stage_error_with_diagnostics(self.name(), vec![diagnostic])
                },
            )?;
        }
        if matches!(self.position, FilterPosition::Pre)
            && links_citations_by_default(ctx, &doc.ast.meta)
        {
            default_link_citations(&mut doc.ast.meta);
        }

        // book-projects P6: a non-references book chapter gets
        // `suppress-bibliography: true` written into its metadata before
        // filter resolution reads it, so its own per-chapter citeproc pass
        // renders in-text citations normally but appends no local
        // bibliography div — the project-wide merge owns the one true
        // bibliography, installed later into the references chapter only.
        if matches!(self.position, FilterPosition::Pre) && ctx.suppress_book_bibliography {
            crate::project::book::set_suppress_bibliography(&mut doc.ast.meta);
        }

        // Resolve filters from merged metadata. Each entry resolves
        // against the file that declared it (bd-nqq41zgx / GH #945);
        // the document dir is only the fallback for span-less values.
        let document_dir = ctx
            .document
            .input
            .parent()
            .unwrap_or(std::path::Path::new("."));
        let path_ctx = crate::config_paths::PathCtx {
            source_context: Some(&doc.source_context),
            project_dir: &ctx.project.dir,
            document_dir,
        };

        let resolved = resolve_filters(
            &doc.ast.meta,
            &path_ctx,
            &ctx.extensions,
            ctx.runtime.as_ref(),
        );

        // Filters read the execute options from `doc.meta.execute`, so give
        // the unset ones the values the engines used (GH #1742). The engines
        // have run by now, so this changes nothing they see. Without a filter
        // to read them the defaults stay out: some Pandoc writers copy the
        // metadata into the output (docx, as custom document properties).
        if matches!(self.position, FilterPosition::Pre)
            && resolved
                .pre
                .iter()
                .chain(resolved.post.iter())
                .any(is_user_filter)
        {
            let format = ctx.format.identifier;
            crate::engine::execute_defaults::fill_execute_defaults(
                &mut doc.ast.meta,
                format.as_str(),
                super::engine_execution::format_execute_defaults(format).unwrap_or_default(),
            );
        }

        // bd-kcpkgftw: a filter entry naming an extension Quarto now
        // builds in (`quarto-ext/lightbox`) was dropped. Both passes
        // resolve the same metadata, so say so once, from `Pre`.
        if matches!(self.position, FilterPosition::Pre) {
            for (id, source_info) in &resolved.superseded {
                ctx.diagnostics.push(
                    quarto_error_reporting::DiagnosticMessageBuilder::warning(
                        "Extension is now built in",
                    )
                    .with_code("Q-16-13")
                    .with_location(source_info.clone())
                    .problem(format!(
                        "The `{id}` extension is now part of Quarto, so this filter entry is ignored and the built-in feature is used instead."
                    ))
                    .add_hint(format!(
                        "Remove the entry from `filters`, and delete the extension's folder (`_extensions/{id}/`)."
                    ))
                    .build(),
                );
            }
        }

        // book-projects P6: record whether filter resolution placed
        // `"citeproc"` into `.post` — computed once, from the `Pre` pass
        // only (both passes resolve independently from the same
        // metadata, so `Pre` seeing it first is enough; `Post`'s own
        // resolution below would just repeat the same answer).
        if matches!(self.position, FilterPosition::Pre) {
            ctx.citeproc_filter_in_post = resolved
                .post
                .contains(&pampa::unified_filter::FilterSpec::Citeproc);
        }

        // book-projects P2b: on a Pandoc-hybrid target, `Position::Post`
        // filters are forwarded into `main.lua`'s own entry-point
        // mechanism by `PandocWriteStage` (see
        // `QuartoFilterEntryPointsContributor`) instead of running here
        // via pampa — pampa's Lua engine never implemented the Q1-ported
        // pure-Lua helpers (`quarto.utils.file_metadata_filter` etc.)
        // those filters may rely on. Running them here too would
        // double-execute them. HTML targets have no `main.lua` leg at
        // all, so they keep running `Position::Post` filters here
        // exactly as before.
        // `"citeproc"` is the exception: it is Q2's own Rust filter, not a
        // `main.lua` entry point, so nothing downstream would run it. It
        // runs here — except in margin-citation mode, where the Typst
        // margin handler resolves citations itself.
        let hybrid_post =
            matches!(self.position, FilterPosition::Post) && is_pandoc_hybrid(&ctx.format);
        let filters: Vec<pampa::unified_filter::FilterSpec> = match self.position {
            FilterPosition::Pre => resolved.pre.clone(),
            FilterPosition::Post if hybrid_post => {
                // The same per-target rule `citeproc_defaults` applies to the shorthand: Typst's
                // margin handler owns the citations, the TeX family's does not (plan 3.7).
                if crate::filter_resolve::margin_citations(&doc.ast.meta)
                    && citeproc_defaults(ctx).is_none_or(|d| d.margin_handled_elsewhere)
                {
                    Vec::new()
                } else {
                    resolved
                        .post
                        .iter()
                        .filter(|f| **f == pampa::unified_filter::FilterSpec::Citeproc)
                        .cloned()
                        .collect()
                }
            }
            FilterPosition::Post => resolved.post.clone(),
        };

        // Typst resolves citations itself unless Q2's citeproc runs, and
        // fails the whole compile on an unknown key, pointing at the
        // generated `.typ`. Check the keys here instead, at their source
        // (issue #1111). Margin-citation mode is left alone: its Lua
        // handler runs citeproc on the `Cite` nodes itself.
        if hybrid_post
            && citation_key_check_applies(&ctx.format)
            && !crate::filter_resolve::margin_citations(&doc.ast.meta)
            && !resolved
                .pre
                .iter()
                .chain(resolved.post.iter())
                .any(|f| *f == pampa::unified_filter::FilterSpec::Citeproc)
        {
            // User post filters forwarded to `main.lua` run after this
            // stage. Rewriting here would turn a `Cite` such a filter means
            // to handle (quarto-gitlink's `@user` mentions) into `**user?**`
            // first; Quarto 1 hands the filter the `Cite`. So the rewrite
            // moves into `main.lua`, after every user filter (bd-3ln6nhld).
            let forwards_user_filters = resolved.post.iter().any(is_user_filter);
            if forwards_user_filters {
                ctx.deferred_citation_keys = pampa::citeproc_filter::known_citation_keys(
                    &doc.ast,
                    &ctx.project.dir,
                    ctx.runtime.as_ref(),
                );
            } else {
                let (ast, warnings) = pampa::citeproc_filter::check_citation_keys(
                    doc.ast,
                    &ctx.project.dir,
                    ctx.runtime.as_ref(),
                );
                doc.ast = ast;
                ctx.diagnostics.extend(warnings);
            }
        }

        if filters.is_empty() {
            return Ok(PipelineData::DocumentAst(doc));
        }
        let filters = filters.as_slice();

        // GH #1226: citeproc placed in `.pre` (an explicit
        // `filters: [citeproc]`, which books need) sees crossref keys
        // (`@sec-one`) as plain `Cite`s, since crossrefs resolve later in
        // `AstTransformsStage`, and warns `Q-23-2` for each. Record their
        // spans now, before the filters rewrite the `Cite`s, so those
        // warnings can be dropped below.
        let crossref_key_spans = if filters.contains(&pampa::unified_filter::FilterSpec::Citeproc)
            && let Some(registry) = ctx.ref_type_registry.as_ref()
        {
            crossref_cite_spans(&mut doc.ast.blocks, registry)
        } else {
            Vec::new()
        };

        trace_event!(
            ctx,
            EventLevel::Debug,
            "applying {} user {} filter(s): {}",
            filters.len(),
            match self.position {
                FilterPosition::Pre => "pre",
                FilterPosition::Post => "post",
            },
            filters
                .iter()
                .map(|f| f.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );

        // The canonical Pandoc format Lua filters see as FORMAT. Using
        // `Format::lua_format()` (not `identifier.as_str()`) makes the reveal
        // *preview* pseudo-format `q2-slides` resolve to `revealjs` rather than
        // its HTML output-writer base — so a user filter's `is_format("revealjs")`
        // fires in preview exactly as in native reveal render (bd-5b21rbaq).
        let target_format = ctx.format.lua_format();

        // Build the attribution lookup handle when a sidecar is
        // present. `AttributionGenerateStage` runs before this stage
        // on both pre and post sub-passes, so the sidecar (when
        // attribution is on) is already populated. The handle is
        // cheap — wraps an `Arc<AttributionData>`.
        let attribution: Option<std::sync::Arc<dyn pampa::attribution::AttributionLookup>> =
            ctx.attribution_data.as_ref().map(|data| {
                std::sync::Arc::new(crate::attribution::AttributionLookupHandle::new(
                    data.clone(),
                )) as std::sync::Arc<dyn pampa::attribution::AttributionLookup>
            });

        // The citeproc filter resolves `bibliography`/`csl` against this
        // base. Marked values are in pivot (project-root-relative) form
        // after the metadata merge (bd-okqrjh8v), so the base is the
        // project root; an unmarked (missing-file) value is reported
        // relative to it too.
        let citeproc_base_dir = ctx.project.dir.clone();
        // The lmd dialect and the project's module roots, for the filters'
        // `require` (bd-76ogq4ew), plus this document's place in the
        // project for quarto.project / quarto.doc.input_file (GH #939, #940).
        let mut lua_options = crate::lmd::lua_options_for_document(
            &ctx.project,
            ctx.runtime.as_ref(),
            &ctx.document,
            ctx.output_path(),
            Some(ctx.env_snapshot.clone()),
            ctx.format.base_format(),
            &doc.ast.meta,
            &ctx.format,
        );
        lua_options.host.brand = super::stage_lua_brand(&doc, ctx)?;
        // Plan 3.1 (D42 reversed): in margin mode on the TeX family, q2's citeproc keeps each
        // resolved `Cite` node, so the vendored `layout/cites.lua` can mark it with a margin
        // placeholder and Pandoc's LaTeX writer prints the rendered citation inline, as Quarto 1
        // does. ConTeXt is excluded: `cites.lua` does nothing there.
        lua_options.keep_resolved_cites = keeps_cites_for_margin(&ctx.format, &doc.ast.meta);

        // The Lua filter future is !Send (mlua::Lua is !Send), but this
        // pipeline stage runs under #[async_trait] which requires Send on native.
        // On WASM (single-threaded, ?Send), we can .await directly.
        // On native, we bridge with block_in_place + a local tokio runtime.
        #[cfg(not(target_arch = "wasm32"))]
        let filter_result = {
            let ast = doc.ast;
            let ast_context = doc.ast_context;
            let runtime = ctx.runtime.clone();
            let attribution = attribution.clone();
            tokio::task::block_in_place(|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| PipelineError::stage_error(self.name(), e.to_string()))?;
                rt.block_on(pampa::unified_filter::apply_filters_with(
                    ast,
                    ast_context,
                    filters,
                    target_format,
                    runtime,
                    attribution,
                    &citeproc_base_dir,
                    &lua_options,
                ))
                .map_err(|e| PipelineError::stage_error(self.name(), e.to_string()))
            })
        };
        #[cfg(target_arch = "wasm32")]
        let filter_result = pampa::unified_filter::apply_filters_with(
            doc.ast,
            doc.ast_context,
            filters,
            target_format,
            ctx.runtime.clone(),
            attribution,
            &citeproc_base_dir,
            &lua_options,
        )
        .await
        .map_err(|e| PipelineError::stage_error(self.name(), e.to_string()));

        let mut output = filter_result?;
        if !crossref_key_spans.is_empty() {
            output.diagnostics.retain(|d| {
                d.code.as_deref() != Some(UNKNOWN_CITATION_KEY)
                    || d.location
                        .as_ref()
                        .is_none_or(|loc| !crossref_key_spans.contains(loc))
            });
        }

        doc.ast = output.pandoc;
        doc.ast_context = output.context;
        // The adopted `ast_context` already holds the files `pandoc.read`
        // minted (GH #884); keep `doc.source_context`, which diagnostics
        // render against, in lockstep.
        pampa::lua::register_read_sources(&mut doc.source_context, &output.read_sources);
        ctx.diagnostics.extend(output.diagnostics);
        // book-projects P6: harvest this chapter's citation manifest
        // alongside the citeproc filter's own unchanged pass. `None` when
        // no filter in this position's list was `Citeproc`, or `Citeproc`
        // ran but resolved no citations.
        if output.citation_manifest.is_some() {
            ctx.citation_manifest = output.citation_manifest;
        }

        // Store HTML dependencies as artifacts and push text includes
        let mut dep_diagnostics = Vec::new();
        crate::dependency::store_html_dependencies(
            output.html_dependencies,
            &mut ctx.artifacts,
            ctx.runtime.as_ref(),
            &mut dep_diagnostics,
        );
        crate::dependency::push_text_includes(output.text_includes, &mut ctx.includes);
        ctx.diagnostics.extend(dep_diagnostics);

        // bd-o8pr Phase 3: route Lua-filter `quarto.doc.add_resource`
        // entries into the per-doc resource report. Tagged with the
        // document source so the orchestrator can resolve relative
        // paths against the doc's parent dir.
        if !output.resources.is_empty() {
            ctx.resource_report
                .add_lua_filter_files(&doc.path, output.resources);
        }

        // Plan 5.4: `quarto.doc.add_format_resource`. Only the TeX route carries these (their
        // directories join the compile's input path); any other route cannot apply them.
        if !output.format_resources.is_empty() {
            use crate::format_resources::{Applies, applies};
            if applies(ctx.format.pandoc_target) == Applies::Unapplied {
                let listed = output
                    .format_resources
                    .iter()
                    .map(|p| format!("`{}`", p.display()))
                    .collect::<Vec<_>>()
                    .join(", ");
                ctx.add_diagnostic(
                    quarto_error_reporting::DiagnosticMessageBuilder::warning(
                        "Format resources not applied",
                    )
                    .with_code("Q-16-17")
                    .problem(format!(
                        "`quarto.doc.add_format_resource` ({listed}) cannot be applied for `{}`, so the files are ignored.",
                        ctx.format.target_format
                    ))
                    .add_hint(
                        "Quarto 2 applies format resources for PDF output built with Quarto's own LaTeX loop (leave `latex-auto-mk` unset).",
                    )
                    .build(),
                );
            }
            ctx.filter_format_resources.extend(output.format_resources);
        }

        trace_event!(ctx, EventLevel::Debug, "user filters complete");

        Ok(PipelineData::DocumentAst(doc))
    }
}

/// Citeproc's "Citation Key Not Found" warning code.
const UNKNOWN_CITATION_KEY: &str = "Q-23-2";

/// The span citeproc reports each crossref citation item at (the key, else
/// the whole `Cite`; see `pampa::citeproc_filter::citation_key_location`),
/// for every item whose id `registry` classifies as a crossref.
fn crossref_cite_spans(
    blocks: &mut [quarto_pandoc_types::block::Block],
    registry: &crate::crossref::RefTypeRegistry,
) -> Vec<quarto_source_map::SourceInfo> {
    let mut spans = Vec::new();
    crate::ast_walk::for_each_inline_mut(blocks, &mut |inline| {
        if let quarto_pandoc_types::inline::Inline::Cite(cite) = inline {
            for citation in &cite.citations {
                if registry.classify_cite_id(&citation.id).is_some() {
                    spans.push(
                        citation
                            .id_source
                            .clone()
                            .unwrap_or_else(|| cite.source_info.clone()),
                    );
                }
            }
        }
    });
    spans
}

/// Whether the post-filter citation-key check (issue #1111, `Q-21-5`) applies to `format`.
/// Typst only (plan 3.7, D43): Typst fails the whole compile on an unknown key and points at the
/// generated `.typ`, so the check reports it at its source. The TeX family reports unresolved
/// citations through its own diagnostics (plan 6.8), whatever the route.
fn citation_key_check_applies(format: &crate::format::Format) -> bool {
    format.identifier == crate::format::FormatIdentifier::Typst
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Format;
    use crate::project::{DocumentInfo, ProjectContext};
    use crate::stage::DocumentAst;
    use quarto_pandoc_types::ConfigValue;
    use quarto_pandoc_types::config_value::ConfigMapEntry;
    use quarto_pandoc_types::pandoc::Pandoc;
    use quarto_source_map::{SourceContext, SourceInfo};
    use quarto_system_runtime::TempDir;
    use std::path::PathBuf;
    use std::sync::Arc;

    struct MockRuntime;

    #[async_trait::async_trait]
    impl quarto_system_runtime::SystemRuntime for MockRuntime {
        fn file_read(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            Ok(vec![])
        }
        fn file_write(
            &self,
            _path: &std::path::Path,
            _contents: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn path_exists(
            &self,
            _path: &std::path::Path,
            _kind: Option<quarto_system_runtime::PathKind>,
        ) -> quarto_system_runtime::RuntimeResult<bool> {
            Ok(true)
        }
        fn canonicalize(
            &self,
            path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(path.to_path_buf())
        }
        fn path_metadata(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata> {
            unimplemented!()
        }
        fn file_copy(
            &self,
            _src: &std::path::Path,
            _dst: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn path_rename(
            &self,
            _old: &std::path::Path,
            _new: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn file_remove(&self, _path: &std::path::Path) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn dir_create(
            &self,
            _path: &std::path::Path,
            _recursive: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn dir_remove(
            &self,
            _path: &std::path::Path,
            _recursive: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn dir_list(
            &self,
            _path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
            Ok(vec![])
        }
        fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(PathBuf::from("/"))
        }
        fn temp_dir(&self, _template: &str) -> quarto_system_runtime::RuntimeResult<TempDir> {
            Ok(TempDir::new(PathBuf::from("/nonexistent/q2-mock-temp-dir")))
        }
        fn exec_pipe(
            &self,
            _command: &str,
            _args: &[&str],
            _stdin: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            Ok(vec![])
        }
        fn exec_command(
            &self,
            _command: &str,
            _args: &[&str],
            _stdin: Option<&[u8]>,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput> {
            Ok(quarto_system_runtime::CommandOutput {
                code: 0,
                stdout: vec![],
                stderr: vec![],
            })
        }
        fn env_get(&self, _name: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
            Ok(None)
        }
        fn env_all(
            &self,
        ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>>
        {
            Ok(std::collections::HashMap::new())
        }
        async fn fetch_url(
            &self,
            _url: &str,
        ) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
            Err(quarto_system_runtime::RuntimeError::NotSupported(
                "mock".to_string(),
            ))
        }
        fn os_name(&self) -> &'static str {
            "mock"
        }
        fn arch(&self) -> &'static str {
            "mock"
        }
        fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
            Ok(0)
        }
        fn xdg_dir(
            &self,
            _kind: quarto_system_runtime::XdgDirKind,
            _subpath: Option<&std::path::Path>,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(PathBuf::from("/xdg"))
        }
        fn stdout_write(&self, _data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
        fn stderr_write(&self, _data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            Ok(())
        }
    }

    /// Like [`MockRuntime`], but records every `file_read` path — book-
    /// projects P2b's negative controls need to distinguish "pampa never
    /// touched this filter" from "pampa touched it and happened to
    /// succeed" (a `MockRuntime` returns `Ok(vec![])` for *any* path, so
    /// even a "nonexistent" filter loads as an empty, successful no-op
    /// Lua script — `Result::is_err()` can't tell the two cases apart).
    struct SpyRuntime {
        inner: MockRuntime,
        file_reads: std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
    }

    impl SpyRuntime {
        fn new() -> (Arc<Self>, std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>) {
            let file_reads = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            (
                Arc::new(Self {
                    inner: MockRuntime,
                    file_reads: file_reads.clone(),
                }),
                file_reads,
            )
        }
    }

    #[async_trait::async_trait]
    impl quarto_system_runtime::SystemRuntime for SpyRuntime {
        fn file_read(
            &self,
            path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            self.file_reads.lock().unwrap().push(path.to_path_buf());
            self.inner.file_read(path)
        }
        fn file_write(
            &self,
            path: &std::path::Path,
            contents: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.file_write(path, contents)
        }
        fn path_exists(
            &self,
            path: &std::path::Path,
            kind: Option<quarto_system_runtime::PathKind>,
        ) -> quarto_system_runtime::RuntimeResult<bool> {
            self.inner.path_exists(path, kind)
        }
        fn canonicalize(
            &self,
            path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            self.inner.canonicalize(path)
        }
        fn path_metadata(
            &self,
            path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata> {
            self.inner.path_metadata(path)
        }
        fn file_copy(
            &self,
            src: &std::path::Path,
            dst: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.file_copy(src, dst)
        }
        fn path_rename(
            &self,
            old: &std::path::Path,
            new: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.path_rename(old, new)
        }
        fn file_remove(&self, path: &std::path::Path) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.file_remove(path)
        }
        fn dir_create(
            &self,
            path: &std::path::Path,
            recursive: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.dir_create(path, recursive)
        }
        fn dir_remove(
            &self,
            path: &std::path::Path,
            recursive: bool,
        ) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.dir_remove(path, recursive)
        }
        fn dir_list(
            &self,
            path: &std::path::Path,
        ) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
            self.inner.dir_list(path)
        }
        fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            self.inner.cwd()
        }
        fn temp_dir(&self, template: &str) -> quarto_system_runtime::RuntimeResult<TempDir> {
            self.inner.temp_dir(template)
        }
        fn exec_pipe(
            &self,
            command: &str,
            args: &[&str],
            stdin: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            self.inner.exec_pipe(command, args, stdin)
        }
        fn exec_command(
            &self,
            command: &str,
            args: &[&str],
            stdin: Option<&[u8]>,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput> {
            self.inner.exec_command(command, args, stdin)
        }
        fn env_get(&self, name: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
            self.inner.env_get(name)
        }
        fn env_all(
            &self,
        ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>>
        {
            self.inner.env_all()
        }
        async fn fetch_url(
            &self,
            url: &str,
        ) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
            self.inner.fetch_url(url).await
        }
        fn os_name(&self) -> &'static str {
            self.inner.os_name()
        }
        fn arch(&self) -> &'static str {
            self.inner.arch()
        }
        fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
            self.inner.cpu_time()
        }
        fn xdg_dir(
            &self,
            kind: quarto_system_runtime::XdgDirKind,
            subpath: Option<&std::path::Path>,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            self.inner.xdg_dir(kind, subpath)
        }
        fn stdout_write(&self, data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.stdout_write(data)
        }
        fn stderr_write(&self, data: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            self.inner.stderr_write(data)
        }
    }

    fn make_ctx() -> StageContext {
        let runtime = Arc::new(MockRuntime);
        let project = ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        };
        let doc = DocumentInfo::from_path("/project/test.qmd");
        let format = Format::html();
        StageContext::new(runtime, format, project, doc).unwrap()
    }

    fn make_doc_ast(meta: ConfigValue) -> DocumentAst {
        DocumentAst {
            path: PathBuf::from("/project/test.qmd"),
            ast: Pandoc {
                meta,
                blocks: vec![],
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        }
    }

    fn cv_str(s: &str) -> ConfigValue {
        ConfigValue::new_string(s, SourceInfo::for_test())
    }

    fn cv_array(items: Vec<ConfigValue>) -> ConfigValue {
        ConfigValue::new_array(items, SourceInfo::for_test())
    }

    fn cv_map(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
        ConfigValue::new_map(
            entries
                .into_iter()
                .map(|(k, v)| ConfigMapEntry {
                    key: k.to_string(),
                    key_source: SourceInfo::for_test(),
                    value: v,
                })
                .collect(),
            SourceInfo::for_test(),
        )
    }

    #[tokio::test]
    async fn pre_stage_no_filters_is_passthrough() {
        let mut ctx = make_ctx();
        let stage = UserFiltersStage::pre();
        let doc = make_doc_ast(cv_map(vec![]));
        let input = PipelineData::DocumentAst(doc);
        let output = stage.run(input, &mut ctx).await.unwrap();
        assert!(output.into_document_ast().is_some());
    }

    #[tokio::test]
    async fn post_stage_no_filters_is_passthrough() {
        let mut ctx = make_ctx();
        let stage = UserFiltersStage::post();
        let doc = make_doc_ast(cv_map(vec![]));
        let input = PipelineData::DocumentAst(doc);
        let output = stage.run(input, &mut ctx).await.unwrap();
        assert!(output.into_document_ast().is_some());
    }

    #[tokio::test]
    async fn pre_stage_with_filters_key_but_empty_is_passthrough() {
        let mut ctx = make_ctx();
        let stage = UserFiltersStage::pre();
        let meta = cv_map(vec![("filters", cv_array(vec![]))]);
        let doc = make_doc_ast(meta);
        let input = PipelineData::DocumentAst(doc);
        let output = stage.run(input, &mut ctx).await.unwrap();
        assert!(output.into_document_ast().is_some());
    }

    #[tokio::test]
    async fn post_stage_ignores_pre_only_filters() {
        // Filters without sentinel all go to Pre, so Post stage should be a no-op
        let mut ctx = make_ctx();
        let stage = UserFiltersStage::post();
        let meta = cv_map(vec![("filters", cv_array(vec![cv_str("test.lua")]))]);
        let doc = make_doc_ast(meta);
        let input = PipelineData::DocumentAst(doc);
        let output = stage.run(input, &mut ctx).await.unwrap();
        assert!(output.into_document_ast().is_some());
    }

    /// book-projects P2b, negative control: an HTML target has no
    /// `main.lua` leg, so `Position::Post` filters must keep running via
    /// pampa exactly as before the redirect — proven by a `SpyRuntime`
    /// that records `file_read` calls: pampa must actually attempt to
    /// load the filter. (`Result::is_err()` can't distinguish this from
    /// "skipped" because `MockRuntime`/`SpyRuntime` return `Ok(vec![])`
    /// for any path, which pampa's Lua engine happily parses as an empty,
    /// successful no-op filter.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn post_stage_html_target_still_runs_filters_via_pampa() {
        let mut ctx = make_ctx();
        assert!(
            !is_pandoc_hybrid(&ctx.format),
            "make_ctx()'s default format must be HTML for this to be a negative control"
        );
        let (spy, file_reads) = SpyRuntime::new();
        ctx.runtime = spy;
        let stage = UserFiltersStage::post();
        // A bare (no-sentinel) filter list defaults to Pre, so put the
        // "quarto" sentinel first — everything after it lands in Post.
        let meta = cv_map(vec![(
            "filters",
            cv_array(vec![cv_str("quarto"), cv_str("/some/dir/post.lua")]),
        )]);
        let doc = make_doc_ast(meta);
        let input = PipelineData::DocumentAst(doc);
        stage
            .run(input, &mut ctx)
            .await
            .expect("SpyRuntime's file_read always succeeds, so the stage itself must not error");
        assert!(
            file_reads
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.ends_with("post.lua")),
            "HTML target must still dispatch Post filters to pampa, which reads the filter file: {:?}",
            file_reads.lock().unwrap()
        );
    }

    /// book-projects P2b: on a Pandoc-hybrid target (docx here), a
    /// `Position::Post` filter must be skipped entirely by
    /// `UserFiltersStage::post()` — pampa must never even read the filter
    /// file, because `PandocWriteStage` forwards it into `main.lua`'s own
    /// entry-point mechanism instead.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn post_stage_pandoc_hybrid_target_skips_pampa_dispatch() {
        let mut ctx = make_ctx();
        ctx.format = crate::format::Format::docx();
        assert!(is_pandoc_hybrid(&ctx.format));
        let (spy, file_reads) = SpyRuntime::new();
        ctx.runtime = spy;
        let stage = UserFiltersStage::post();
        // "quarto" sentinel first so the filter path lands in Post, not
        // the no-sentinel-means-Pre default.
        let meta = cv_map(vec![(
            "filters",
            cv_array(vec![cv_str("quarto"), cv_str("/some/dir/post.lua")]),
        )]);
        let doc = make_doc_ast(meta);
        let input = PipelineData::DocumentAst(doc);
        let output = stage
            .run(input, &mut ctx)
            .await
            .expect("Pandoc-hybrid target must skip pampa dispatch for Post filters entirely");
        assert!(output.into_document_ast().is_some());
        assert!(
            file_reads.lock().unwrap().is_empty(),
            "pampa must never read a Post filter's file for a Pandoc-hybrid target: {:?}",
            file_reads.lock().unwrap()
        );
    }

    /// book-projects P2b, negative control: `Position::Pre` filters are
    /// untouched by the redirect for *any* target, Pandoc-hybrid included
    /// — they keep running via pampa because `AstTransformsStage` (and
    /// thus any pandoc handoff) hasn't happened yet.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pre_stage_runs_via_pampa_regardless_of_pandoc_hybrid_target() {
        let mut ctx = make_ctx();
        ctx.format = crate::format::Format::docx();
        assert!(is_pandoc_hybrid(&ctx.format));
        let (spy, file_reads) = SpyRuntime::new();
        ctx.runtime = spy;
        let stage = UserFiltersStage::pre();
        let meta = cv_map(vec![(
            "filters",
            cv_array(vec![cv_str("/some/dir/pre.lua")]),
        )]);
        let doc = make_doc_ast(meta);
        let input = PipelineData::DocumentAst(doc);
        stage
            .run(input, &mut ctx)
            .await
            .expect("SpyRuntime's file_read always succeeds, so the stage itself must not error");
        assert!(
            file_reads
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.ends_with("pre.lua")),
            "Pre-position filters must still run via pampa even for a \
             Pandoc-hybrid target: {:?}",
            file_reads.lock().unwrap()
        );
    }

    #[test]
    fn stage_names_are_distinct() {
        let pre = UserFiltersStage::pre();
        let post = UserFiltersStage::post();
        assert_eq!(pre.name(), "user-filters-pre");
        assert_eq!(post.name(), "user-filters-post");
        assert_ne!(pre.name(), post.name());
    }

    #[test]
    fn stage_kinds_are_document_ast() {
        let stage = UserFiltersStage::pre();
        assert_eq!(stage.input_kind(), PipelineDataKind::DocumentAst);
        assert_eq!(stage.output_kind(), PipelineDataKind::DocumentAst);
    }

    /// book-projects P2 citeproc deferral: when the caller sets
    /// `ctx.defer_citeproc` (a book single-file merge that runs citeproc
    /// once on the merged document instead), `UserFiltersStage::pre()`
    /// must strip `"citeproc"` from `meta["filters"]` *before* filter
    /// resolution reads it — so the chapter's declared (here deliberately
    /// missing) bibliography is never touched.
    ///
    /// `multi_thread` because the pre-deferral code path under test
    /// reaches `tokio::task::block_in_place`, which panics on a
    /// current-thread runtime.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pre_stage_strips_citeproc_when_deferral_flag_set() {
        let mut ctx = make_ctx();
        ctx.defer_citeproc = true;
        let stage = UserFiltersStage::pre();
        let meta = cv_map(vec![
            ("bibliography", cv_str("/nonexistent/path/refs.json")),
            ("filters", cv_array(vec![cv_str("citeproc")])),
        ]);
        let doc = make_doc_ast(meta);
        let input = PipelineData::DocumentAst(doc);
        let output = stage
            .run(input, &mut ctx)
            .await
            .expect("deferred citeproc must not touch the missing bibliography");
        let out_doc = output.into_document_ast().unwrap();
        let filters = out_doc
            .ast
            .meta
            .get("filters")
            .expect("filters key remains after stripping");
        let quarto_pandoc_types::config_value::ConfigValueKind::Array(items) = &filters.value
        else {
            panic!("filters must stay an array after stripping: {filters:?}")
        };
        assert!(
            items
                .iter()
                .all(|i| i.as_plain_text().is_none_or(|s| s != "citeproc")),
            "citeproc must be stripped from meta filters, got: {filters:?}"
        );
    }

    /// Negative control for the deferral test above: with the flag at
    /// its default (`false`), the same input DOES resolve and run
    /// citeproc — which fails on the deliberately missing bibliography.
    /// The flag, not some incidental pass-through, is what carries the
    /// deferral.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pre_stage_runs_citeproc_when_deferral_flag_unset() {
        let mut ctx = make_ctx();
        let stage = UserFiltersStage::pre();
        let meta = cv_map(vec![
            ("bibliography", cv_str("/nonexistent/path/refs.json")),
            ("filters", cv_array(vec![cv_str("citeproc")])),
        ]);
        let doc = make_doc_ast(meta);
        let input = PipelineData::DocumentAst(doc);
        let result = stage.run(input, &mut ctx).await;
        assert!(
            result.is_err(),
            "without defer_citeproc, citeproc must run and fail on the missing bibliography"
        );
    }

    /// Runs the `Pre` then `Post` user-filter stages over `meta` for
    /// `format`, the way the pipeline does. The bibliography path in these
    /// tests is deliberately missing: citeproc running is observable as
    /// the run failing, citeproc not running as it succeeding.
    async fn run_pre_post(
        format: crate::format::Format,
        defer_citeproc: bool,
        meta_entries: Vec<(&str, ConfigValue)>,
    ) -> Result<(), PipelineError> {
        run_pre_post_in(
            crate::project::ProjectKind::Default,
            format,
            defer_citeproc,
            meta_entries,
        )
        .await
    }

    /// [`run_pre_post`] inside a project of the given kind.
    async fn run_pre_post_in(
        project_kind: crate::project::ProjectKind,
        format: crate::format::Format,
        defer_citeproc: bool,
        mut meta_entries: Vec<(&str, ConfigValue)>,
    ) -> Result<(), PipelineError> {
        let mut ctx = make_ctx();
        ctx.project.config.project_kind = project_kind;
        ctx.format = format;
        ctx.defer_citeproc = defer_citeproc;
        meta_entries.push(("bibliography", cv_str("/nonexistent/path/refs.json")));
        let doc = make_doc_ast(cv_map(meta_entries));
        let mid = UserFiltersStage::pre()
            .run(PipelineData::DocumentAst(doc), &mut ctx)
            .await?;
        UserFiltersStage::post().run(mid, &mut ctx).await?;
        Ok(())
    }

    /// bd-ysqekrm2: `citeproc: true` on a Pandoc-hybrid target runs Q2's
    /// citeproc filter (post-crossref); previously the boolean did nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn citeproc_true_runs_citeproc_on_pandoc_hybrid_target() {
        let result = run_pre_post(
            crate::format::Format::resolve("typst", &crate::early::EarlySettings::default())
                .unwrap(),
            false,
            vec![(
                "citeproc",
                ConfigValue::new_bool(true, SourceInfo::for_test()),
            )],
        )
        .await;
        assert!(
            result.is_err(),
            "citeproc: true must run citeproc (failing on the missing bibliography)"
        );
    }

    /// Plan 3.2: the `latex` target keeps the generic hybrid citeproc rules (`citeproc: true`
    /// runs q2's citeproc; the new `Tex` target answers `citeproc_defaults` like every
    /// non-typst target).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn citeproc_true_runs_citeproc_on_latex_target() {
        let result = run_pre_post(
            crate::format::Format::resolve("latex", &crate::early::EarlySettings::default())
                .unwrap(),
            false,
            vec![(
                "citeproc",
                ConfigValue::new_bool(true, SourceInfo::for_test()),
            )],
        )
        .await;
        assert!(
            result.is_err(),
            "citeproc: true must run citeproc (failing on the missing bibliography)"
        );
    }

    /// bd-ysqekrm2: an explicit `filters: [quarto, citeproc]` puts citeproc
    /// in the post group, which the Pandoc-hybrid leg used to drop silently
    /// (docx/pptx/epub/typst alike).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn explicit_post_citeproc_runs_on_pandoc_hybrid_target() {
        for format in [
            crate::format::Format::docx(),
            crate::format::Format::resolve("typst", &crate::early::EarlySettings::default())
                .unwrap(),
        ] {
            let result = run_pre_post(
                format,
                false,
                vec![(
                    "filters",
                    cv_array(vec![cv_str("quarto"), cv_str("citeproc")]),
                )],
            )
            .await;
            assert!(
                result.is_err(),
                "post-position citeproc must run on a Pandoc-hybrid target"
            );
        }
    }

    /// Plan 3.7 / 3.1: on the TeX family, margin citations keep q2's citeproc at both sites
    /// (the shorthand and an explicit post-position entry); the old `Q-28-9` is retired.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn margin_citations_still_run_citeproc_on_latex() {
        let margin = || ("citation-location", cv_str("margin"));
        let latex = || {
            crate::format::Format::resolve("latex", &crate::early::EarlySettings::default())
                .unwrap()
        };
        let shorthand = run_pre_post(
            latex(),
            false,
            vec![
                margin(),
                (
                    "citeproc",
                    ConfigValue::new_bool(true, SourceInfo::for_test()),
                ),
            ],
        )
        .await;
        assert!(
            shorthand.is_err(),
            "citeproc must run (failing on the missing bibliography)"
        );
        let explicit = run_pre_post(
            latex(),
            false,
            vec![
                margin(),
                (
                    "filters",
                    cv_array(vec![cv_str("quarto"), cv_str("citeproc")]),
                ),
            ],
        )
        .await;
        assert!(explicit.is_err(), "post-position citeproc must run");
    }

    /// Margin citations on Typst resolve citations in the Lua margin
    /// handler, so the whole-document filter stays out — for both the
    /// shorthand and an explicit post-position `citeproc`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn margin_citations_skip_whole_document_citeproc() {
        let margin = || ("citation-location", cv_str("margin"));
        let shorthand = run_pre_post(
            crate::format::Format::resolve("typst", &crate::early::EarlySettings::default())
                .unwrap(),
            false,
            vec![
                margin(),
                (
                    "citeproc",
                    ConfigValue::new_bool(true, SourceInfo::for_test()),
                ),
            ],
        )
        .await;
        assert!(shorthand.is_ok(), "{shorthand:?}");
        let explicit = run_pre_post(
            crate::format::Format::resolve("typst", &crate::early::EarlySettings::default())
                .unwrap(),
            false,
            vec![
                margin(),
                (
                    "filters",
                    cv_array(vec![cv_str("quarto"), cv_str("citeproc")]),
                ),
            ],
        )
        .await;
        assert!(explicit.is_ok(), "{explicit:?}");
    }

    /// The book single-file driver defers citeproc to the merged document;
    /// `citeproc: true` must not reintroduce it per chapter.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn deferred_citeproc_is_not_reintroduced_by_shorthand() {
        let result = run_pre_post(
            crate::format::Format::resolve("typst", &crate::early::EarlySettings::default())
                .unwrap(),
            true,
            vec![(
                "citeproc",
                ConfigValue::new_bool(true, SourceInfo::for_test()),
            )],
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
    }

    /// GH #1026: on HTML a bibliography alone runs citeproc, as in Q1.
    /// (Every `run_pre_post` call sets a missing bibliography, so citeproc
    /// running shows up as an error.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bibliography_alone_runs_citeproc_on_html() {
        let result = run_pre_post(crate::format::Format::html(), false, vec![]).await;
        assert!(
            result.is_err(),
            "a bibliography must run citeproc on HTML (failing on the missing file)"
        );
    }

    /// GH #1026: an explicit `citeproc: true` on HTML used to do nothing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn citeproc_true_runs_citeproc_on_html() {
        let result = run_pre_post(
            crate::format::Format::html(),
            false,
            vec![("citeproc", cv_bool(true))],
        )
        .await;
        assert!(result.is_err(), "citeproc: true must run citeproc on HTML");
    }

    /// `citeproc: false` turns the bibliography default off.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn citeproc_false_skips_citeproc_on_html() {
        let result = run_pre_post(
            crate::format::Format::html(),
            false,
            vec![("citeproc", cv_bool(false))],
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
    }

    /// HTML has no margin-citation handler of its own, so margin mode
    /// still resolves citations with citeproc.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn margin_citations_still_run_citeproc_on_html() {
        let result = run_pre_post(
            crate::format::Format::html(),
            false,
            vec![("citation-location", cv_str("margin"))],
        )
        .await;
        assert!(
            result.is_err(),
            "margin mode must still run citeproc on HTML"
        );
    }

    /// The bibliography default also covers Pandoc-hybrid targets other
    /// than Typst (Q1 registers only Typst with `citeproc: false`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bibliography_alone_runs_citeproc_on_docx() {
        let result = run_pre_post(crate::format::Format::docx(), false, vec![]).await;
        assert!(result.is_err(), "a bibliography must run citeproc on docx");
    }

    /// Typst keeps Q1's `citeproc: false` default: a bibliography alone
    /// leaves citations to Typst's native `#bibliography()`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bibliography_alone_skips_citeproc_on_typst() {
        let result = run_pre_post(
            crate::format::Format::resolve("typst", &crate::early::EarlySettings::default())
                .unwrap(),
            false,
            vec![],
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
    }

    /// GH #1157: an HTML book chapter gets citeproc from a bibliography
    /// alone, and from `citeproc: true`, like any HTML page. (The missing
    /// bibliography file makes the filter fail, which shows it ran.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn book_projects_get_the_citeproc_default_on_html() {
        for extra in [vec![], vec![("citeproc", cv_bool(true))]] {
            let result = run_pre_post_in(
                crate::project::ProjectKind::Book,
                crate::format::Format::html(),
                false,
                extra,
            )
            .await;
            assert!(result.is_err(), "citeproc must run on an HTML book chapter");
        }
    }

    /// The default citeproc of an HTML book chapter runs in `.pre`: a
    /// multi-file HTML book merges its bibliography from the citations
    /// resolved before the chapter pauses (`Q-23-1`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn book_html_default_citeproc_runs_in_pre() {
        let mut ctx = make_ctx();
        ctx.project.config.project_kind = crate::project::ProjectKind::Book;
        ctx.format = crate::format::Format::html();
        let doc = make_doc_ast(cv_map(vec![(
            "bibliography",
            cv_str("/nonexistent/path/refs.json"),
        )]));
        let result = UserFiltersStage::pre()
            .run(PipelineData::DocumentAst(doc), &mut ctx)
            .await;
        assert!(
            result.is_err(),
            "citeproc must already run in the pre stage"
        );
        assert!(!ctx.citeproc_filter_in_post);
    }

    /// A Pandoc-hybrid book chapter keeps the pre-#1026 rule: only an
    /// explicit `citeproc: true` adds citeproc, not the bibliography.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn book_projects_get_only_explicit_citeproc_on_docx() {
        let bib_only = run_pre_post_in(
            crate::project::ProjectKind::Book,
            crate::format::Format::docx(),
            false,
            vec![],
        )
        .await;
        assert!(bib_only.is_ok(), "{bib_only:?}");
        let explicit = run_pre_post_in(
            crate::project::ProjectKind::Book,
            crate::format::Format::docx(),
            false,
            vec![("citeproc", cv_bool(true))],
        )
        .await;
        assert!(
            explicit.is_err(),
            "citeproc: true must still run on a docx book"
        );
    }

    /// The `link-citations` value the `Pre` stage leaves in the metadata
    /// of a document with `meta_entries` (no bibliography, so citeproc
    /// itself never runs).
    async fn link_citations_after_pre(
        project_kind: crate::project::ProjectKind,
        format: crate::format::Format,
        meta_entries: Vec<(&str, ConfigValue)>,
    ) -> Option<bool> {
        let mut ctx = make_ctx();
        ctx.project.config.project_kind = project_kind;
        ctx.format = format;
        let out = UserFiltersStage::pre()
            .run(
                PipelineData::DocumentAst(make_doc_ast(cv_map(meta_entries))),
                &mut ctx,
            )
            .await
            .expect("pre stage");
        out.into_document_ast()
            .unwrap()
            .ast
            .meta
            .get("link-citations")
            .and_then(|v| v.as_bool())
    }

    /// bd-390vcoox: Q1's Bootstrap HTML and revealjs formats default
    /// `link-citations: true`; Pandoc-writer formats keep Pandoc's
    /// `false`, and book projects keep it too (a chapter's `#ref-` link
    /// would point at another page).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn link_citations_defaults_follow_q1_formats() {
        use crate::format::Format;
        use crate::project::ProjectKind::{Book, Default};

        let cases = [
            (Default, Format::html(), Some(true)),
            (
                Default,
                Format::resolve("revealjs", &crate::early::EarlySettings::default()).unwrap(),
                Some(true),
            ),
            (Default, Format::docx(), None),
            (Book, Format::html(), Some(true)),
        ];
        for (kind, format, expected) in cases {
            let label = format!("{kind:?} {}", format.target_format);
            assert_eq!(
                link_citations_after_pre(kind, format, vec![]).await,
                expected,
                "{label}"
            );
        }
    }

    /// An explicit `link-citations` setting is never overridden.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn explicit_link_citations_wins_over_the_default() {
        let value = link_citations_after_pre(
            crate::project::ProjectKind::Default,
            crate::format::Format::html(),
            vec![("link-citations", cv_bool(false))],
        )
        .await;
        assert_eq!(value, Some(false));
    }

    fn cv_bool(b: bool) -> ConfigValue {
        ConfigValue::new_bool(b, SourceInfo::for_test())
    }

    /// book-projects P6 regression: a non-book (or ordinary) render leaves
    /// `ctx.suppress_book_bibliography` at its default (`false`), and
    /// `UserFiltersStage::pre()` must not inject `suppress-bibliography`
    /// into the document's metadata in that case — only the book
    /// orchestrator setting the flag should trigger the injection from
    /// `crate::project::book::set_suppress_bibliography`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pre_stage_does_not_inject_suppress_bibliography_when_flag_unset() {
        let mut ctx = make_ctx();
        assert!(!ctx.suppress_book_bibliography);
        let stage = UserFiltersStage::pre();
        let meta = cv_map(vec![]);
        let doc = make_doc_ast(meta);
        let input = PipelineData::DocumentAst(doc);
        let output = stage
            .run(input, &mut ctx)
            .await
            .expect("no filters configured, so the stage must not error");
        let out_doc = output.into_document_ast().unwrap();
        assert!(
            out_doc.ast.meta.get("suppress-bibliography").is_none(),
            "suppress-bibliography must not be injected when \
             ctx.suppress_book_bibliography is false"
        );
    }

    /// Plan 3.8 (D43, decided in plan 3.7): the post-filter citation-key check (issue #1111)
    /// stays typst-only. No TeX-family target, whatever its route, reaches it.
    #[test]
    fn citation_key_check_is_typst_only() {
        use crate::tex_dispatch::TexRoute;
        let typst =
            crate::format::Format::resolve("typst", &crate::early::EarlySettings::default())
                .unwrap();
        assert!(citation_key_check_applies(&typst));
        for route in [TexRoute::Ours, TexRoute::Pandoc, TexRoute::None] {
            let tex = crate::format::Format::latex_with_route(route);
            assert!(!citation_key_check_applies(&tex), "{route:?}");
        }
        assert!(!citation_key_check_applies(
            &crate::format::Format::from_format_string("latex").unwrap()
        ));
    }
}
