//! The TeX target: `-t latex` through Quarto's staged template, with the dispatch result of
//! plan 2.2 attached (decision D13).
//!
//! Plan 3.2 admits `format: latex` as a thin slice: `--standalone`, no extras and no fixups.
//! The target holds the [`TexDispatch`] and nothing else; the engine name, its options and the
//! `latex-*` keys are read from merged metadata at compile time (plan 6.5a).

use super::hooks::{AstPrep, ExtraArgs, OutputPlan, PrepareCx};
use super::tex_koma::{
    apply_koma_defaults, dedupe_classoption, force_scrbook_numbering, heading_shift,
};
use super::tex_template::stage_template;
use crate::pandoc_filters::params::FilterParamsContributor;
use crate::pandoc_filters::tex_params::TexFilterParamsContributor;
use crate::pandoc_request::RequestFile;
use crate::stage::{DocumentAst, PipelineError};
use crate::tex_dispatch::{DEFAULT_PDF_ENGINE, TexDispatch, TexWriter};
use quarto_pandoc_types::{Block, ConfigValue, RawBlock};
use quarto_source_map::{By, SourceInfo};

/// The TeX target of a format: the dispatch result and the early settings it was computed from.
///
/// The early engine and `latex-auto-mk` ride along so that the compile stage can run the
/// early-versus-merged mismatch check (`tex` code 3, plan 6.5a) against the same values the
/// dispatch used. The engine is one of the dispatch's validated names, so it is `&'static`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TexTarget {
    pub dispatch: TexDispatch,
    /// The `pdf-engine` the document and project set (`None` when neither does).
    pub early_engine: Option<&'static str>,
    /// The `latex-auto-mk` switch the document and project set.
    pub early_auto_mk: Option<bool>,
}

impl TexTarget {
    /// A target for a dispatch computed with no early settings.
    pub fn new(dispatch: TexDispatch) -> Self {
        Self {
            dispatch,
            early_engine: None,
            early_auto_mk: None,
        }
    }

    /// A target for a dispatch computed from `early`.
    pub fn with_early(dispatch: TexDispatch, early: &crate::early::EarlySettings) -> Self {
        Self {
            dispatch,
            early_engine: early
                .pdf_engine
                .as_deref()
                .and_then(crate::tex_dispatch::known_engine),
            early_auto_mk: early.latex_auto_mk,
        }
    }

    /// The early settings, rebuilt from the target, for the mismatch check.
    pub fn early_settings(&self) -> crate::early::EarlySettings {
        crate::early::EarlySettings {
            output_ext: None,
            pdf_engine: self.early_engine.map(str::to_string),
            latex_auto_mk: self.early_auto_mk,
        }
    }
}

/// Extra pandoc flags: a standalone document, so Pandoc's template supplies the preamble.
pub(super) fn invocation_args() -> Vec<String> {
    vec!["--standalone".to_string()]
}

/// Replace the characters that give TeX trouble in a file name with `-` (Quarto 1's
/// `texSafeFilename`, `core/tex.ts`).
pub fn tex_safe_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            ' ' | '<' | '>' | '(' | ')' | '|' | '\\' | ':' | '&' | ';' | '#' | '?' | '*' | '\''
            | '/' => '-',
            other => other,
        })
        .collect()
}

/// The variants and modifiers of a `pdf` format string (`pdf+foo-bar` gives `+foo-bar`), which
/// Quarto 1 appends to the intermediate stem so that two renders of one source do not overwrite
/// each other (`output-tex.ts:55-69`). An extension-style spelling (`acm-pdf`) has none.
fn format_variants(target_format: &str) -> &str {
    ["pdf", "latex", "beamer", "context"]
        .iter()
        .find_map(|base| target_format.strip_prefix(base))
        .filter(|rest| rest.starts_with(['+', '-']))
        .unwrap_or("")
}

/// The stem of the intermediate `.tex`: the source's stem plus the format's variants, made safe.
pub fn tex_stem(input: &std::path::Path, target_format: &str) -> String {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("quarto-output");
    tex_safe_filename(&format!("{stem}{}", format_variants(target_format)))
}

