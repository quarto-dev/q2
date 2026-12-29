/*
 * stage/stages/language_resolve.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Resolve the document's localization term table (bd-llhlzd7p).
 */

//! Resolve the document's language term table and inject it into metadata.
//!
//! Runs immediately after [`MetadataMergeStage`](super::MetadataMergeStage),
//! which merges `lang` across project, directory, and document layers and
//! leaves the `language:` value of each layer in
//! [`StageContext::language_layers`]. The stage:
//!
//! 1. reads `lang` (BCP 47 tag, default `"en"`);
//! 2. stacks the term layers, lowest precedence first: the embedded
//!    `_language*.yml` catalog (subtag walk), the project-root
//!    `_language.yml` (+ `_language-<tag>.yml` siblings, projects only),
//!    and the user `language:` value of each metadata layer (inline map, or
//!    a path to a YAML file resolved against the file that declared it, +
//!    its `<stem>-<tag>.yml` siblings);
//!    then, on top, the `crossref.<type>-title` / `-prefix` options;
//! 3. injects the resolved table into `doc.ast.meta` at **`quarto.language`**
//!    as literal string scalars.
//!
//! `quarto.language` is the single transport for localized terms: templates
//! read `$quarto.language.<key>$` through the ordinary metadata→template
//! context walk, and AST transforms reconstruct the table with
//! [`LanguageTerms::from_meta`]. Only the `quarto.language` subtree is
//! reserved — the stage preserves any other user-set `quarto.*` keys.
//!
//! Design: `claude-notes/plans/2026-07-17-localization-i18n-design.md`.

use async_trait::async_trait;
use pampa::utils::diagnostic_collector::DiagnosticCollector;
use quarto_config::MergedConfig;
use quarto_error_reporting::DiagnosticMessageBuilder;
use quarto_pandoc_types::{ConfigMapEntry, ConfigValue, ConfigValueKind, MergeOp};
use quarto_source_map::{By, SourceInfo};
use yaml_rust2::Yaml;

use crate::language::{
    LanguageTerms, StructuredTermLayer, TermEntry, language_subtag_prefixes, parse_language_file,
    parse_term_file, resolve_language, structured_layer_from_config,
};
use crate::stage::{PipelineData, PipelineDataKind, PipelineError, PipelineStage, StageContext};

/// Resolve localized terms into `quarto.language` metadata.
pub struct LanguageResolveStage;

