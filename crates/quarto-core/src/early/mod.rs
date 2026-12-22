/*
 * early/mod.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Reading settings before the pipeline runs: one view over the ordered
 * metadata layers, typed field declarations and one entry point.
 */

//! Early metadata: settings that must be known before the pipeline runs.
//!
//! [`EarlyMetadata`] owns the ordered metadata layers of
//! [`crate::metadata_layers`] (lowest precedence first, runtime layer last)
//! and answers [`EarlyMetadata::get`] for a declared [`Field`]. One
//! precedence rule applies to every field: layers are read highest first,
//! and within a layer `format.<key>.<path>` beats the top-level `<path>`.
//! What a `null` or an unparseable value means is the field's
//! [`NullPolicy`], never the lookup's.
//!
//! The view is wasm-pure and cheap (the hub calls it per keystroke). Callers
//! that pass the document's extension list (plan 3.2) also see the extension
//! format layer; `metadata-files` includes are layers of their own
//! (`crate::metadata_includes`), so this view and the merge stage agree on
//! them. Callers with no extension list (selection, record paths) read no
//! extension layer, by design.

use std::path::{Path, PathBuf};

use quarto_pandoc_types::ConfigValue;
use quarto_system_runtime::SystemRuntime;

use crate::extension::Extension;
use crate::metadata_layers::{
    DocumentLayer, LayerInputs, LayerKind, MetadataLayer, collect_metadata_layers,
    document_layer_from_content,
};
use crate::project::ProjectContext;

/// Where a document lives: the project that surrounds it and the runtime its
/// layers are read through.
#[derive(Clone, Copy)]
pub struct DocumentLocation<'a> {
    pub project: &'a ProjectContext,
    pub runtime: &'a dyn SystemRuntime,
    pub path: &'a Path,
}

/// What a `null` (or a value the parser rejects) means for a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NullPolicy {
    /// A value the parser rejects is skipped and a lower layer applies
    /// (the `output-ext` rule).
    FallThrough,
    /// The highest layer that has the key wins; a `null` there means "no
    /// value" and no lower layer is consulted (the record-sources rule).
    StopAtFirstSet,
}

/// Where a field is read within a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldScope {
    /// `format.<key>.<path>` first, then `<path>` at the top level.
    FormatScoped,
    /// `<path>` exactly as given (never under `format.<x>`).
    Unscoped,
}

/// A typed declaration of one early-read setting.
pub struct Field<T> {
    pub path: &'static [&'static str],
    pub scope: FieldScope,
    pub null: NullPolicy,
    pub parse: fn(&ConfigValue) -> Option<T>,
}

/// A looked-up value with the provenance of the layer that supplied it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved<T> {
    pub value: T,
    pub kind: LayerKind,
    pub source: Option<PathBuf>,
    pub base_dir: PathBuf,
}