/// Where Pandoc writes. When q2's own compile builds the PDF (route Ours, `output-ext: pdf`)
/// Pandoc writes `<safe stem>.tex` **beside the source** and the compile stage builds there with
/// the document's directory as the engine's working directory (Quarto 1's in-place recipe, D23
/// and D44), then renames the PDF to `ctx.output_path()`. Every other route writes the final
/// path directly.
pub(super) fn output_plan(ctx: &crate::stage::StageContext, target: &TexTarget) -> OutputPlan {
    if target.dispatch.route == crate::tex_dispatch::TexRoute::Ours {
        let dir = ctx
            .document
            .input
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        let stem = tex_stem(&ctx.document.input, &ctx.format.target_format);
        OutputPlan {
            path: dir.join(format!("{stem}.tex")),
            is_intermediate: true,
        }
    } else {
        OutputPlan {
            path: ctx.output_path(),
            is_intermediate: false,
        }
    }
}

/// Set `key` to `value` when the document has no value for it, with generated provenance so a
/// later reader can tell a default from a user value (as `merge_execute_scope` does).
fn set_default(meta: &mut ConfigValue, key: &str, value: ConfigValue) {
    if meta.get(key).is_none() {
        meta.insert_path(&[key], value);
    }
}

fn generated() -> SourceInfo {
    SourceInfo::generated(By::unknown())
}

/// The metadata and template-variable defaults of Quarto 1's LaTeX output (decisions D13 and
/// D51): `graphics`, `tables` and `block-headings` (`format-pdf.ts`), `colorlinks: true` and
/// `linkcolor: blue` unless `documentclass` is `book` or `scrbook` (`pandoc.ts:1259-1277`),
/// `secnumdepth` from `number-depth` (`defaults.ts:92-98`), and the format default
/// `pdf-engine: lualatex`. Pandoc exposes metadata as template variables, so each reaches the
/// template. A value the document sets is never replaced.
pub fn insert_tex_defaults(meta: &mut ConfigValue) {
    insert_defaults(meta, TexWriter::Latex);
}

/// The defaults of a `beamer` document (plan 7.2; `beamerFormat()` and `pandoc.ts:1258`): the
/// [`insert_tex_defaults`] set without `colorlinks` and `linkcolor` (a presentation does not
/// color links), and `classoption: [notheorems]` ahead of the document's own options.
pub fn insert_beamer_defaults(meta: &mut ConfigValue) {
    insert_defaults(meta, TexWriter::Beamer);
}

fn insert_defaults(meta: &mut ConfigValue, writer: TexWriter) {
    for key in ["graphics", "tables", "block-headings"] {
        set_default(meta, key, ConfigValue::new_bool(true, generated()));
    }
    if writer == TexWriter::Beamer {
        prepend_classoption(meta, "notheorems");
    }
    let print_class = matches!(
        meta.get("documentclass")
            .and_then(|v| v.as_plain_text())
            .as_deref(),
        Some("book" | "scrbook")
    );
    if !print_class && writer != TexWriter::Beamer {
        set_default(meta, "colorlinks", ConfigValue::new_bool(true, generated()));
        set_default(
            meta,
            "linkcolor",
            ConfigValue::new_string("blue", generated()),
        );
    }
    if let Some(depth) = meta.get("number-depth").and_then(|v| v.as_int()) {
        set_default(
            meta,
            "secnumdepth",
            ConfigValue::new_scalar(yaml_rust2::Yaml::Integer(depth), generated()),
        );
    }
    set_default(
        meta,
        "pdf-engine",
        ConfigValue::new_string(DEFAULT_PDF_ENGINE, generated()),
    );
}

/// Put `option` ahead of the document's `classoption` (a scalar or a list), the order Quarto 1's
/// config merge gives a format default and a user value; `dedupe_classoption` then keeps the
/// last of any repeated name.
fn prepend_classoption(meta: &mut ConfigValue, option: &str) {
    let mut items = vec![ConfigValue::new_string(option, generated())];
    if let Some(existing) = meta.get("classoption") {
        match existing.as_array() {
            Some(list) => items.extend(list.iter().cloned()),
            None => items.push(existing.clone()),
        }
    }
    meta.insert_path(&["classoption"], ConfigValue::new_array(items, generated()));
}