impl LanguageResolveStage {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LanguageResolveStage {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait(?Send)]
impl PipelineStage for LanguageResolveStage {
    fn name(&self) -> &str {
        "language-resolve"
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

        let lang = doc
            .ast
            .meta
            .get("lang")
            .and_then(|v| v.as_plain_text())
            .unwrap_or_else(|| "en".to_string());

        let mut collector = DiagnosticCollector::new();
        let mut layers: Vec<StructuredTermLayer> = Vec::new();

        // Project-root `_language.yml` auto-detection (projects only; Q1:
        // "alongside your _quarto.yml").
        if !ctx.project.is_single_file
            && let Some(layer) = project_root_layer(ctx, &lang, &mut collector)
        {
            layers.push(layer);
        }

        // User `language:` values: inline maps, or paths to YAML files.
        let values = std::mem::take(&mut ctx.language_layers);
        layers.extend(user_language_layers(
            ctx,
            &doc.source_context,
            &doc.path,
            &values,
            &lang,
            &mut collector,
        ));

        // `crossref.<type>-title` / `crossref.<type>-prefix` options: top
        // precedence, as in Quarto 1 where the crossref option overrides the
        // language default (GH #1317).
        if let Some(layer) = doc
            .ast
            .meta
            .get("crossref")
            .and_then(crossref_options_layer)
        {
            layers.push(layer);
        }

        let terms = resolve_language(&lang, &layers);
        inject_quarto_language(&mut doc.ast.meta, &terms);

        ctx.diagnostics.extend(collector.into_diagnostics());
        Ok(PipelineData::DocumentAst(doc))
    }
}

/// Turns the `language:` values of the metadata layers (lowest precedence
/// first) into term layers, so a key set in one layer replaces the same key of
/// a lower layer and the other keys stay (GH #1568).
///
/// Each file is a term layer of its own. Adjacent maps merge into one, with
/// the metadata merge rules, so a per-language value in one map still beats an
/// unrestricted value in another. A `!prefer` value, or one that is neither a
/// map nor a string (`language: null`), drops the lower layers.
fn user_language_layers(
    ctx: &StageContext,
    source_context: &quarto_source_map::SourceContext,
    doc_path: &std::path::Path,
    values: &[ConfigValue],
    lang: &str,
    collector: &mut DiagnosticCollector,
) -> Vec<StructuredTermLayer> {
    let is_map = |value: &ConfigValue| matches!(value.value, ConfigValueKind::Map(_));
    let start = values
        .iter()
        .rposition(|v| v.merge_op == MergeOp::Prefer || (!is_map(v) && v.as_plain_text().is_none()))
        .unwrap_or(0);

    let mut layers = Vec::new();
    for run in values[start..].chunk_by(|a, b| is_map(a) && is_map(b)) {
        if is_map(&run[0]) {
            if let Ok(merged) = MergedConfig::new(run.iter().collect()).materialize() {
                layers.push(structured_layer_from_config(&merged, collector));
            }
        } else {
            layers.extend(load_language_file(
                ctx,
                source_context,
                doc_path,
                &run[0],
                lang,
                collector,
            ));
        }
    }
    layers
}

/// Maps the `crossref:` options `<type>-title` and `<type>-prefix` to the
/// `crossref-<type>-title` / `crossref-<type>-prefix` terms. Non-string
/// values are skipped (schema validation reports them); a YAML empty string
/// (parsed as Null) is an empty term, so `fig-prefix: ""` suppresses the
/// prefix.
fn crossref_options_layer(crossref: &ConfigValue) -> Option<StructuredTermLayer> {
    let ConfigValueKind::Map(entries) = &crossref.value else {
        return None;
    };
    let mut layer = StructuredTermLayer::default();
    for entry in entries {
        if !(entry.key.ends_with("-title") || entry.key.ends_with("-prefix")) {
            continue;
        }
        let text = if matches!(
            entry.value.value,
            ConfigValueKind::Scalar {
                yaml: Yaml::Null,
                ..
            }
        ) {
            Some(String::new())
        } else {
            entry.value.as_plain_text()
        };
        if let Some(value) = text {
            layer.terms.insert(
                format!("crossref-{}", entry.key),
                TermEntry {
                    value,
                    source: entry.value.source_info.clone(),
                },
            );
        }
    }
    (!layer.terms.is_empty()).then_some(layer)
}

/// Loads the project-root `_language.yml` (plus `_language-<prefix>.yml`
/// siblings along the subtag walk of `lang`) as one structured layer.
fn project_root_layer(
    ctx: &StageContext,
    lang: &str,
    collector: &mut DiagnosticCollector,
) -> Option<StructuredTermLayer> {
    let base_path = ctx.project.dir.join("_language.yml");
    if !ctx.runtime.is_file(&base_path).unwrap_or(false) {
        return None;
    }
    let filename = base_path.to_string_lossy().to_string();
    let content = match ctx.runtime.file_read_string(&base_path) {
        Ok(content) => content,
        Err(e) => {
            collector.add(
                DiagnosticMessageBuilder::warning(format!("could not read {filename}: {e}"))
                    .build(),
            );
            return None;
        }
    };
    let mut layer = match parse_language_file(&content, &filename, collector) {
        Ok(layer) => layer,
        Err(e) => {
            collector.add(DiagnosticMessageBuilder::warning(e.to_string()).build());
            return None;
        }
    };
    add_sibling_sublayers(ctx, &base_path, lang, &mut layer, collector);
    Some(layer)
}

/// Adds the per-language siblings of a language file as sublayers: for
/// `<dir>/<stem>.<ext>`, each `<dir>/<stem>-<prefix>.<ext>` along the subtag
/// walk of `lang` (Q1: `_language-fr.yml` next to `_language.yml`). A sibling
/// that cannot be read or parsed is a warning and is skipped.
fn add_sibling_sublayers(
    ctx: &StageContext,
    base_path: &std::path::Path,
    lang: &str,
    layer: &mut StructuredTermLayer,
    collector: &mut DiagnosticCollector,
) {
    let (Some(dir), Some(stem)) = (base_path.parent(), base_path.file_stem()) else {
        return;
    };
    let stem = stem.to_string_lossy();
    let ext = base_path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for prefix in language_subtag_prefixes(lang) {
        let sibling = dir.join(format!("{stem}-{prefix}{ext}"));
        if !ctx.runtime.is_file(&sibling).unwrap_or(false) {
            continue;
        }
        let sibling_name = sibling.to_string_lossy().to_string();
        match ctx
            .runtime
            .file_read_string(&sibling)
            .map_err(|e| e.to_string())
            .and_then(|c| parse_term_file(&c, &sibling_name).map_err(|e| e.to_string()))
        {
            Ok(sublayer) => {
                layer.sublayers.insert(prefix, sublayer);
            }
            Err(e) => {
                collector.add(
                    DiagnosticMessageBuilder::warning(format!("could not use {sibling_name}: {e}"))
                        .build(),
                );
            }
        }
    }
}

/// Loads a user-specified `language: <file>.yml`, resolving the path against
/// the file that declared it (`crate::config_paths`; the document directory
/// when the value has no usable span), plus its `<stem>-<prefix>.yml`
/// siblings (see [`add_sibling_sublayers`]). Takes the value rather than its
/// string: an extension format's `language:` is a `Path` the metadata merge
/// has already rebased (GH #1716). A value that carries no string is ignored.
/// A missing or malformed file is an **error** diagnostic (the config asked
/// for a file that cannot be honored); resolution continues with the shipped
/// terms.
fn load_language_file(
    ctx: &StageContext,
    source_context: &quarto_source_map::SourceContext,
    doc_path: &std::path::Path,
    value: &ConfigValue,
    lang: &str,
    collector: &mut DiagnosticCollector,
) -> Option<StructuredTermLayer> {
    let path_str = value.as_plain_text()?;
    let declared_at = &value.source_info;
    let path_ctx = crate::config_paths::PathCtx::for_document(
        Some(source_context),
        &ctx.project.dir,
        doc_path,
    );
    let path = crate::config_paths::resolve_config_path(value, &path_ctx)?.file();
    let Some(path) = path.filter(|p| ctx.runtime.is_file(p).unwrap_or(false)) else {
        collector.add(
            DiagnosticMessageBuilder::error(format!(
                "specified `language` file does not exist: {path_str}"
            ))
            .add_hint("The path is relative to the file that declares it; a leading `/` means the project root.")
            .with_location(declared_at.clone())
            .build(),
        );
        return None;
    };
    let filename = path.to_string_lossy().to_string();
    let content = match ctx.runtime.file_read_string(&path) {
        Ok(content) => content,
        Err(e) => {
            collector.add(
                DiagnosticMessageBuilder::error(format!("could not read {filename}: {e}"))
                    .with_location(declared_at.clone())
                    .build(),
            );
            return None;
        }
    };
    match parse_language_file(&content, &filename, collector) {
        Ok(mut layer) => {
            add_sibling_sublayers(ctx, &path, lang, &mut layer, collector);
            Some(layer)
        }
        Err(e) => {
            collector.add(
                DiagnosticMessageBuilder::error(e.to_string())
                    .with_location(declared_at.clone())
                    .build(),
            );
            None
        }
    }
}

/// Injects the resolved table at `meta.quarto.language`, preserving any
/// other user-set `quarto.*` subkeys.
fn inject_quarto_language(meta: &mut ConfigValue, terms: &LanguageTerms) {
    let table = terms.to_config_value();
    let generated = || SourceInfo::generated(By::programmatic_config());

    let ConfigValueKind::Map(ref mut entries) = meta.value else {
        return;
    };
    let language_entry = |table: ConfigValue| ConfigMapEntry {
        key: "language".to_string(),
        key_source: generated(),
        value: table,
    };
    if let Some(quarto) = entries.iter_mut().find(|e| e.key == "quarto") {
        if let ConfigValueKind::Map(ref mut sub_entries) = quarto.value.value {
            sub_entries.retain(|e| e.key != "language");
            sub_entries.push(language_entry(table));
        } else {
            // A non-map `quarto:` value cannot host subkeys; replace it —
            // the subtree is reserved for Quarto-injected state.
            quarto.value = ConfigValue::new_map(vec![language_entry(table)], generated());
        }
    } else {
        entries.push(ConfigMapEntry {
            key: "quarto".to_string(),
            key_source: generated(),
            value: ConfigValue::new_map(vec![language_entry(table)], generated()),
        });
    }
}