/// A trimmed, non-empty string, if `value` is one.
fn parse_nonempty_string(value: &ConfigValue) -> Option<String> {
    value
        .as_plain_text()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `output-ext`: a free string; non-string and empty values fall through.
pub const OUTPUT_EXT: Field<String> = Field {
    path: &["output-ext"],
    scope: FieldScope::FormatScoped,
    null: NullPolicy::FallThrough,
    parse: parse_nonempty_string,
};

/// `execute: record-sources`: the raw value of the highest layer that sets it.
///
/// The value is kept as a [`ConfigValue`] because the reader
/// (`record::source_key`) reports a non-scalar value as an error rather than
/// ignoring it; a `null` means "the command default" and no lower layer is
/// consulted ([`NullPolicy::StopAtFirstSet`]).
pub const RECORD_SOURCES: Field<ConfigValue> = Field {
    path: &["execute", "record-sources"],
    scope: FieldScope::Unscoped,
    null: NullPolicy::StopAtFirstSet,
    parse: |value| Some(value.clone()),
};

/// `pdf-engine`: the engine name only (never the options, which merged metadata supplies).
/// The format default (`lualatex`) and the engine-resolution fallback (`pdflatex`) live in
/// [`crate::tex_dispatch`], not in the field.
pub const PDF_ENGINE: Field<String> = Field {
    path: &["pdf-engine"],
    scope: FieldScope::FormatScoped,
    null: NullPolicy::FallThrough,
    parse: parse_nonempty_string,
};

/// `latex-auto-mk`: `false` sends the PDF build to Pandoc (decision D15); anything that is
/// not a boolean falls through.
pub const LATEX_AUTO_MK: Field<bool> = Field {
    path: &["latex-auto-mk"],
    scope: FieldScope::FormatScoped,
    null: NullPolicy::FallThrough,
    parse: |value| value.as_bool(),
};

/// The ordered metadata layers, readable through declared [`Field`]s.
pub struct EarlyMetadata {
    layers: Vec<MetadataLayer>,
}

impl EarlyMetadata {
    /// The layers for a document. With a `location`, the full chain
    /// (extension contributions when `extensions` is given, project,
    /// `_metadata.yml` chain, document, runtime); with `None`, the
    /// document's front matter only (the hub with no project).
    ///
    /// `target_format` (with `extensions`) adds the extension's format layer for that
    /// target (`acme-html`, `acme-pdf`); selection and record callers pass `None`.
    ///
    /// `content` is the document source: its leading YAML front matter is
    /// the document layer, whatever is on disk.
    pub fn build(
        location: Option<DocumentLocation<'_>>,
        content: &str,
        extensions: Option<&[Extension]>,
        target_format: Option<&str>,
    ) -> Self {
        let Some(location) = location else {
            return Self::from_layers(vec![MetadataLayer {
                kind: LayerKind::Document,
                source: None,
                config: document_layer_from_content(content),
                base_dir: PathBuf::new(),
            }]);
        };
        let document_dir = location
            .path
            .parent()
            .map_or_else(|| location.project.dir.clone(), Path::to_path_buf);
        Self::from_layers(collect_metadata_layers(&LayerInputs {
            project: location.project,
            document_path: location.path,
            document_dir,
            document: DocumentLayer::Content(content),
            extensions,
            target_format,
            is_book: false,
            runtime: location.runtime,
        }))
    }

    /// The project-only view: the project layer and the runtime layer, no
    /// document and no `_metadata.yml` chain. For callers with no single
    /// document.
    pub fn for_project(project: &ProjectContext, runtime: &dyn SystemRuntime) -> Self {
        let layers = collect_metadata_layers(&LayerInputs {
            project,
            document_path: &project.dir,
            document_dir: project.dir.clone(),
            document: DocumentLayer::Content(""),
            extensions: None,
            target_format: None,
            is_book: false,
            runtime,
        })
        .into_iter()
        .filter(|l| matches!(l.kind, LayerKind::Project | LayerKind::Runtime))
        .collect();
        Self::from_layers(layers)
    }

    /// A view over layers the caller already collected (lowest first).
    pub fn from_layers(layers: Vec<MetadataLayer>) -> Self {
        Self { layers }
    }

    /// The ordered layers, lowest precedence first.
    pub fn layers(&self) -> &[MetadataLayer] {
        &self.layers
    }

    /// The value of `field`, with its layer's provenance.
    ///
    /// `format_key` is the resolved format key (`typst`, `pdf`, ...; never a
    /// file extension). A [`FieldScope::FormatScoped`] field read with `None`
    /// reads the top level only. `include_runtime: false` skips the runtime
    /// layer, for a reader that treats it as the host's.
    pub fn get<T>(
        &self,
        field: &Field<T>,
        format_key: Option<&str>,
        include_runtime: bool,
    ) -> Option<Resolved<T>> {
        // The merge stage flattens each layer on the full key for a derived target
        // (`foo-typst`, `latex+without`) and on the base format otherwise; so does this lookup.
        let base_key =
            format_key.map(|k| crate::extension::discover::parse_format_descriptor(k).base_format);
        let keys = format_key
            .zip(base_key.as_deref())
            .map(|(target, base)| (target, crate::format::flatten_base_format(target, base)));
        for layer in self.layers.iter().rev() {
            if !include_runtime && layer.kind == LayerKind::Runtime {
                continue;
            }
            let mut candidates: Vec<&ConfigValue> = Vec::with_capacity(2);
            if field.scope == FieldScope::FormatScoped
                && let Some((target, base)) = keys
            {
                let key = crate::format::format_key_for_layer(base, target);
                let mut path = vec!["format", key];
                path.extend_from_slice(field.path);
                candidates.extend(layer.config.get_path(&path));
            }
            candidates.extend(layer.config.get_path(field.path));
            for value in candidates {
                let parsed = match field.null {
                    NullPolicy::FallThrough => (field.parse)(value),
                    NullPolicy::StopAtFirstSet => {
                        let parsed = if value.is_null() {
                            None
                        } else {
                            (field.parse)(value)
                        };
                        // Set at this layer: the answer, even when it is "no value".
                        return parsed.map(|value| resolved(value, layer));
                    }
                };
                if let Some(value) = parsed {
                    return Some(resolved(value, layer));
                }
            }
        }
        None
    }
}

fn resolved<T>(value: T, layer: &MetadataLayer) -> Resolved<T> {
    Resolved {
        value,
        kind: layer.kind,
        source: layer.source.clone(),
        base_dir: layer.base_dir.clone(),
    }
}

/// Every declared field's early value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EarlySettings {
    pub output_ext: Option<String>,
    /// The `pdf-engine` name, as written (validated by [`crate::tex_dispatch`]).
    pub pdf_engine: Option<String>,
    /// The `latex-auto-mk` switch.
    pub latex_auto_mk: Option<bool>,
}

