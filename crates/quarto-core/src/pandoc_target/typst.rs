//! The Typst target: `-t typst` with the invocation flags of Q1's
//! `format-typst.ts` and the Typst-specific forwarded-argument rules.

use std::path::PathBuf;

use quarto_error_reporting::DiagnosticMessage;
use quarto_pandoc_types::{ConfigValue, ConfigValueKind, Inline, RawInline};

use super::hooks::{AstPrep, ExtraArgs, HiddenMeta, OutputPlan, PrepareCx, ResourceNeeds};
use super::includes::{fold_body_includes, fold_header_includes};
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
///
/// The `bibliography`/`csl` paths are rewritten to the root-relative form
/// `typst compile --root <project>` reads (see
/// [`root_relative_bibliography_paths`]).
///
/// The resolved `include-in-header`, `include-before-body` and `include-after-body` fold into the
/// metadata variables the template prints (GH #1665; shared with TeX via [`super::includes`]).
pub(super) fn prepare_ast(ctx: &StageContext, doc: &mut DocumentAst) -> AstPrep {
    insert_typst_section_numbering(&mut doc.ast.meta);
    root_relative_bibliography_paths(&mut doc.ast.meta);
    enable_editorial_marks(&mut doc.ast.meta);
    // GH #1665: the template prints `header-includes`, `include-before` and `include-after`.
    fold_header_includes(
        &mut doc.ast.meta,
        Vec::new(),
        &ctx.includes.header_includes,
        "typst",
    );
    fold_body_includes(
        &mut doc.ast.meta,
        &ctx.includes.include_before,
        &ctx.includes.include_after,
        "typst",
    );
    AstPrep {
        shift_heading_level_by: shift_heading_level_by_for(&doc.ast.blocks, &doc.ast.meta),
        ..AstPrep::default()
    }
}

/// The shared `definitions.typ` calls the editorial-mark partial only when this
/// variable is set. Only q2 emits editorial-mark calls, and it sets it on every
/// Typst render.
fn enable_editorial_marks(meta: &mut ConfigValue) {
    meta.insert_path(
        &["editorial-marks"],
        ConfigValue::new_bool(
            true,
            quarto_source_map::SourceInfo::generated(quarto_source_map::By::programmatic_config()),
        ),
    );
}

/// GH #1718: Pandoc runs metadata strings through the Typst writer before it
/// fills the template, so a no-break space in a `quarto.language` string would
/// print as `~` and a curly apostrophe as a straight one. Quarto 1 passes the
/// strings as template variables, which are inserted as written; raw Typst
/// inlines print the same way. (A `quarto` template variable would hide the
/// user's other `quarto.*` metadata.) Returns the original table.
pub(super) fn raw_language_strings(meta: &mut ConfigValue) -> Option<HiddenMeta> {
    const PATH: &[&str] = &["quarto", "language"];
    let table = meta.get_path_mut(PATH)?;
    let original = table.clone();
    let ConfigValueKind::Map(entries) = &mut table.value else {
        return None;
    };
    for entry in entries {
        let Some(text) = entry.value.as_plain_text() else {
            continue;
        };
        let source_info = entry.value.source_info.clone();
        entry.value = ConfigValue::new_inlines(
            vec![Inline::RawInline(Box::new(RawInline {
                format: "typst".to_string(),
                text,
                source_info: source_info.clone(),
            }))],
            source_info,
        );
    }
    Some(HiddenMeta {
        path: PATH,
        value: original,
    })
}

/// GH #1627: `format_paths` marks `bibliography`/`csl` files as
/// project-relative [`ConfigValueKind::Path`]s (`sub/refs.bib`), and the
/// typst template writes that string into `#bibliography(...)`. Typst
/// resolves a relative path against the `.typ`'s own directory, so a
/// document in `sub/` looked for `sub/sub/refs.bib`. Rewrite each marked
/// project-relative entry to `/sub/refs.bib`, which Typst resolves against
/// `--root` (the project directory), matching `typst_root_relative` in
/// `modules/mediabag.lua` and the book's `rebase_typst_bibliography_paths`.
///
/// The result is a plain string, whose leading `/` the later
/// `resolve_config_path` calls (citation check, PDF request files) read as
/// project-root-relative. Unmarked strings (URLs, built-in CSL style
/// names, values a book driver already rebased) and absolute paths outside
/// the project are left as they are.
///
/// With `citeproc: true` (cite-method `citeproc`) Pandoc's own citeproc,
/// run from the vendored `quarto-post/typst.lua`, reads these paths from
/// Pandoc's working directory, where a leading `/` is filesystem-absolute;
/// `bibliography-formats.lua` makes the same exception. The paths stay
/// project-relative then.
fn citeproc_runs(meta: &ConfigValue) -> bool {
    meta.get("citeproc").and_then(|v| v.as_bool()) == Some(true)
}

fn root_relative_bibliography_paths(meta: &mut ConfigValue) {
    if citeproc_runs(meta) {
        return;
    }
    for key in ["bibliography", "csl"] {
        let Some(value) = meta.get_mut(key) else {
            continue;
        };
        match &mut value.value {
            ConfigValueKind::Array(items) => items.iter_mut().for_each(root_relative_entry),
            _ => root_relative_entry(value),
        }
    }
}