/// Document edits that must happen immediately before the wire-format cut.
///
/// The order is the contract (plan 3.5; `format-pdf.ts`): the heading shift reads
/// `number-sections` as the user set it, then the `scrbook` rule may turn it on, then the KOMA
/// defaults merge under the user's metadata, then `classoption` is de-duplicated (every TeX
/// writer), then the format defaults, then the header includes fold into the metadata. The shift,
/// the `scrbook` rule and the KOMA defaults belong to the `latex` writer alone: beamer and ConTeXt
/// opt out.
///
/// Also normalizes `pdf-standard` into the `pdfstandard` template variable (plan 3.6), reading
/// `QUARTO_PDF_STANDARD` through the runtime when the merged metadata has no value. The engine's
/// header includes are `ctx.includes.header_includes`.
pub(super) fn prepare_ast(
    ctx: &crate::stage::StageContext,
    doc: &mut DocumentAst,
    writer: TexWriter,
) -> AstPrep {
    let mut prep = AstPrep::default();
    let mut default_includes = Vec::new();
    if writer == TexWriter::Context {
        // ConTeXt takes none of the LaTeX extras (plan 7.3, decision D13): no defaults, no
        // `classoption` or `pdf-standard` handling, no KOMA. Only the header includes fold, since
        // Pandoc's ConTeXt template prints `header-includes`.
        fold_header_includes(
            &mut doc.ast.meta,
            default_includes,
            &ctx.includes.header_includes,
            "context",
        );
        return prep;
    }
    if writer == TexWriter::Latex {
        prep.shift_heading_level_by = heading_shift(&doc.ast.blocks, &doc.ast.meta);
        force_scrbook_numbering(&mut doc.ast.meta);
        default_includes.extend(apply_koma_defaults(&mut doc.ast.meta));
    }
    insert_defaults(&mut doc.ast.meta, writer);
    dedupe_classoption(&mut doc.ast.meta);
    let env = ctx.runtime.env_get("QUARTO_PDF_STANDARD").ok().flatten();
    prep.warnings = super::tex_pdf_standard::apply(&mut doc.ast.meta, env.as_deref());
    fold_header_includes(
        &mut doc.ast.meta,
        default_includes,
        &ctx.includes.header_includes,
        "latex",
    );
    prep
}

/// Put every header include in the metadata's `header-includes`, in this order: the format's
/// defaults, the engine's, then the document's own (`rendered.includes.header`, which
/// `IncludeResolveStage` built from `include-in-header` and `header-includes`).
///
/// They travel as metadata and not as an `--include-in-header` file because Pandoc drops the
/// metadata `header-includes` when that option is given, and the Lua filters append the preamble
/// code of callouts, floats and margins to that metadata key (`ensureIncludes`): a file would
/// delete all of it. The authored `header-includes` value is replaced by the folded list, so it
/// prints once. `raw_format` is the raw block format the writer keeps: `latex` for the LaTeX and
/// beamer writers, `context` for ConTeXt (whose writer drops `{=latex}` blocks).
fn fold_header_includes(
    meta: &mut ConfigValue,
    defaults: Vec<String>,
    engine_includes: &[String],
    raw_format: &str,
) {
    let mut texts = defaults;
    texts.extend(engine_includes.iter().cloned());
    if let Some(items) = meta
        .get_path(&["rendered", "includes", "header"])
        .and_then(|v| v.as_array())
    {
        texts.extend(items.iter().filter_map(|v| v.as_plain_text()));
    }
    texts.retain(|t| !t.trim().is_empty());
    meta.remove("header-includes");
    if texts.is_empty() {
        return;
    }
    let items = texts
        .into_iter()
        .map(|text| {
            ConfigValue::new_blocks(
                vec![Block::RawBlock(Box::new(RawBlock {
                    format: raw_format.to_string(),
                    text,
                    source_info: generated(),
                }))],
                generated(),
            )
        })
        .collect();
    meta.insert_path(
        &["header-includes"],
        ConfigValue::new_array(items, generated()),
    );
}

/// The TeX params contributor: the keys Lua reads that the blob does not copy from metadata.
pub(super) fn param_contributor(
    doc: &DocumentAst,
    writer: TexWriter,
) -> Option<Box<dyn FilterParamsContributor>> {
    let contributor = TexFilterParamsContributor::from_meta(&doc.ast.meta);
    Some(Box::new(if writer == TexWriter::Beamer {
        contributor.with_section_numbering(&doc.ast.meta)
    } else {
        contributor
    }))
}