/// Read every declared field for a document, with the runtime layer
/// included. `requested` is the format key and doubles as the target format of the
/// extension layer; `extensions` is the optional per-document extension list (D12, strand
/// `bd-zgj7nfuv`): with it, an extension format's `output-ext`, `pdf-engine` and
/// `latex-auto-mk` take effect, below the project and the document.
pub fn resolve(
    location: Option<DocumentLocation<'_>>,
    content: &str,
    requested: Option<&str>,
    extensions: Option<&[Extension]>,
) -> EarlySettings {
    let view = EarlyMetadata::build(location, content, extensions, extensions.and(requested));
    EarlySettings {
        output_ext: view.get(&OUTPUT_EXT, requested, true).map(|r| r.value),
        pdf_engine: view.get(&PDF_ENGINE, requested, true).map(|r| r.value),
        latex_auto_mk: view.get(&LATEX_AUTO_MK, requested, true).map(|r| r.value),
    }
}

/// [`resolve`] for a host that has not discovered extensions: discovers the document's own
/// (from its directory up to the project root, as the render does) and reads the early fields
/// against them. The wasm entries and the pandoc request builder use it, so the format they
/// resolve carries an extension format's `output-ext`, `pdf-engine` and `latex-auto-mk`.
pub fn resolve_discovering(
    project: &ProjectContext,
    runtime: &dyn SystemRuntime,
    path: &Path,
    content: &str,
    format_key: &str,
) -> EarlySettings {
    let discovered = crate::extension::discover_document_extensions(path, project, runtime);
    resolve(
        Some(DocumentLocation {
            project,
            runtime,
            path,
        }),
        content,
        Some(format_key),
        Some(&discovered.extensions),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata_layers::test_runtime::MetaRuntime;
    use serde_json::json;
    use tempfile::TempDir;

    fn write(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    /// A layer whose config is `yaml` (document-metadata interpretation).
    fn layer(kind: LayerKind, yaml: &str, src: &str) -> MetadataLayer {
        MetadataLayer {
            kind,
            source: Some(PathBuf::from(src)),
            config: document_layer_from_content(&format!("---\n{yaml}\n---\n")),
            base_dir: PathBuf::from(format!("{src}.dir")),
        }
    }

    fn str_field(
        scope: FieldScope,
        null: NullPolicy,
        path: &'static [&'static str],
    ) -> Field<String> {
        Field {
            path,
            scope,
            null,
            parse: parse_nonempty_string,
        }
    }

    fn get_ext(layers: Vec<MetadataLayer>, key: Option<&str>, rt: bool) -> Option<String> {
        EarlyMetadata::from_layers(layers)
            .get(&OUTPUT_EXT, key, rt)
            .map(|r| r.value)
    }

    // ---- get: precedence ------------------------------------------------

    #[test]
    fn format_scoped_beats_top_level_within_a_layer() {
        let l = layer(
            LayerKind::Document,
            "output-ext: top\nformat:\n  typst:\n    output-ext: fmt",
            "doc",
        );
        assert_eq!(
            get_ext(vec![l], Some("typst"), true).as_deref(),
            Some("fmt")
        );
    }

    #[test]
    fn format_scoped_read_without_key_reads_top_level_only() {
        let l = layer(
            LayerKind::Document,
            "output-ext: top\nformat:\n  typst:\n    output-ext: fmt",
            "doc",
        );
        assert_eq!(get_ext(vec![l], None, true).as_deref(), Some("top"));
    }

    // GH #1630: the merge stage's key rule (`format::format_key_for_layer`), shared here.
    #[test]
    fn an_extension_format_reads_its_own_key() {
        let l = layer(
            LayerKind::Document,
            "format:\n  foo-typst:\n    output-ext: own",
            "doc",
        );
        assert_eq!(
            get_ext(vec![l], Some("foo-typst"), true).as_deref(),
            Some("own")
        );
    }

    #[test]
    fn a_declared_extension_format_ignores_the_base_key() {
        let l = layer(
            LayerKind::Document,
            "format:\n  foo-typst: default\n  typst:\n    output-ext: base",
            "doc",
        );
        assert_eq!(get_ext(vec![l], Some("foo-typst"), true), None);
    }

    #[test]
    fn an_undeclared_extension_format_ignores_the_base_key() {
        let l = layer(
            LayerKind::Project,
            "format:\n  typst:\n    output-ext: base",
            "proj",
        );
        assert_eq!(get_ext(vec![l], Some("foo-typst"), true), None);
    }

    #[test]
    fn other_formats_scope_is_ignored() {
        let l = layer(
            LayerKind::Document,
            "format:\n  html:\n    output-ext: fmt",
            "doc",
        );
        assert_eq!(get_ext(vec![l], Some("typst"), true), None);
    }

    #[test]
    fn higher_layer_beats_lower_even_when_lower_is_format_scoped() {
        let low = layer(
            LayerKind::Project,
            "format:\n  typst:\n    output-ext: proj-fmt",
            "proj",
        );
        let high = layer(LayerKind::Document, "output-ext: doc-top", "doc");
        assert_eq!(
            get_ext(vec![low, high], Some("typst"), true).as_deref(),
            Some("doc-top")
        );
    }

    #[test]
    fn include_runtime_false_skips_the_runtime_layer() {
        let doc = layer(LayerKind::Document, "output-ext: doc", "doc");
        let rt = layer(LayerKind::Runtime, "output-ext: rt", "rt");
        let both = || vec![doc.clone(), rt.clone()];
        assert_eq!(get_ext(both(), None, true).as_deref(), Some("rt"));
        assert_eq!(get_ext(both(), None, false).as_deref(), Some("doc"));
    }

    #[test]
    fn result_carries_layer_provenance() {
        let l = layer(LayerKind::Directory, "output-ext: d", "sub/_metadata.yml");
        let r = EarlyMetadata::from_layers(vec![l])
            .get(&OUTPUT_EXT, None, true)
            .unwrap();
        assert_eq!(r.value, "d");
        assert_eq!(r.kind, LayerKind::Directory);
        assert_eq!(r.source, Some(PathBuf::from("sub/_metadata.yml")));
        assert_eq!(r.base_dir, PathBuf::from("sub/_metadata.yml.dir"));
    }

    #[test]
    fn unscoped_field_is_read_exactly_as_given() {
        let f = str_field(
            FieldScope::Unscoped,
            NullPolicy::FallThrough,
            &["book-scope"],
        );
        let l = layer(
            LayerKind::Project,
            "format:\n  typst:\n    book-scope: wrong\nbook-scope: right",
            "p",
        );
        let m = EarlyMetadata::from_layers(vec![l]);
        assert_eq!(m.get(&f, Some("typst"), true).unwrap().value, "right");
        let nested = str_field(
            FieldScope::Unscoped,
            NullPolicy::FallThrough,
            &["execute", "record-sources"],
        );
        let l = layer(
            LayerKind::Project,
            "execute:\n  record-sources: yes-please",
            "p",
        );
        let m = EarlyMetadata::from_layers(vec![l]);
        assert_eq!(m.get(&nested, None, true).unwrap().value, "yes-please");
    }

    // ---- null policies --------------------------------------------------

    #[test]
    fn fall_through_skips_null_empty_and_non_string() {
        let low = layer(LayerKind::Project, "output-ext: low", "p");
        for bad in [
            "output-ext: null",
            "output-ext: ''",
            "output-ext: [a]",
            "output-ext: 5",
        ] {
            let high = layer(LayerKind::Document, bad, "d");
            assert_eq!(
                get_ext(vec![low.clone(), high], None, true).as_deref(),
                Some("low"),
                "{bad}"
            );
        }
    }

    #[test]
    fn stop_at_first_set_stops_on_null() {
        let f = str_field(
            FieldScope::Unscoped,
            NullPolicy::StopAtFirstSet,
            &["execute", "record-sources"],
        );
        let low = layer(LayerKind::Project, "execute:\n  record-sources: low", "p");
        let high = layer(LayerKind::Document, "execute:\n  record-sources: null", "d");
        let m = EarlyMetadata::from_layers(vec![low.clone(), high]);
        assert_eq!(
            m.get(&f, None, true),
            None,
            "null at the top means no value"
        );
        let high = layer(LayerKind::Document, "execute:\n  record-sources: top", "d");
        let m = EarlyMetadata::from_layers(vec![low.clone(), high]);
        assert_eq!(m.get(&f, None, true).unwrap().value, "top");
        // A layer that does not set the key is transparent.
        let silent = layer(LayerKind::Document, "title: x", "d");
        let m = EarlyMetadata::from_layers(vec![low, silent]);
        assert_eq!(m.get(&f, None, true).unwrap().value, "low");
    }

    // ---- base-format mapping -------------------------------------------

    #[test]
    fn base_format_mapping_is_one_function() {
        use crate::format::flatten_base_format;
        assert_eq!(flatten_base_format("q2-slides", "html"), "revealjs");
        assert_eq!(flatten_base_format("revealjs", "revealjs"), "revealjs");
        assert_eq!(flatten_base_format("typst", "typst"), "typst");
        assert_eq!(flatten_base_format("acm-html", "html"), "html");
        // The early lookup applies it: the preview pseudo-format reads
        // `format.revealjs.*`, exactly what the merge stage flattens on.
        let l = layer(
            LayerKind::Document,
            "format:\n  revealjs:\n    output-ext: deck",
            "d",
        );
        assert_eq!(
            get_ext(vec![l], Some("q2-slides"), true).as_deref(),
            Some("deck")
        );
    }

    // ---- build / entry point -------------------------------------------

    const PROJECT: &str = "project:\n  type: default\n";

    struct Fixture {
        _tmp: TempDir,
        root: PathBuf,
        doc: PathBuf,
        runtime: MetaRuntime,
        runtime_metadata: Option<serde_json::Value>,
        project: ProjectContext,
    }

    fn fixture(
        files: &[(&str, &str)],
        content: &str,
        runtime_metadata: Option<serde_json::Value>,
    ) -> Fixture {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for (name, body) in files {
            write(&root.join(name), body);
        }
        let doc = root.join("sub/doc.qmd");
        write(&doc, content);
        let runtime = MetaRuntime::new(runtime_metadata.clone());
        let project = ProjectContext::discover_with_profile(&root, &runtime, None).unwrap();
        Fixture {
            _tmp: tmp,
            root,
            doc,
            runtime,
            runtime_metadata,
            project,
        }
    }

    impl Fixture {
        fn location(&self) -> DocumentLocation<'_> {
            DocumentLocation {
                project: &self.project,
                runtime: &self.runtime,
                path: &self.doc,
            }
        }
    }

    #[test]
    fn build_orders_layers_lowest_first_with_runtime_last() {
        let f = fixture(
            &[
                ("_quarto.yml", PROJECT),
                ("sub/_metadata.yml", "output-ext: dir\n"),
            ],
            "---\noutput-ext: doc\n---\n",
            Some(json!({"output-ext": "rt"})),
        );
        let m = EarlyMetadata::build(
            Some(f.location()),
            "---\noutput-ext: doc\n---\n",
            None,
            None,
        );
        let kinds: Vec<_> = m.layers().iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [
                LayerKind::Project,
                LayerKind::Directory,
                LayerKind::Document,
                LayerKind::Runtime
            ]
        );
        assert_eq!(m.get(&OUTPUT_EXT, None, true).unwrap().value, "rt");
        assert_eq!(m.get(&OUTPUT_EXT, None, false).unwrap().value, "doc");
    }

    #[test]
    fn build_without_location_reads_front_matter_only() {
        let m = EarlyMetadata::build(None, "---\noutput-ext: doc\n---\n", None, None);
        assert_eq!(m.layers().len(), 1);
        assert_eq!(m.layers()[0].kind, LayerKind::Document);
        assert_eq!(m.get(&OUTPUT_EXT, None, true).unwrap().value, "doc");
    }

    #[test]
    fn for_project_has_project_and_runtime_layers_only() {
        let f = fixture(
            &[
                (
                    "_quarto.yml",
                    "project:\n  type: default\noutput-ext: proj\n",
                ),
                ("sub/_metadata.yml", "output-ext: dir\n"),
            ],
            "---\noutput-ext: doc\n---\n",
            Some(json!({"title": "rt"})),
        );
        let m = EarlyMetadata::for_project(&f.project, &f.runtime);
        let kinds: Vec<_> = m.layers().iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [LayerKind::Project, LayerKind::Runtime]);
        assert_eq!(m.get(&OUTPUT_EXT, None, true).unwrap().value, "proj");
    }

    #[test]
    fn resolve_returns_every_declared_field() {
        let f = fixture(&[("_quarto.yml", PROJECT)], "", None);
        let content = "---\nformat:\n  typst:\n    output-ext: typ\n---\n";
        let s = resolve(Some(f.location()), content, Some("typst"), None);
        assert_eq!(s.output_ext.as_deref(), Some("typ"));
        let s = resolve(None, content, Some("typst"), None);
        assert_eq!(s.output_ext.as_deref(), Some("typ"));
        let s = resolve(None, content, Some("html"), None);
        assert_eq!(s.output_ext, None);
        let s = resolve(None, content, None, None);
        assert_eq!(s.output_ext, None);
    }

    // ---- parity with MetadataMergeStage --------------------------------

    use crate::format::Format;
    use crate::project::DocumentInfo;
    use crate::stage::stages::MetadataMergeStage;
    use crate::stage::{DocumentAst, PipelineData, PipelineStage, StageContext};
    use quarto_pandoc_types::pandoc::Pandoc;
    use quarto_source_map::SourceContext;
    use std::sync::Arc;

    /// What `MetadataMergeStage` leaves at `output-ext` for `content`.
    fn merged_output_ext(f: &Fixture, content: &str, format: &str) -> Option<String> {
        let format = Format::resolve(format, &crate::early::EarlySettings::default()).unwrap();
        let rt: Arc<dyn SystemRuntime> = Arc::new(MetaRuntime::new(f.runtime_metadata.clone()));
        let doc = DocumentInfo::from_path(&f.doc);
        let mut ctx = StageContext::new(rt, format, f.project.clone(), doc).unwrap();
        let doc_ast = DocumentAst {
            path: f.doc.clone(),
            ast: Pandoc {
                meta: document_layer_from_content(content),
                ..Default::default()
            },
            ast_context: pampa::pandoc::ASTContext::default(),
            source_context: SourceContext::new(),
            warnings: vec![],
            recorded_includes: Vec::new(),
            derived_listing: Default::default(),
            authored_meta: None,
        };
        let out = pollster::block_on(
            MetadataMergeStage::new().run(PipelineData::DocumentAst(doc_ast), &mut ctx),
        )
        .unwrap()
        .into_document_ast()
        .unwrap();
        out.ast
            .meta
            .get("output-ext")
            .and_then(ConfigValue::as_plain_text)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    #[test]
    fn parity_output_ext_matches_the_merge_stage() {
        let project = "project:\n  type: default\noutput-ext: proj\nformat:\n  typst:\n    output-ext: proj-typ\n  revealjs:\n    output-ext: proj-deck\n";
        let docs = [
            "",
            "---\noutput-ext: top\n---\n",
            "---\noutput-ext: top\nformat:\n  typst:\n    output-ext: fmt\n---\n",
        ];
        for format in ["typst", "html", "revealjs", "q2-slides"] {
            for doc in docs {
                let f = fixture(
                    &[
                        ("_quarto.yml", project),
                        ("sub/_metadata.yml", "title: dir\n"),
                    ],
                    doc,
                    None,
                );
                let key = Format::resolve(format, &crate::early::EarlySettings::default())
                    .unwrap()
                    .target_format;
                let early = resolve(Some(f.location()), doc, Some(&key), None).output_ext;
                assert_eq!(
                    early,
                    merged_output_ext(&f, doc, format),
                    "format {format}, doc {doc:?}"
                );
            }
        }
    }

    /// Documented exception: a value the field's parser rejects. The stage
    /// keeps the highest layer's raw value; the early lookup falls through
    /// to a lower layer (the `output-ext` rule, `NullPolicy::FallThrough`).
    #[test]
    fn parity_exception_unparseable_values_fall_through() {
        let project = "project:\n  type: default\noutput-ext: proj\n";
        for doc in ["---\noutput-ext: 5\n---\n", "---\noutput-ext: ''\n---\n"] {
            let f = fixture(&[("_quarto.yml", project)], doc, None);
            let early = resolve(Some(f.location()), doc, Some("typst"), None).output_ext;
            assert_eq!(early.as_deref(), Some("proj"), "{doc:?}");
            assert_ne!(merged_output_ext(&f, doc, "typst"), early, "{doc:?}");
        }
    }

    /// `metadata-files` includes are layers (plan 3.2), so early resolution sees them as the
    /// merge stage does.
    #[test]
    fn parity_metadata_files_includes() {
        let doc = "---\nmetadata-files:\n  - extra.yml\n---\n";
        let f = fixture(
            &[
                ("_quarto.yml", PROJECT),
                ("sub/extra.yml", "output-ext: inc\n"),
            ],
            doc,
            None,
        );
        let early = resolve(Some(f.location()), doc, Some("typst"), None).output_ext;
        assert_eq!(early.as_deref(), Some("inc"));
        assert_eq!(merged_output_ext(&f, doc, "typst"), early);
        let _ = &f.root;
    }
}