fn root_relative_entry(entry: &mut ConfigValue) {
    let ConfigValueKind::Path(marked) = &entry.value else {
        return;
    };
    let path = std::path::Path::new(marked);
    if marked.is_empty() || marked == "." || path.has_root() || path.is_absolute() {
        return;
    }
    *entry = ConfigValue::new_string(format!("/{marked}"), entry.source_info.clone());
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
    let compiles = cx.opts.post == crate::pandoc_request::RequestPost::CompileTypst;
    // A leading `/` is project-root-relative for typst, as for the other
    // config paths.
    let path_ctx = cx.path_ctx(doc);
    let mut files: Vec<PathBuf> = if compiles {
        cx.inputs.typst().asset_files.clone()
    } else {
        Vec::new()
    };
    // The compile reads the bibliography and style; under `citeproc: true`
    // pandoc's citeproc and the margin-citation filter read them while they
    // write the `.typ` too.
    if compiles || citeproc_runs(&doc.ast.meta) {
        for key in ["bibliography", "csl"] {
            files.extend(meta_path_files(&doc.ast.meta, key, &path_ctx));
        }
    }
    // The selected extension's `format-resources` (plan 6.2): the compile reads them beside
    // the `.typ`, so they travel in the request like `bibliography` and `csl`.
    files.extend(selected_extension_resources(cx));
    ResourceNeeds {
        // images are read by the compile alone
        images: compiles,
        files,
    }
}

/// The `format-resources` files of the extension the render's format selects (empty for a
/// built-in format).
fn selected_extension_resources(cx: &PrepareCx<'_>) -> Vec<PathBuf> {
    let Some(ext) = cx
        .ctx
        .format
        .extension_name
        .as_deref()
        .and_then(|name| crate::extension::discover::find_extension(name, &cx.ctx.extensions))
    else {
        return Vec::new();
    };
    let desc = crate::extension::discover::parse_format_descriptor(&cx.ctx.format.target_format);
    crate::typst_format_resources::extension_format_resources(ext, &desc.base_format)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::ConfigMapEntry;
    use quarto_source_map::SourceInfo;

    fn meta(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
        ConfigValue::new_map(
            entries
                .into_iter()
                .map(|(key, value)| ConfigMapEntry {
                    key: key.into(),
                    key_source: SourceInfo::for_test(),
                    value,
                })
                .collect(),
            SourceInfo::for_test(),
        )
    }

    fn path(s: &str) -> ConfigValue {
        ConfigValue::new_path(s.into(), SourceInfo::for_test())
    }

    fn string(s: &str) -> ConfigValue {
        ConfigValue::new_string(s, SourceInfo::for_test())
    }

    fn texts(value: &ConfigValue) -> Vec<(String, bool)> {
        let items: Vec<&ConfigValue> = match value.as_array() {
            Some(items) => items.iter().collect(),
            None => vec![value],
        };
        items
            .into_iter()
            .map(|v| {
                (
                    v.as_plain_text().unwrap(),
                    matches!(v.value, ConfigValueKind::Path(_)),
                )
            })
            .collect()
    }

    /// GH #1627: a marked project-relative file becomes `/`-rooted, so
    /// `typst compile --root <project>` finds it from a `.typ` in `sub/`.
    #[test]
    fn marked_bibliography_and_csl_become_root_relative() {
        let mut m = meta(vec![
            ("bibliography", path("sub/refs.bib")),
            ("csl", path("sub/style.csl")),
        ]);
        root_relative_bibliography_paths(&mut m);
        assert_eq!(
            texts(m.get("bibliography").unwrap()),
            vec![("/sub/refs.bib".to_string(), false)]
        );
        assert_eq!(
            texts(m.get("csl").unwrap()),
            vec![("/sub/style.csl".to_string(), false)]
        );
    }

    /// Pandoc's citeproc reads the paths itself under `citeproc: true`.
    #[test]
    fn citeproc_true_keeps_project_relative_paths() {
        let mut m = meta(vec![
            ("bibliography", path("sub/refs.bib")),
            (
                "citeproc",
                ConfigValue::new_bool(true, SourceInfo::for_test()),
            ),
        ]);
        root_relative_bibliography_paths(&mut m);
        assert_eq!(
            texts(m.get("bibliography").unwrap()),
            vec![("sub/refs.bib".to_string(), true)]
        );
    }

    #[test]
    fn array_entries_are_rewritten_and_unmarked_values_kept() {
        let mut m = meta(vec![
            (
                "bibliography",
                ConfigValue::new_array(
                    vec![
                        path("refs.bib"),
                        string("https://example.org/refs.bib"),
                        string("/already/rooted.bib"),
                        path("/outside/project/refs.bib"),
                    ],
                    SourceInfo::for_test(),
                ),
            ),
            ("csl", string("apa")),
        ]);
        root_relative_bibliography_paths(&mut m);
        assert_eq!(
            texts(m.get("bibliography").unwrap()),
            vec![
                ("/refs.bib".to_string(), false),
                ("https://example.org/refs.bib".to_string(), false),
                ("/already/rooted.bib".to_string(), false),
                ("/outside/project/refs.bib".to_string(), true),
            ]
        );
        assert_eq!(
            texts(m.get("csl").unwrap()),
            vec![("apa".to_string(), false)]
        );
    }
}