/// The staged template: the beamer tree for the `beamer` writer, the pdf tree otherwise.
///
/// The vendored template tree is staged as request files and its `template.tex` is the
/// `--template` (plan 3.4, [`super::tex_template`]): Pandoc resolves `$partial()$` relative to
/// the template, so Quarto's partials override Pandoc's built-ins by name, and the document's
/// `template-partials` and `template` are staged over them.
///
/// The preamble includes are not request files: [`prepare_ast`] folds them into the metadata's
/// `header-includes` (see [`fold_header_includes`] for why not `--include-in-header`).
pub(super) fn extra_args_and_files(
    cx: &PrepareCx<'_>,
    doc: &DocumentAst,
    writer: TexWriter,
) -> Result<ExtraArgs, PipelineError> {
    if writer == TexWriter::Context {
        // No template tree (plan 7.3): Pandoc's built-in ConTeXt template applies, or the
        // document's own `template` through the generic `--template` forward.
        return Ok(ExtraArgs::default());
    }
    let (vendored, dir_name) = if writer == TexWriter::Beamer {
        (
            &crate::pandoc_filters::BEAMER_TEMPLATE_DIR,
            "pandoc-beamer-template",
        )
    } else {
        (
            &crate::pandoc_filters::LATEX_TEMPLATE_DIR,
            "pandoc-tex-template",
        )
    };
    let staged = stage_template(
        cx.stage_name,
        vendored,
        "template.tex",
        dir_name,
        cx.temp_root,
        &cx.path_ctx(doc),
        &doc.ast.meta,
        cx.ctx.runtime.as_ref(),
    )?;
    let mut files = Vec::new();
    for (path, bytes) in staged.files {
        files.push(RequestFile {
            path: cx.request_path(&path)?,
            bytes,
        });
    }
    Ok(ExtraArgs {
        before_invocation: Vec::new(),
        template: Some(staged.template),
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_pandoc_types::ConfigValue;
    use quarto_source_map::SourceInfo;

    fn meta_from_yaml(yaml: &str) -> ConfigValue {
        let parsed = quarto_yaml::parse(yaml).unwrap();
        let mut diagnostics = pampa::utils::diagnostic_collector::DiagnosticCollector::new();
        pampa::pandoc::yaml_to_config_value(
            parsed,
            quarto_config::InterpretationContext::DocumentMetadata,
            &mut diagnostics,
        )
    }

    fn is_generated(meta: &ConfigValue, key: &str) -> bool {
        matches!(
            meta.get(key).map(|v| &v.source_info),
            Some(SourceInfo::Generated(_))
        )
    }

    /// Quarto 1's TeX defaults (decisions D13 and D51) are set when absent, each with generated
    /// provenance, so a later reader can tell a default from a user value.
    #[test]
    fn defaults_are_inserted_with_generated_provenance() {
        let mut meta = meta_from_yaml("title: T\n");
        insert_tex_defaults(&mut meta);
        for key in ["graphics", "tables", "block-headings", "colorlinks"] {
            assert_eq!(meta.get(key).and_then(|v| v.as_bool()), Some(true), "{key}");
            assert!(is_generated(&meta, key), "{key} provenance");
        }
        assert_eq!(
            meta.get("linkcolor")
                .and_then(|v| v.as_plain_text())
                .as_deref(),
            Some("blue")
        );
        assert_eq!(
            meta.get("pdf-engine")
                .and_then(|v| v.as_plain_text())
                .as_deref(),
            Some("lualatex")
        );
        for key in ["linkcolor", "pdf-engine"] {
            assert!(is_generated(&meta, key), "{key} provenance");
        }
        assert!(
            meta.get("secnumdepth").is_none(),
            "no number-depth, no secnumdepth"
        );
    }

    #[test]
    fn a_users_values_win_over_the_defaults() {
        let mut meta = meta_from_yaml(
            "colorlinks: false\nlinkcolor: red\npdf-engine: xelatex\ngraphics: false\n",
        );
        insert_tex_defaults(&mut meta);
        assert_eq!(
            meta.get("colorlinks").and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(
            meta.get("linkcolor")
                .and_then(|v| v.as_plain_text())
                .as_deref(),
            Some("red")
        );
        assert_eq!(
            meta.get("pdf-engine")
                .and_then(|v| v.as_plain_text())
                .as_deref(),
            Some("xelatex")
        );
        assert_eq!(meta.get("graphics").and_then(|v| v.as_bool()), Some(false));
        assert!(!is_generated(&meta, "pdf-engine"));
    }

    /// `pandoc.ts:1259-1277`: no link colors for a print class.
    #[test]
    fn a_book_class_gets_no_link_colors() {
        for class in ["book", "scrbook"] {
            let mut meta = meta_from_yaml(&format!("documentclass: {class}\n"));
            insert_tex_defaults(&mut meta);
            assert!(meta.get("colorlinks").is_none(), "{class}");
            assert!(meta.get("linkcolor").is_none(), "{class}");
            // The other defaults still apply.
            assert_eq!(meta.get("graphics").and_then(|v| v.as_bool()), Some(true));
        }
        let mut meta = meta_from_yaml("documentclass: article\n");
        insert_tex_defaults(&mut meta);
        assert_eq!(meta.get("colorlinks").and_then(|v| v.as_bool()), Some(true));
    }

    /// `defaults.ts:92-98`: `number-depth` becomes the `secnumdepth` template variable.
    #[test]
    fn number_depth_becomes_secnumdepth() {
        let mut meta = meta_from_yaml("number-depth: 2\n");
        insert_tex_defaults(&mut meta);
        assert_eq!(meta.get("secnumdepth").and_then(|v| v.as_int()), Some(2));
        // An explicit `secnumdepth` is the user's.
        let mut meta = meta_from_yaml("number-depth: 2\nsecnumdepth: 4\n");
        insert_tex_defaults(&mut meta);
        assert_eq!(meta.get("secnumdepth").and_then(|v| v.as_int()), Some(4));
    }

    /// Plan 7.2 (`pandoc.ts:1258`): beamer never gets `colorlinks` or `linkcolor`; the other
    /// defaults still apply.
    #[test]
    fn beamer_gets_no_link_colors() {
        let mut meta = meta_from_yaml("title: T\n");
        insert_beamer_defaults(&mut meta);
        assert!(meta.get("colorlinks").is_none());
        assert!(meta.get("linkcolor").is_none());
        assert_eq!(meta.get("graphics").and_then(|v| v.as_bool()), Some(true));
        assert!(meta.get("pdf-engine").is_some());
        let classoption = meta.get("classoption").and_then(|v| v.as_array());
        let items: Vec<_> = classoption
            .expect("classoption")
            .iter()
            .filter_map(|v| v.as_plain_text())
            .collect();
        assert_eq!(items, ["notheorems"]);
    }

    /// The user's `classoption` keeps `notheorems` alongside it, once; a user-listed
    /// `notheorems` is not duplicated.
    #[test]
    fn beamer_classoption_merges_with_the_users() {
        let items = |yaml: &str| -> Vec<String> {
            let mut meta = meta_from_yaml(yaml);
            insert_beamer_defaults(&mut meta);
            super::super::tex_koma::dedupe_classoption(&mut meta);
            meta.get("classoption")
                .and_then(|v| v.as_array())
                .unwrap()
                .iter()
                .filter_map(|v| v.as_plain_text())
                .collect()
        };
        assert_eq!(
            items("classoption: [aspectratio=169]\n"),
            ["notheorems", "aspectratio=169"]
        );
        assert_eq!(items("classoption: [notheorems]\n"), ["notheorems"]);
        assert_eq!(
            items("classoption: aspectratio=43\n"),
            ["notheorems", "aspectratio=43"]
        );
    }

    /// Quarto 1's `texSafeFilename` (`core/tex.ts`): the characters that give TeX trouble in a
    /// file name become `-`; everything else, including `.`, `_` and non-ASCII, is kept.
    #[test]
    fn tex_safe_filename_replaces_the_characters_tex_chokes_on() {
        assert_eq!(tex_safe_filename("my doc (v2)"), "my-doc--v2-");
        assert_eq!(
            tex_safe_filename("a<b>c|d:e&f;g#h?i*j'k\\l/m"),
            "a-b-c-d-e-f-g-h-i-j-k-l-m"
        );
        assert_eq!(tex_safe_filename("plain_name.v1"), "plain_name.v1");
        assert_eq!(tex_safe_filename("café"), "café");
    }

    /// The intermediate stem appends the format's variants and modifiers
    /// (`output-tex.ts:55-69`), so two renders of one source do not overwrite each other; an
    /// extension-style format name has none.
    #[test]
    fn the_stem_carries_the_format_variants() {
        let input = std::path::Path::new("/p/my doc.qmd");
        assert_eq!(tex_stem(input, "pdf"), "my-doc");
        assert_eq!(
            tex_stem(input, "pdf+smart-raw_html"),
            "my-doc+smart-raw_html"
        );
        // Plan 7.2: a beamer variant appears in the stem as a pdf variant does.
        assert_eq!(tex_stem(input, "beamer+smart"), "my-doc+smart");
        assert_eq!(tex_stem(input, "beamer"), "my-doc");
        assert_eq!(tex_stem(input, "acm-pdf"), "my-doc");
        assert_eq!(tex_stem(input, "pdfx"), "my-doc");
    }
}
