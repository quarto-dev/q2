/*
 * citeproc_filter.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Built-in citeproc filter for citation processing.
 *
 * This filter processes citations in the document using quarto-citeproc,
 * replacing Cite inlines with rendered citation text and optionally
 * appending a bibliography section.
 */

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use biblatex::{Bibliography, ChunksExt, DateValue, EntryType, PermissiveType};
use quarto_citeproc::output::{Output, QuoteConfig, Tag, move_punctuation_inside_quotes};
use quarto_citeproc::{Citation, CitationItem, Processor, Reference};
use quarto_csl::StyleClass;
use quarto_csl::parse_csl;
use quarto_error_reporting::{DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_system_runtime::SystemRuntime;
use serde::{Deserialize, Serialize};

use crate::pandoc::ast_context::ASTContext;
use crate::pandoc::{Block, Div, Header, Inline, Inlines, Pandoc};
use crate::unified_filter::CiteprocFilterError;
use quarto_pandoc_types::custom::Slot;
use quarto_pandoc_types::{ConfigMapEntry, ConfigValue, ConfigValueKind};

/// Default CSL style (Chicago Manual of Style, author-date format).
const DEFAULT_CSL_STYLE: &str = include_str!("../resources/csl/chicago-author-date.csl");

/// Configuration for the citeproc filter, extracted from document metadata.
#[derive(Debug)]
pub struct CiteprocConfig {
    /// Path to CSL style file.
    pub csl: Option<String>,
    /// Paths to bibliography files (CSL-JSON format).
    pub bibliography: Vec<String>,
    /// Inline references from document metadata.
    pub references: Vec<Reference>,
    /// Document language for locale selection.
    pub lang: Option<String>,
    /// Whether to wrap citations in hyperlinks to bibliography.
    pub link_citations: bool,
    /// Whether to add URLs/DOIs as links in bibliography.
    pub link_bibliography: bool,
    /// Reference IDs to include in bibliography without citing.
    pub nocite: Vec<String>,
    /// Whether to suppress bibliography output.
    pub suppress_bibliography: bool,
}

impl Default for CiteprocConfig {
    fn default() -> Self {
        Self {
            csl: None,
            bibliography: Vec::new(),
            references: Vec::new(),
            lang: None,
            link_citations: false,
            link_bibliography: true, // Default to true (Pandoc's behavior)
            nocite: Vec::new(),
            suppress_bibliography: false,
        }
    }
}

/// One chapter's harvested citation manifest (book-projects P6): the
/// reference ids this chapter actually cited (deduplicated, in first-cited
/// order) plus the full [`Reference`] objects for those ids, so a later
/// project-wide merge can build one bibliography without re-loading any
/// chapter's bibliography files. Captured alongside a chapter's own
/// unchanged per-chapter citeproc pass — see
/// `claude-notes/plans/2026-09-21-book-projects-P6-bibliography.md`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChapterCitationManifest {
    /// Cited reference ids, deduplicated, in first-cited-in-this-chapter
    /// order.
    pub cited_ids: Vec<String>,
    /// The full `Reference` for each id in `cited_ids` (same order).
    pub references: Vec<Reference>,
}

/// Apply the citeproc filter to a document.
///
/// This is the main entry point for citation processing. It:
/// 1. Extracts configuration from document metadata
/// 2. Loads the CSL style and bibliography references
/// 3. Processes all Cite inlines in the document
/// 4. Appends a bibliography section (unless suppressed), headed by
///    `reference-section-title` for formats Pandoc writes
///
/// `base_dir` is the directory relative `bibliography`/`csl` declarations
/// resolve against (bd-oqoozmtr): the caller must pass the *declaration
/// site's* directory — the document's own directory for a single-file
/// render, the merged document's anchor directory for a book. Resolving
/// against the process CWD here (the historical behavior) broke any render
/// whose CWD wasn't the declaration site.
///
/// The fourth element of the return tuple is book-projects P6's per-chapter
/// [`ChapterCitationManifest`] — `Some` whenever this chapter actually cited
/// at least one reference (regardless of `suppress_bibliography`, which only
/// gates the bibliography *block*, not citation resolution), `None` when
/// citeproc did not run at all (no bibliography/references configured) or
/// ran but resolved no citations. Non-book callers may ignore it.
///
/// The bibliography and CSL files are read through `runtime`, never
/// `std::fs`: on `wasm32-unknown-unknown` `std::fs` is an unsupported stub, so
/// reading through the runtime is what makes citeproc work against the
/// browser's VFS.
pub fn apply_citeproc_filter(
    pandoc: Pandoc,
    context: ASTContext,
    target_format: &str,
    base_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Result<
    (
        Pandoc,
        ASTContext,
        Vec<DiagnosticMessage>,
        Option<ChapterCitationManifest>,
    ),
    CiteprocFilterError,
> {
    apply_citeproc_filter_with(pandoc, context, target_format, false, base_dir, runtime)
}

/// [`apply_citeproc_filter`] with the caller's say on whether each resolved `Cite`
/// node survives. `keep_cite_nodes` forces it on for a target whose later handlers need
/// the nodes (the TeX family's margin citations: the vendored `layout/cites.lua` marks
/// each `Cite` with a margin placeholder, and Pandoc's LaTeX writer prints the node's
/// content, the rendered citation). `false` leaves the decision to `target_format`.
pub fn apply_citeproc_filter_with(
    pandoc: Pandoc,
    context: ASTContext,
    target_format: &str,
    keep_cite_nodes: bool,
    base_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Result<
    (
        Pandoc,
        ASTContext,
        Vec<DiagnosticMessage>,
        Option<ChapterCitationManifest>,
    ),
    CiteprocFilterError,
> {
    // Extract configuration from document metadata
    let config = extract_config(&pandoc);

    // If no bibliography or references are specified, pass through unchanged
    if config.bibliography.is_empty() && config.references.is_empty() {
        return Ok((pandoc, context, vec![], None));
    }

    // Load CSL style
    let style = load_csl_style(&config, base_dir, runtime)?;

    // Create processor. The document `lang` overrides the style's
    // `default-locale`, as in Pandoc and Quarto 1 (issue #1110).
    let mut processor = Processor::with_lang(style, config.lang.as_deref());
    processor.link_bibliography = config.link_bibliography;

    // Collect all citations from the document
    let mut citations = collect_citations(&pandoc);
    split_locators(&mut citations, &processor);

    // Only references the document cites or names in `nocite` reach the
    // processor, and so the bibliography (issue #1109).
    let scope = BibliographyScope::of(&pandoc, &citations, &config);

    // Inline references from metadata first, then the bibliography files.
    let mut loaded: Vec<Reference> = config
        .references
        .iter()
        .filter(|r| scope.includes(&r.id))
        .cloned()
        .collect();
    for bib_path in &config.bibliography {
        let references = load_bibliography(bib_path, base_dir, runtime, config.lang.as_deref())?;
        loaded.extend(references.into_iter().filter(|r| scope.includes(&r.id)));
    }
    let loaded_ids: Vec<String> = loaded.iter().map(|r| r.id.clone()).collect();
    processor.add_references(loaded);

    // book-projects P6: harvest the cited ids (deduplicated, first-cited
    // order) and their full References before disambiguation mutates the
    // processor further — `get_reference` only needs what `add_references`
    // already installed above.
    let mut cited_ids: Vec<String> = Vec::new();
    for citation in &citations {
        for item in &citation.items {
            if !cited_ids.contains(&item.id) {
                cited_ids.push(item.id.clone());
            }
        }
    }
    let citation_manifest = if cited_ids.is_empty() {
        None
    } else {
        Some(ChapterCitationManifest {
            references: cited_ids
                .iter()
                .filter_map(|id| processor.get_reference(id).cloned())
                .collect(),
            cited_ids,
        })
    };

    // A cited key no reference defines renders as `**key?**` (see
    // `quarto_citeproc`'s `unknown_item_output`) and warns once, at its
    // first citation, as in Pandoc (issue #1111).
    let unknown: HashSet<String> = citations
        .iter()
        .flat_map(|c| c.items.iter())
        .filter(|item| processor.get_reference(&item.id).is_none())
        .map(|item| item.id.clone())
        .collect();
    let diagnostics = if unknown.is_empty() {
        vec![]
    } else {
        unknown_key_warnings(&pandoc.blocks, &unknown)
    };

    // Process citations with disambiguation, keeping the Output AST so
    // the rendered text keeps its formatting and its per-item structure.
    let outputs = processor
        .process_citations_with_disambiguation_to_outputs(&citations)
        .map_err(|e| CiteprocFilterError::ProcessingError(e.to_string()))?;
    // `link-citations` applies to in-text (author-date, numeric) styles
    // only, as in Pandoc.
    let link_citations = config.link_citations && processor.style.class != StyleClass::Note;
    let quotes = processor.get_quote_config();
    let punctuation_in_quote = processor.punctuation_in_quote();
    let rendered = RenderedCitations {
        content: outputs
            .into_iter()
            .map(|output| render_citation(output, link_citations, punctuation_in_quote, &quotes))
            .collect(),
        keep_cite_nodes: keep_cite_nodes || keeps_resolved_cite_nodes(target_format),
    };

    // Number the uncited (`nocite`) references after the cited ones, in
    // load order, as Pandoc's citeproc does; numeric styles would otherwise
    // print them without a number.
    // `get_initial_citation_number` is a no-op for an already-numbered
    // (cited) id.
    for id in &loaded_ids {
        processor.get_initial_citation_number(id);
    }

    // Transform the document, filling each Cite with its rendered content
    let mut pandoc = pandoc;
    let mut citation_index = 0;
    transform_blocks(&mut pandoc.blocks, &rendered, &mut citation_index);

    // Generate bibliography if not suppressed
    if !config.suppress_bibliography {
        let bib_blocks = generate_bibliography(&mut processor)?;
        if !bib_blocks.is_empty() {
            if !is_native_html_target(target_format) && !contains_refs_div(&pandoc.blocks) {
                pandoc
                    .blocks
                    .extend(reference_section_heading(&pandoc.meta));
            }
            insert_bibliography(&mut pandoc.blocks, bib_blocks);
            if style_has_hanging_indent(&processor) {
                mark_hanging_indent(&mut pandoc.blocks);
            }
        }
    }

    Ok((pandoc, context, diagnostics, citation_manifest))
}

/// A reference returned by [`document_references`].
pub struct DocumentReference {
    pub reference: Reference,
    /// Whether the entry comes from a BibTeX file. Pandoc names some
    /// variables differently for those (issue #1722).
    pub from_bibtex: bool,
}

/// The references a document defines and uses, as Pandoc's
/// `pandoc.utils.references` returns them (bd-5k0yprom, issue #1407):
/// those cited anywhere in the document or named in `nocite` (`@*` admits
/// all, the same [`BibliographyScope`] citeproc uses), from the
/// `bibliography` files in order and then from inline `references:`.
///
/// `bibliography` paths resolve against `base_dir` and are read through
/// `runtime`. A file that cannot be read or parsed is an error, as in
/// Pandoc.
pub fn document_references(
    pandoc: &Pandoc,
    base_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Result<Vec<DocumentReference>, CiteprocFilterError> {
    let config = extract_config(pandoc);
    if config.bibliography.is_empty() && config.references.is_empty() {
        return Ok(Vec::new());
    }
    let citations = collect_citations(pandoc);
    let scope = BibliographyScope::of(pandoc, &citations, &config);
    let mut references = Vec::new();
    for bib_path in &config.bibliography {
        let loaded = load_bibliography(bib_path, base_dir, runtime, config.lang.as_deref())?;
        let from_bibtex = has_bibtex_extension(Path::new(bib_path));
        references.extend(
            loaded
                .into_iter()
                .filter(|r| scope.includes(&r.id))
                .map(|reference| DocumentReference {
                    reference,
                    from_bibtex,
                }),
        );
    }
    references.extend(
        config
            .references
            .into_iter()
            .filter(|r| scope.includes(&r.id))
            .map(|reference| DocumentReference {
                reference,
                from_bibtex: false,
            }),
    );
    Ok(references)
}

/// The warning for a citation key no reference defines (`Q-23-2`, issue
/// #1111), at the key's span in the source when there is one.
///
/// Pandoc's citeproc warns (`citation X not found`) rather than failing
/// the render, and so does Q2. The citation renders as `**X?**`.
pub fn unknown_citation_key_warning(
    id: &str,
    location: Option<&quarto_source_map::SourceInfo>,
) -> DiagnosticMessage {
    let mut builder = DiagnosticMessageBuilder::warning("Citation Key Not Found")
        .with_code("Q-23-2")
        .problem(format!(
            "No reference has the citation key `{id}`, so the citation renders as `{id}?`."
        ))
        .add_hint(
            "Check the key for a typo, or add the reference to a file listed in \
             `bibliography` (or to `references`).",
        );
    if let Some(location) = location {
        builder = builder.with_location(location.clone());
    }
    builder.build()
}

/// The span to report a citation item at: the key itself, else the whole
/// citation (a `Cite` a filter built may have no key span).
fn citation_key_location<'a>(
    citation: &'a crate::pandoc::Citation,
    cite: &'a crate::pandoc::Cite,
) -> &'a quarto_source_map::SourceInfo {
    citation.id_source.as_ref().unwrap_or(&cite.source_info)
}

/// One [`unknown_citation_key_warning`] per id in `unknown`, at its first
/// citation in `blocks`, in document order.
///
/// Walks a copy of `blocks`, so callers only reach for it once they know
/// some key is unknown; a document whose keys all resolve pays nothing.
fn unknown_key_warnings(blocks: &[Block], unknown: &HashSet<String>) -> Vec<DiagnosticMessage> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut warnings = Vec::new();
    let mut filter = crate::filters::Filter::new().with_cite(|cite, _ctx| {
        for citation in &cite.citations {
            if unknown.contains(&citation.id) && seen.insert(citation.id.clone()) {
                warnings.push(unknown_citation_key_warning(
                    &citation.id,
                    Some(citation_key_location(citation, &cite)),
                ));
            }
        }
        crate::filters::FilterReturn::Unchanged(cite)
    });
    let mut ctx = crate::filter_context::FilterContext::new();
    crate::filters::topdown_traverse_blocks(blocks.to_vec(), &mut filter, &mut ctx);
    drop(filter);
    warnings
}

/// Check every citation key against the document's references when Q2's
/// citeproc does not run because the output format resolves citations
/// itself (Typst's `#bibliography`, the default for `typst`).
///
/// Typst fails the whole compile on an unknown key and points at the
/// generated `.typ` (issue #1111). Here each unknown key instead gets a
/// [`unknown_citation_key_warning`] at its source span and is replaced by
/// `**key?**`, as Q2's own citeproc renders it; the known items of the
/// same citation stay a `Cite` for Typst to resolve.
///
/// The check only acts when it can read every bibliography: Typst reads
/// formats Q2 does not (Hayagriva YAML) and reports its own read errors,
/// so an unreadable file leaves the document untouched.
pub fn check_citation_keys(
    pandoc: Pandoc,
    base_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> (Pandoc, Vec<DiagnosticMessage>) {
    let Some(known) = known_citation_keys(&pandoc, base_dir, runtime) else {
        return (pandoc, vec![]);
    };

    let mut seen: HashSet<String> = HashSet::new();
    let mut warnings = Vec::new();
    let mut filter = crate::filters::Filter::new().with_cite(|cite, _ctx| {
        if cite.citations.iter().all(|c| known.contains(&c.id)) {
            return crate::filters::FilterReturn::Unchanged(cite);
        }
        let mut markers: Vec<Inline> = Vec::new();
        for citation in cite.citations.iter().filter(|c| !known.contains(&c.id)) {
            if seen.insert(citation.id.clone()) {
                warnings.push(unknown_citation_key_warning(
                    &citation.id,
                    Some(citation_key_location(citation, &cite)),
                ));
            }
            markers.push(unknown_key_marker(&citation.id));
        }
        // The known items stay one `Cite`, followed by the markers:
        // `@a **b?**; **c?**`.
        let source_info = cite.source_info.clone();
        let mut cite = cite;
        cite.citations.retain(|c| known.contains(&c.id));
        let mut out: Inlines = Vec::new();
        if !cite.citations.is_empty() {
            out.push(Inline::Cite(Box::new(cite)));
        }
        for marker in markers {
            match out.last() {
                None => {}
                Some(Inline::Cite(_)) => {}
                Some(_) => out.push(Inline::Str(crate::pandoc::Str {
                    text: ";".to_string(),
                    source_info: source_info.clone(),
                })),
            }
            if !out.is_empty() {
                out.push(Inline::Space(crate::pandoc::Space {
                    source_info: source_info.clone(),
                }));
            }
            out.push(marker);
        }
        crate::filters::FilterReturn::FilterResult(out, false)
    });
    let mut ctx = crate::filter_context::FilterContext::new();
    let pandoc = Pandoc {
        meta: pandoc.meta,
        blocks: crate::filters::topdown_traverse_blocks(pandoc.blocks, &mut filter, &mut ctx),
    };
    drop(filter);
    (pandoc, warnings)
}

/// Every key Typst's native bibliography will resolve: the inline
/// `references:` ids and the entries of every `bibliography:` file, read
/// the way Typst reads them (`.yml`/`.yaml` as Hayagriva). `None` when the
/// document declares no references, or when some file cannot be read, in
/// which case a missing key may still be in it and nothing should be
/// reported (see [`check_citation_keys`]).
pub fn known_citation_keys(
    pandoc: &Pandoc,
    base_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Option<HashSet<String>> {
    let config = extract_config(pandoc);
    if config.bibliography.is_empty() && config.references.is_empty() {
        return None;
    }
    let mut known: HashSet<String> = config.references.iter().map(|r| r.id.clone()).collect();
    for bib_path in &config.bibliography {
        let ids: Vec<String> = if has_yaml_extension(Path::new(bib_path)) {
            hayagriva_keys(bib_path, base_dir, runtime)?
        } else {
            load_bibliography(bib_path, base_dir, runtime, config.lang.as_deref())
                .ok()?
                .into_iter()
                .map(|r| r.id)
                .collect()
        };
        known.extend(ids);
    }
    Some(known)
}

/// `**key?**`, the inline an unknown citation key renders as.
fn unknown_key_marker(id: &str) -> Inline {
    let source_info = quarto_source_map::SourceInfo::generated(quarto_source_map::By::citeproc());
    Inline::Strong(crate::pandoc::Strong {
        content: vec![Inline::Str(crate::pandoc::Str {
            text: format!("{id}?"),
            source_info: source_info.clone(),
        })],
        source_info,
    })
}

/// Resolve a declared `bibliography`/`csl` path against `base_dir`
/// (bd-oqoozmtr). A value Quarto's metadata merge marked is already
/// project-root-relative (or absolute for a file outside the project), and
/// quarto-core passes the project root as `base_dir` (bd-okqrjh8v).
/// `quarto_util::is_rooted`, not `is_absolute`: a rooted path is used as
/// written on native and names the VFS root on wasm32; only genuinely
/// relative paths are anchored.
fn resolve_against_base(base_dir: &Path, declared: &str) -> PathBuf {
    let path = Path::new(declared);
    if quarto_util::is_rooted(path) {
        path.to_path_buf()
    } else {
        base_dir.join(path)
    }
}

/// Load the CSL style from file or use the default.
///
/// Exposed (book-projects P6) so the project-wide bibliography merge can
/// load the same style a chapter's own citeproc pass used, without
/// duplicating the file-resolution logic.
pub fn load_csl_style(
    config: &CiteprocConfig,
    base_dir: &Path,
    runtime: &dyn SystemRuntime,
) -> Result<quarto_csl::Style, CiteprocFilterError> {
    let csl_content = if let Some(ref csl_path) = config.csl {
        let path = resolve_against_base(base_dir, csl_path);
        runtime
            .file_read_string(&path)
            .map_err(|e| CiteprocFilterError::StyleNotFound(path, e))?
    } else {
        DEFAULT_CSL_STYLE.to_string()
    };

    parse_csl(&csl_content).map_err(|e| {
        let path = config.csl.as_ref().map_or_else(
            || Path::new("<default>").to_owned(),
            |s| Path::new(s).to_owned(),
        );
        CiteprocFilterError::StyleParseError(path, e.to_string())
    })
}

/// Load bibliography references from a CSL-JSON or BibTeX file.
///
/// `document_lang` is the document's `lang`. A BibTeX entry without its own
/// language falls back to it when deciding whether its titles are English
/// (see [`is_english_language`]).
fn load_bibliography(
    path: &str,
    base_dir: &Path,
    runtime: &dyn SystemRuntime,
    document_lang: Option<&str>,
) -> Result<Vec<Reference>, CiteprocFilterError> {
    let path = resolve_against_base(base_dir, path);
    let content = runtime
        .file_read_string(&path)
        .map_err(|e| CiteprocFilterError::BibliographyNotFound(path.clone(), e))?;

    if has_bibtex_extension(&path) {
        let bibliography = Bibliography::parse(&content).map_err(|e| {
            CiteprocFilterError::BibliographyParseError(path.clone(), e.to_string())
        })?;
        bibliography
            .iter()
            .map(|entry| biblatex_entry_to_reference(entry, document_lang))
            .collect::<Result<_, _>>()
            .map_err(|error| CiteprocFilterError::BibliographyParseError(path, error))
    } else if has_yaml_extension(&path) {
        parse_csl_yaml(&content)
            .map_err(|error| CiteprocFilterError::BibliographyParseError(path, error))
    } else {
        // Parse as a CSL-JSON array of references.
        let references: Vec<Reference> = serde_json::from_str(&content)
            .map_err(|e| CiteprocFilterError::BibliographyParseError(path, e.to_string()))?;

        Ok(references)
    }
}

fn has_bibtex_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "bib" | "bibtex" | "biblatex"
            )
        })
}

fn has_yaml_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "yaml" | "yml"))
}

/// The entry keys of a Hayagriva bibliography, the YAML format Typst's
/// `#bibliography` reads (a mapping keyed by entry id). `None` when the
/// file cannot be read, is not such a mapping, or is CSL YAML (a
/// `references:` list), which Typst cannot read and reports itself.
fn hayagriva_keys(path: &str, base_dir: &Path, runtime: &dyn SystemRuntime) -> Option<Vec<String>> {
    use yaml_rust2::{Yaml, YamlLoader};

    let content = runtime
        .file_read_string(&resolve_against_base(base_dir, path))
        .ok()?;
    let document = YamlLoader::load_from_str(&content)
        .ok()?
        .into_iter()
        .next()?;
    let Yaml::Hash(hash) = document else {
        return None;
    };
    if matches!(
        hash.get(&Yaml::String("references".to_string())),
        Some(Yaml::Array(_))
    ) {
        return None;
    }
    hash.keys()
        .map(|key| match key {
            Yaml::String(s) => Some(s.clone()),
            Yaml::Integer(i) => Some(i.to_string()),
            _ => None,
        })
        .collect()
}

/// Parse a CSL YAML bibliography (bd-lr7ehdp9), the format Pandoc reads
/// from `.yaml`/`.yml` files: a `references:` list, optionally between
/// `---` / `...` markers, or a bare top-level list. A mapping without
/// `references` holds no references, as in Pandoc.
///
/// The YAML goes through the same serde path as CSL-JSON, so every field
/// survives (unknown ones land in `Reference::other`). Pandoc reads string
/// values as Markdown; here they are CSL text as written, the same as
/// q2's inline `references:` front matter, which flattens Markdown.
fn parse_csl_yaml(content: &str) -> Result<Vec<Reference>, String> {
    use yaml_rust2::{Yaml, YamlLoader};

    let documents = YamlLoader::load_from_str(content).map_err(|e| e.to_string())?;
    let Some(document) = documents.into_iter().next() else {
        return Ok(Vec::new());
    };
    let entries = match document {
        Yaml::Array(_) => document,
        Yaml::Hash(mut hash) => match hash.remove(&Yaml::String("references".to_string())) {
            Some(references @ Yaml::Array(_)) => references,
            Some(_) => return Err("`references` must be a list".to_string()),
            None => return Ok(Vec::new()),
        },
        Yaml::Null => return Ok(Vec::new()),
        _ => return Err("expected a `references:` list".to_string()),
    };
    serde_json::from_value(yaml_to_json(entries)).map_err(|e| e.to_string())
}

/// Convert parsed YAML to JSON for serde.
fn yaml_to_json(yaml: yaml_rust2::Yaml) -> serde_json::Value {
    use serde_json::Value;
    use yaml_rust2::Yaml;

    match yaml {
        Yaml::String(s) => Value::String(s),
        Yaml::Integer(i) => Value::from(i),
        Yaml::Real(r) => r
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map_or(Value::String(r), Value::Number),
        Yaml::Boolean(b) => Value::Bool(b),
        Yaml::Array(items) => Value::Array(items.into_iter().map(yaml_to_json).collect()),
        Yaml::Hash(hash) => Value::Object(
            hash.into_iter()
                .filter_map(|(key, value)| {
                    let key = match key {
                        Yaml::String(s) => s,
                        Yaml::Integer(i) => i.to_string(),
                        Yaml::Real(r) => r,
                        Yaml::Boolean(b) => b.to_string(),
                        _ => return None,
                    };
                    Some((key, yaml_to_json(value)))
                })
                .collect(),
        ),
        Yaml::Null | Yaml::Alias(_) | Yaml::BadValue => Value::Null,
    }
}

fn biblatex_entry_to_reference(
    entry: &biblatex::Entry,
    document_lang: Option<&str>,
) -> Result<Reference, String> {
    use quarto_citeproc::reference::{DateVariable, Name, StringOrNumber};

    let get_text = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            entry
                .get(key)
                .map(ChunksExt::format_sentence)
                .filter(|value| !value.is_empty())
        })
    };
    let get_verbatim = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            entry
                .get(key)
                .map(ChunksExt::format_verbatim)
                .filter(|value| !value.is_empty())
        })
    };
    // As in Pandoc's BibTeX reader, only English titles are converted to
    // sentence case: the entry's own language decides, then the document
    // `lang`, then English (issue #1306).
    let english = get_verbatim(&["langid", "hyphenation", "language"])
        .as_deref()
        .or(document_lang)
        .is_none_or(is_english_language);
    let get_cased_text = |keys: &[&str], sentence_case: bool| {
        keys.iter().find_map(|key| {
            entry
                .get(key)
                .map(|chunks| format_bibtex_title_case(chunks, sentence_case))
                .filter(|value| !value.is_empty())
        })
    };
    let get_title_text = |keys: &[&str]| get_cased_text(keys, english);
    // A journal name is a proper name, so it keeps its case in any language,
    // as in Pandoc (issue #1759).
    let get_journal_text = |keys: &[&str]| get_cased_text(keys, false);
    // biblatex's default (useprefix=false) treats the von-part as a
    // dropping particle; the entry's `options` field can opt into keeping
    // it with the family name, as pandoc does.
    let useprefix = entry
        .get("options")
        .map(ChunksExt::format_verbatim)
        .is_some_and(|options| bibtex_option_enabled(&options, "useprefix"));
    let parse_people = |key: &str| -> Result<Option<Vec<Name>>, String> {
        entry
            .get(key)
            .map(|chunks| {
                let people = chunks
                    .parse::<Vec<biblatex::Person>>()
                    .map_err(|error| format!("invalid {key} field: {error}"))?;
                Ok(people
                    .into_iter()
                    .map(|person| {
                        let literal = person.given_name.is_empty()
                            && chunks.iter().any(|chunk| {
                                matches!(
                                    &chunk.v,
                                    biblatex::Chunk::Verbatim(value) if value == &person.name
                                )
                            });
                        Name {
                            family: (!literal).then_some(person.name.clone()),
                            given: (!person.given_name.is_empty()).then_some(person.given_name),
                            dropping_particle: (!useprefix && !person.prefix.is_empty())
                                .then(|| person.prefix.clone()),
                            non_dropping_particle: (useprefix && !person.prefix.is_empty())
                                .then_some(person.prefix),
                            suffix: (!person.suffix.is_empty()).then_some(person.suffix),
                            comma_suffix: None,
                            static_ordering: None,
                            literal: literal.then_some(person.name),
                            parse_names: None,
                        }
                    })
                    .collect())
            })
            .transpose()
    };

    let pages = get_verbatim(&["pages"]).map(normalize_bibtex_pages);
    let mut other = hashlink::LinkedHashMap::new();
    // An explicit `type` overrides the thesis entry types' own genre.
    let genre = get_verbatim(&["type"])
        .map(|kind| match bibtex_type_term(&kind) {
            Some(term) => term.to_string(),
            None => kind,
        })
        .or_else(|| {
            match entry.entry_type {
                EntryType::PhdThesis => Some("PhD thesis"),
                EntryType::MastersThesis => Some("Master’s thesis"),
                _ => None,
            }
            .map(str::to_string)
        });
    if let Some(genre) = genre {
        other.insert("genre".to_string(), serde_json::Value::String(genre));
    }
    // A report's number is the CSL `number`, which styles print after the
    // genre ("White Paper No. 12"), rather than an issue.
    let mut issue = get_verbatim(&["number", "issue"]);
    if matches!(entry.entry_type, EntryType::TechReport | EntryType::Report)
        && let Some(number) = issue.take()
    {
        other.insert("number".to_string(), serde_json::Value::String(number));
    }
    // Reports name their publisher in `institution`, theses in `school` and
    // `@misc` entries often in `howpublished`; pandoc's reader joins them
    // all, in this order, into the CSL publisher.
    let publishers: Vec<String> = ["school", "institution", "howpublished", "publisher"]
        .iter()
        .filter_map(|key| get_verbatim(&[key]))
        .map(|value| unwrap_url_commands(&value))
        .collect();
    let issued = match entry.date() {
        Ok(PermissiveType::Typed(date)) => {
            let date_parts = match date.value {
                DateValue::At(datetime)
                | DateValue::After(datetime)
                | DateValue::Before(datetime) => Some(vec![datetime_to_csl_date_parts(datetime)]),
                DateValue::Between(start, end) => Some(vec![
                    datetime_to_csl_date_parts(start),
                    datetime_to_csl_date_parts(end),
                ]),
            };
            Some(DateVariable {
                date_parts,
                literal: None,
                raw: None,
                season: None,
                circa: (date.approximate || date.uncertain).then_some(true),
            })
        }
        Ok(PermissiveType::Chunks(chunks)) => Some(DateVariable {
            date_parts: None,
            literal: Some(chunks.format_sentence()),
            raw: None,
            season: None,
            circa: None,
        }),
        Err(biblatex::RetrievalError::Missing(_)) => None,
        Err(error) => return Err(format!("invalid date field: {error}")),
    };

    let ref_type = match entry.entry_type {
        EntryType::Article => "article-journal",
        EntryType::Book
        | EntryType::Manual
        | EntryType::Proceedings
        | EntryType::Collection
        | EntryType::MvBook
        | EntryType::Periodical
        | EntryType::MvCollection
        | EntryType::Reference
        | EntryType::MvReference
        | EntryType::MvProceedings => "book",
        EntryType::Booklet => "pamphlet",
        EntryType::InBook
        | EntryType::InCollection
        | EntryType::BookInBook
        | EntryType::SuppBook
        | EntryType::SuppCollection
        | EntryType::InReference => "chapter",
        EntryType::InProceedings => "paper-conference",
        EntryType::MastersThesis | EntryType::PhdThesis | EntryType::Thesis => "thesis",
        EntryType::TechReport | EntryType::Report => "report",
        EntryType::Unpublished => "manuscript",
        EntryType::Patent => "patent",
        EntryType::Online => "webpage",
        EntryType::Software => "software",
        EntryType::Dataset => "dataset",
        EntryType::SuppPeriodical => "article-journal",
        // Pandoc gives these no CSL type (`-t csljson` writes `"type": ""`),
        // so styles render them as generic documents rather than as an
        // `article` ("Preprint", quoted title; issue #1311).
        EntryType::Misc | EntryType::Set | EntryType::XData | EntryType::Unknown(_) => "",
    };

    let mut reference = Reference {
        id: entry.key.clone(),
        ref_type: ref_type.to_string(),
        title: get_title_text(&["title"]),
        title_short: get_title_text(&["shorttitle"]),
        container_title: get_journal_text(&["journaltitle", "journal"])
            .or_else(|| get_title_text(&["booktitle"])),
        container_title_short: get_journal_text(&["shortjournal"]),
        collection_title: get_title_text(&["series"]),
        publisher: (!publishers.is_empty()).then(|| publishers.join("; ")),
        publisher_place: get_verbatim(&["location", "address"]),
        edition: get_verbatim(&["edition"]).map(StringOrNumber::String),
        volume: get_verbatim(&["volume"]).map(StringOrNumber::String),
        issue: issue.map(StringOrNumber::String),
        page: pages.clone(),
        page_first: pages.as_deref().and_then(|pages| {
            pages
                .split(['-', '–', '—'])
                .next()
                .map(str::trim)
                .filter(|page| !page.is_empty())
                .map(str::to_string)
        }),
        number_of_pages: None,
        chapter: get_verbatim(&["chapter"]).map(StringOrNumber::String),
        abstract_: get_verbatim(&["abstract"]),
        doi: get_verbatim(&["doi"]),
        isbn: get_verbatim(&["isbn"]),
        issn: get_verbatim(&["issn"]),
        url: get_verbatim(&["url"]),
        note: get_text(&["note"]),
        language: get_verbatim(&["language", "langid"]),
        source: None,
        author: parse_people("author")?,
        editor: parse_people("editor")?,
        translator: parse_people("translator")?,
        container_author: parse_people("bookauthor")?,
        collection_editor: None,
        director: None,
        interviewer: None,
        recipient: None,
        reviewed_author: None,
        composer: None,
        issued,
        accessed: entry.get("urldate").map(|chunks| DateVariable {
            date_parts: None,
            literal: Some(chunks.format_sentence()),
            raw: None,
            season: None,
            circa: None,
        }),
        event_date: None,
        original_date: None,
        submitted: None,
        other,
        disambiguation: None,
    };
    reference.extract_all_particles();
    Ok(reference)
}

/// Replace each `\url{…}` with its address. The `biblatex` crate keeps
/// commands it doesn't know as written, and `howpublished = {\url{…}}` is the
/// usual way to give a `@misc` entry a web address.
fn unwrap_url_commands(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("\\url{") {
        let Some((url, tail)) = after.split_once('}') else {
            break;
        };
        result.push_str(before);
        result.push_str(url);
        rest = tail;
    }
    result.push_str(rest);
    result
}

/// The English text of a biblatex localization key used as a `type` value,
/// as Pandoc's reader resolves it. Any other `type` is literal text.
fn bibtex_type_term(key: &str) -> Option<&'static str> {
    Some(match key {
        "phdthesis" => "PhD thesis",
        "mathesis" => "Master’s thesis",
        "bathesis" => "Bachelor’s thesis",
        "candthesis" => "Candidate thesis",
        "techreport" => "technical report",
        "resreport" => "research report",
        "software" => "computer software",
        "datacd" => "CD-ROM",
        "audiocd" => "audio CD",
        "patent" => "patent",
        "patentde" => "German patent",
        "patenteu" => "European patent",
        "patentfr" => "French patent",
        "patentuk" => "British patent",
        "patentus" => "U.S. patent",
        "patreq" => "patent request",
        "patreqde" => "German patent request",
        "patreqeu" => "European patent request",
        "patreqfr" => "French patent request",
        "patrequk" => "British patent request",
        "patrequs" => "U.S. patent request",
        _ => return None,
    })
}

/// Whether a biblatex `options` field (e.g. `maxnames=3, useprefix`) turns
/// on the boolean option `key`. Like pandoc, a bare key or `key=true`
/// (case-insensitive, whitespace around `=` ignored) enables it.
fn bibtex_option_enabled(options: &str, key: &str) -> bool {
    options.split(',').any(|option| {
        let (name, value) = option.split_once('=').unwrap_or((option, ""));
        let value = value.trim();
        name.trim().eq_ignore_ascii_case(key)
            && (value.is_empty() || value.eq_ignore_ascii_case("true"))
    })
}

/// Whether a BibTeX language (a BCP 47 tag such as `en-US`, or a babel
/// name such as `english` or `british`) is English.
fn is_english_language(lang: &str) -> bool {
    let lang = lang.trim().to_ascii_lowercase();
    lang == "en"
        || lang.starts_with("en-")
        || lang.starts_with("en_")
        || matches!(
            lang.as_str(),
            "english"
                | "american"
                | "british"
                | "usenglish"
                | "ukenglish"
                | "canadian"
                | "australian"
                | "newzealand"
        )
}

/// Format a BibTeX title. Braced text becomes a `nocase` span. With
/// `sentence_case` (English titles), the other words are converted to
/// sentence case; without it (other languages, journal names) they keep
/// their case, as in Pandoc.
fn format_bibtex_title_case(
    chunks: &[biblatex::Spanned<biblatex::Chunk>],
    sentence_case: bool,
) -> String {
    use std::fmt::Write as _;

    let mut result = String::new();
    let mut previous_was_whitespace = false;
    let mut is_first_word = true;
    let mut capitalize_next_word = true;
    for chunk in chunks {
        let (text, protected) = match &chunk.v {
            biblatex::Chunk::Normal(text) => (text.as_str(), false),
            biblatex::Chunk::Verbatim(text) => (text.as_str(), true),
            biblatex::Chunk::Math(text) => {
                let _ = write!(result, "${text}$");
                continue;
            }
        };

        if protected {
            result.push_str(&format!(
                "<span class=\"nocase\">{}</span>",
                escape_html_text(text)
            ));
            if text.chars().any(char::is_alphanumeric) {
                is_first_word = false;
                capitalize_next_word = text.chars().last().is_some_and(char::is_whitespace);
            }
            previous_was_whitespace = text.chars().last().is_some_and(char::is_whitespace);
            continue;
        }

        let mut word = String::new();
        let flush_word = |word: &mut String,
                          output: &mut String,
                          first: &mut bool,
                          capitalize_next: &mut bool| {
            if word.is_empty() {
                return;
            }
            if sentence_case {
                output.push_str(&format_bibtex_word(word, *first, *capitalize_next));
            } else {
                output.push_str(word);
            }
            *first = false;
            *capitalize_next = false;
            word.clear();
        };

        for mut character in text.chars() {
            if character == '\n' || character == '\r' {
                if previous_was_whitespace {
                    continue;
                }
                character = ' ';
            }

            if character.is_alphanumeric() {
                word.push(character);
            } else {
                flush_word(
                    &mut word,
                    &mut result,
                    &mut is_first_word,
                    &mut capitalize_next_word,
                );
                result.push(character);
                if matches!(character, '.' | '!' | '?') {
                    capitalize_next_word = true;
                }
            }
            previous_was_whitespace = character.is_whitespace();
        }
        flush_word(
            &mut word,
            &mut result,
            &mut is_first_word,
            &mut capitalize_next_word,
        );
    }
    result
}

fn format_bibtex_word(word: &str, is_first_word: bool, capitalize: bool) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let rest: Vec<char> = chars.collect();
    let is_capitalized =
        first.is_uppercase() && rest.iter().all(|character| character.is_lowercase());
    let is_lowercase = word.chars().all(char::is_lowercase);
    let is_all_uppercase = word.chars().any(char::is_alphabetic)
        && word
            .chars()
            .filter(|character| character.is_alphabetic())
            .all(char::is_uppercase);

    if capitalize && (is_capitalized || is_lowercase || is_all_uppercase) {
        first.to_uppercase().chain(rest).collect()
    } else if !is_first_word && is_capitalized {
        word.to_lowercase()
    } else {
        word.to_string()
    }
}

fn escape_html_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn normalize_bibtex_pages(pages: String) -> String {
    let mut normalized = String::with_capacity(pages.len());
    let mut chars = pages.chars().peekable();

    while let Some(ch) = chars.next() {
        if matches!(ch, '-' | '–' | '—') {
            while chars
                .peek()
                .is_some_and(|next| matches!(next, '-' | '–' | '—'))
            {
                chars.next();
            }
            normalized.push('-');
        } else {
            normalized.push(ch);
        }
    }

    normalized
}

fn datetime_to_csl_date_parts(datetime: biblatex::Datetime) -> Vec<i32> {
    let mut parts = vec![datetime.year];
    if let Some(month) = datetime.month {
        parts.push(i32::from(month) + 1);
        if let Some(day) = datetime.day {
            parts.push(i32::from(day) + 1);
        }
    }
    parts
}

/// Which loaded references may reach the bibliography, following Pandoc's
/// `getReferences` (Text/Pandoc/Citeproc.hs): those cited anywhere in the
/// document, metadata included (which covers `nocite: "@a, @b"` parsed
/// as citations), plus ids in a plain-string `nocite` (e.g.
/// `nocite: !str "@a"`). A `*` id in `nocite` admits every reference.
enum BibliographyScope {
    All,
    Ids(HashSet<String>),
}

impl BibliographyScope {
    fn of(pandoc: &Pandoc, body_citations: &[Citation], config: &CiteprocConfig) -> Self {
        let mut ids: HashSet<String> = body_citations
            .iter()
            .flat_map(|c| c.items.iter().map(|item| item.id.clone()))
            .collect();

        // `nocite` alone decides the wildcard, so collect it separately.
        let mut nocite_ids: Vec<String> = Vec::new();
        if let Some(nocite) = meta_entry(&pandoc.meta, "nocite") {
            nocite_ids.extend(citation_ids_in_config_value(nocite));
        }
        // A plain-string value has no `Cite` nodes; read its `@key` tokens.
        // (A parsed value flattens to text without its `Cite`s, so this
        // adds nothing for it.)
        for text in &config.nocite {
            nocite_ids.extend(
                text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                    .filter_map(|token| token.strip_prefix('@'))
                    .filter(|id| !id.is_empty())
                    .map(str::to_string),
            );
        }
        if nocite_ids.iter().any(|id| id == "*") {
            return BibliographyScope::All;
        }
        ids.extend(nocite_ids);

        // Citations elsewhere in the metadata count as cited.
        if let ConfigValueKind::Map(entries) = &pandoc.meta.value {
            for entry in entries.iter().filter(|e| e.key != "nocite") {
                ids.extend(citation_ids_in_config_value(&entry.value));
            }
        }
        BibliographyScope::Ids(ids)
    }

    fn includes(&self, id: &str) -> bool {
        match self {
            BibliographyScope::All => true,
            BibliographyScope::Ids(ids) => ids.contains(id),
        }
    }
}

fn meta_entry<'a>(meta: &'a ConfigValue, key: &str) -> Option<&'a ConfigValue> {
    match &meta.value {
        ConfigValueKind::Map(entries) => entries.iter().find(|e| e.key == key).map(|e| &e.value),
        _ => None,
    }
}

/// Ids of every `Cite` inside a metadata value, at any depth.
fn citation_ids_in_config_value(value: &ConfigValue) -> Vec<String> {
    let mut citations = Vec::new();
    let mut note_number = 1;
    fn walk(value: &ConfigValue, citations: &mut Vec<Citation>, note_number: &mut i32) {
        match &value.value {
            ConfigValueKind::PandocInlines(inlines) => {
                collect_citations_from_inlines(inlines, citations, note_number)
            }
            ConfigValueKind::PandocBlocks(blocks) => {
                for b in blocks {
                    collect_citations_from_block(b, citations, note_number);
                }
            }
            ConfigValueKind::Array(items) => {
                for item in items {
                    walk(item, citations, note_number);
                }
            }
            ConfigValueKind::Map(entries) => {
                for entry in entries {
                    walk(&entry.value, citations, note_number);
                }
            }
            _ => {}
        }
    }
    walk(value, &mut citations, &mut note_number);
    citations
        .into_iter()
        .flat_map(|c| c.items.into_iter().map(|item| item.id))
        .collect()
}

/// Collect all citations from the document.
fn collect_citations(pandoc: &Pandoc) -> Vec<Citation> {
    let mut citations = Vec::new();
    let mut note_number = 1;

    for block in &pandoc.blocks {
        collect_citations_from_block(block, &mut citations, &mut note_number);
    }

    citations
}

/// Collect citations from a block.
fn collect_citations_from_block(
    block: &Block,
    citations: &mut Vec<Citation>,
    note_number: &mut i32,
) {
    match block {
        Block::Paragraph(p) => {
            collect_citations_from_inlines(&p.content, citations, note_number);
        }
        Block::Plain(p) => {
            collect_citations_from_inlines(&p.content, citations, note_number);
        }
        Block::Header(h) => {
            collect_citations_from_inlines(&h.content, citations, note_number);
        }
        Block::BlockQuote(bq) => {
            for b in &bq.content {
                collect_citations_from_block(b, citations, note_number);
            }
        }
        Block::OrderedList(ol) => {
            for item in &ol.content {
                for b in item {
                    collect_citations_from_block(b, citations, note_number);
                }
            }
        }
        Block::BulletList(bl) => {
            for item in &bl.content {
                for b in item {
                    collect_citations_from_block(b, citations, note_number);
                }
            }
        }
        Block::DefinitionList(dl) => {
            for (term, defs) in &dl.content {
                collect_citations_from_inlines(term, citations, note_number);
                for def in defs {
                    for b in def {
                        collect_citations_from_block(b, citations, note_number);
                    }
                }
            }
        }
        Block::Div(d) => {
            for b in &d.content {
                collect_citations_from_block(b, citations, note_number);
            }
        }
        Block::Figure(f) => {
            if let Some(ref short) = f.caption.short {
                collect_citations_from_inlines(short, citations, note_number);
            }
            if let Some(ref long) = f.caption.long {
                for b in long {
                    collect_citations_from_block(b, citations, note_number);
                }
            }
            for b in &f.content {
                collect_citations_from_block(b, citations, note_number);
            }
        }
        Block::Table(t) => {
            // Table caption
            if let Some(ref short) = t.caption.short {
                collect_citations_from_inlines(short, citations, note_number);
            }
            if let Some(ref long) = t.caption.long {
                for b in long {
                    collect_citations_from_block(b, citations, note_number);
                }
            }
            // Table cells
            for row in &t.head.rows {
                for cell in &row.cells {
                    for b in &cell.content {
                        collect_citations_from_block(b, citations, note_number);
                    }
                }
            }
            for body in &t.bodies {
                for row in &body.body {
                    for cell in &row.cells {
                        for b in &cell.content {
                            collect_citations_from_block(b, citations, note_number);
                        }
                    }
                }
            }
            for row in &t.foot.rows {
                for cell in &row.cells {
                    for b in &cell.content {
                        collect_citations_from_block(b, citations, note_number);
                    }
                }
            }
        }
        Block::LineBlock(lb) => {
            for line in &lb.content {
                collect_citations_from_inlines(line, citations, note_number);
            }
        }
        // `[^id]: ...` footnotes stay note-definition blocks until the
        // footnotes transform; citeproc in the `.pre` bucket (e.g.
        // `filters: [citeproc]`) runs before it (issue #1225).
        Block::NoteDefinitionPara(def) => {
            collect_citations_from_inlines(&def.content, citations, note_number);
        }
        Block::NoteDefinitionFencedBlock(def) => {
            for b in &def.content {
                collect_citations_from_block(b, citations, note_number);
            }
        }
        // Callouts, custom crossref floats (e.g. the "Dinosaur" ref-type),
        // theorems, etc. are CustomNode-scaffolded by this point in the
        // pipeline (float-ref-target sugar / callout-resolve). Without this
        // arm, any `@cite` nested inside one is invisible to citeproc: it
        // survives as a raw `Cite` node all the way to the Typst writer,
        // which emits a native `#cite(<id>)` call the document's own
        // `#bibliography()` (built from citeproc's resolved set) was never
        // told about — "the document does not contain a bibliography".
        Block::Custom(node) => {
            for slot in node.slots.values() {
                match slot {
                    Slot::Block(b) => collect_citations_from_block(b, citations, note_number),
                    Slot::Blocks(bs) => {
                        for b in bs {
                            collect_citations_from_block(b, citations, note_number);
                        }
                    }
                    Slot::Inline(i) => collect_citations_from_inlines(
                        std::slice::from_ref(i),
                        citations,
                        note_number,
                    ),
                    Slot::Inlines(is) => collect_citations_from_inlines(is, citations, note_number),
                }
            }
        }
        _ => {}
    }
}

/// Collect citations from inlines.
fn collect_citations_from_inlines(
    inlines: &[Inline],
    citations: &mut Vec<Citation>,
    note_number: &mut i32,
) {
    for inline in inlines {
        match inline {
            Inline::Cite(cite) => {
                // Convert our Citation type to quarto_citeproc's Citation
                let items: Vec<CitationItem> = cite
                    .citations
                    .iter()
                    .map(|c| CitationItem {
                        id: c.id.clone(),
                        locator: None, // `split_locators` moves it out of the suffix
                        label: None,
                        prefix: if c.prefix.is_empty() {
                            None
                        } else {
                            Some(inlines_to_text(&c.prefix))
                        },
                        suffix: if c.suffix.is_empty() {
                            None
                        } else {
                            Some(inlines_to_text(&c.suffix))
                        },
                        suppress_author: Some(matches!(
                            c.mode,
                            crate::pandoc::CitationMode::SuppressAuthor
                        )),
                        author_only: Some(matches!(
                            c.mode,
                            crate::pandoc::CitationMode::AuthorInText
                        )),
                        position: None,
                    })
                    .collect();

                citations.push(Citation {
                    id: None,
                    note_number: Some(*note_number),
                    items,
                });
                *note_number += 1;
            }
            Inline::Emph(e) => collect_citations_from_inlines(&e.content, citations, note_number),
            Inline::Strong(s) => collect_citations_from_inlines(&s.content, citations, note_number),
            Inline::Underline(u) => {
                collect_citations_from_inlines(&u.content, citations, note_number)
            }
            Inline::Strikeout(s) => {
                collect_citations_from_inlines(&s.content, citations, note_number)
            }
            Inline::Superscript(s) => {
                collect_citations_from_inlines(&s.content, citations, note_number)
            }
            Inline::Subscript(s) => {
                collect_citations_from_inlines(&s.content, citations, note_number)
            }
            Inline::SmallCaps(s) => {
                collect_citations_from_inlines(&s.content, citations, note_number)
            }
            Inline::Quoted(q) => collect_citations_from_inlines(&q.content, citations, note_number),
            Inline::Link(l) => collect_citations_from_inlines(&l.content, citations, note_number),
            Inline::Span(s) => collect_citations_from_inlines(&s.content, citations, note_number),
            Inline::Note(n) => {
                for b in &n.content {
                    collect_citations_from_block(b, citations, note_number);
                }
            }
            Inline::Custom(node) => {
                for slot in node.slots.values() {
                    match slot {
                        Slot::Block(b) => collect_citations_from_block(b, citations, note_number),
                        Slot::Blocks(bs) => {
                            for b in bs {
                                collect_citations_from_block(b, citations, note_number);
                            }
                        }
                        Slot::Inline(i) => collect_citations_from_inlines(
                            std::slice::from_ref(i),
                            citations,
                            note_number,
                        ),
                        Slot::Inlines(is) => {
                            collect_citations_from_inlines(is, citations, note_number)
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// The CSL locator kinds a citation suffix can name.
const LOCATOR_LABELS: &[&str] = &[
    "book",
    "chapter",
    "column",
    "figure",
    "folio",
    "issue",
    "line",
    "note",
    "opus",
    "page",
    "paragraph",
    "part",
    "section",
    "sub-verbo",
    "verse",
    "volume",
];

/// Move a locator out of each citation item's suffix, as Pandoc does, so
/// the style formats it: `[@doe, p. 33]` has the locator `33` with the
/// label `page`, and Chicago author-date prints `Doe 2020, 33`. Without
/// this the suffix is copied as written (`Doe 2020, p. 33`).
fn split_locators(citations: &mut [Citation], processor: &Processor) {
    let terms = locator_terms(processor);
    for item in citations.iter_mut().flat_map(|c| c.items.iter_mut()) {
        if item.locator.is_some() {
            continue;
        }
        let Some(suffix) = item.suffix.as_deref() else {
            continue;
        };
        if let Some((label, locator, rest)) = parse_locator(suffix, &terms) {
            // An empty braced locator (`{}`, `{pp.}`) leaves no locator.
            if !locator.is_empty() {
                item.label = Some(label.to_string());
                item.locator = Some(locator);
            }
            item.suffix = if rest.trim().is_empty() {
                None
            } else {
                Some(rest)
            };
        } else if item.author_only == Some(true)
            && suffix.starts_with(|c: char| c.is_alphanumeric())
        {
            // `@doe [emphasis added]` reads "Doe (2020, emphasis added)":
            // the bracket's text follows the year after a comma.
            item.suffix = Some(format!(", {suffix}"));
        }
    }
}

/// The locale's locator terms (`p.`, `pp.`, `chap.`, `page`, `§`, ...),
/// lowercased, each with its CSL label, longest first so `pp.` wins over
/// `p.`.
fn locator_terms(processor: &Processor) -> Vec<(String, &'static str)> {
    use quarto_csl::TermForm;
    let mut terms: Vec<(String, &'static str)> = Vec::new();
    for &label in LOCATOR_LABELS {
        for form in [TermForm::Long, TermForm::Short, TermForm::Symbol] {
            for plural in [false, true] {
                if let Some(term) = processor.get_term(label, form, plural) {
                    let term = term.trim().to_lowercase();
                    if !term.is_empty() && !terms.iter().any(|(t, _)| *t == term) {
                        terms.push((term, label));
                    }
                }
            }
        }
    }
    terms.sort_by_key(|t| std::cmp::Reverse(t.0.chars().count()));
    terms
}

/// Split a citation suffix into `(label, locator, remaining suffix)`.
///
/// The suffix may open with a comma. A locator is then one of:
///
/// - a brace-delimited locator, `{pp. iv, vi}`: an optional locale term,
///   then everything up to the matching `}`, taken verbatim. With no term
///   the label is `page`. The locator may be empty (`{}`), and then the
///   item has none. In a `.qmd` file the braces are written escaped,
///   `\{pp. iv, vi\}`, since bare braces are attribute syntax;
/// - a locale term followed by words that hold a digit (`pp. 33, 35-37`);
/// - with no term, words that start with a digit (`33-35`), which are
///   pages.
///
/// Words stop counting at the first one without a digit; that word and
/// everything after it stay in the suffix (`, and passim`). This follows
/// `pLocatorWords` in Pandoc's `Citeproc/Pandoc.hs`.
fn parse_locator(
    suffix: &str,
    terms: &[(String, &'static str)],
) -> Option<(&'static str, String, String)> {
    let body = suffix.trim_start();
    let body = body.strip_prefix(',').unwrap_or(body).trim_start();

    if let Some(braced) = parse_braced_locator(body, terms) {
        return Some(braced);
    }

    // A word term needs a break after it: `p. 3` or `page 3`, never the
    // `p` of `passim`. A symbol (`§`) may touch its number.
    let labeled = match_term(body, terms, |c| c.is_whitespace())
        .map(|(label, after)| (label, after.trim_start()));

    let (label, words, needs_leading_digit) = match labeled {
        Some((label, words)) => (label, words, false),
        None => ("page", body, true),
    };

    let mut end = 0;
    let mut pos = 0;
    let mut first = true;
    while pos < words.len() {
        let rest = &words[pos..];
        let skipped = rest.len() - rest.trim_start().len();
        let word_len = rest[skipped..]
            .find(char::is_whitespace)
            .unwrap_or(rest.len() - skipped);
        if word_len == 0 {
            break;
        }
        let word = &rest[skipped..skipped + word_len];
        let core = word.trim_end_matches([',', ';', '.', ':']);
        let accepted = if first && needs_leading_digit {
            core.starts_with(|c: char| c.is_ascii_digit())
        } else {
            // After a term, roman numerals count too: `pp. iv-vi`.
            core.contains(|c: char| c.is_ascii_digit()) || (labeled.is_some() && is_roman(core))
        };
        if !accepted {
            break;
        }
        end = pos + skipped + core.len();
        pos += skipped + word_len;
        first = false;
        // Only a comma joins one locator word to the next.
        if !word.ends_with(',') {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    Some((label, words[..end].to_string(), words[end..].to_string()))
}

/// The locale term `body` opens with, if any, as `(label, text after the
/// term)`. Matching ignores case. A term that ends in a letter or digit
/// matches only when the character after it passes `breaks_word`, or
/// `body` ends there.
fn match_term<'a>(
    body: &'a str,
    terms: &[(String, &'static str)],
    breaks_word: impl Fn(char) -> bool,
) -> Option<(&'static str, &'a str)> {
    let lower = body.to_lowercase();
    terms.iter().find_map(|(term, label)| {
        // `to_lowercase` can change a string's byte length, so only trust
        // the offset when the prefix lowercases to itself in length.
        let head = body.get(..term.len())?;
        if !lower.starts_with(term.as_str()) || head.to_lowercase() != *term {
            return None;
        }
        let after = &body[term.len()..];
        let term_is_word = term.chars().last().is_some_and(char::is_alphanumeric);
        if term_is_word && after.chars().next().is_some_and(|c| !breaks_word(c)) {
            return None;
        }
        Some((*label, after))
    })
}

/// A brace-delimited locator at the start of `body`: `{pp. iv, vi}` is
/// the page locator `iv, vi`, and `{a dubious locator}` the page locator
/// `a dubious locator`. Inside the braces a term may touch the locator
/// when it ends in punctuation (`{chap.xii}`). `{}` and `[]` nest, so the
/// locator ends at the `}` that balances the opening one. `None` when
/// `body` does not open with `{` or the braces never close.
fn parse_braced_locator(
    body: &str,
    terms: &[(String, &'static str)],
) -> Option<(&'static str, String, String)> {
    let inner = body.strip_prefix('{')?;
    let mut depth = 0usize;
    let close = inner.char_indices().find_map(|(i, c)| {
        match c {
            '{' | '[' => depth += 1,
            '}' if depth == 0 => return Some(i),
            '}' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        None
    })?;
    let content = inner[..close].trim();
    let rest = &inner[close + 1..];
    let (label, locator) = match match_term(content, terms, |c| !c.is_alphanumeric()) {
        Some((label, after)) => (label, after.trim()),
        None => ("page", content),
    };
    Some((label, locator.to_string(), rest.to_string()))
}

/// A roman numeral or a range of them: `iv`, `iv-vi`.
fn is_roman(word: &str) -> bool {
    let mut parts = word.split(['-', '\u{2013}']).peekable();
    parts.peek().is_some()
        && parts.all(|part| {
            !part.is_empty()
                && part.chars().all(|c| {
                    matches!(
                        c.to_ascii_lowercase(),
                        'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm'
                    )
                })
        })
}

/// Each citation's rendered content, in document order, and how the
/// `transform_*` walkers install it.
struct RenderedCitations {
    content: Vec<Inlines>,
    /// Keep each `Cite` node, with the rendered text as its content, as
    /// Pandoc's citeproc does; otherwise splice the rendered text in
    /// place of the node. See [`keeps_resolved_cite_nodes`].
    keep_cite_nodes: bool,
}

/// Whether a resolved `Cite` node survives for `target_format`.
///
/// Q2's own HTML writers render a `Cite` as its content inside
/// `<span class="citation" data-cites="...">`, as Pandoc does. A Pandoc
/// writer with the `citations` extension (markdown, org, typst) would
/// instead re-emit native `@key` syntax and drop the rendered text, so
/// every other target gets the rendered text in place of the `Cite` node,
/// the shape Q2 has always handed Pandoc writers.
fn keeps_resolved_cite_nodes(target_format: &str) -> bool {
    is_native_html_target(target_format)
}

/// Whether Q2's own HTML writers, not Pandoc, write `target_format`.
fn is_native_html_target(target_format: &str) -> bool {
    matches!(target_format, "html" | "revealjs")
}

/// Render one citation's Output AST to inlines. With `link_citations`,
/// each cited item links to its bibliography entry (`#ref-<id>`, the id
/// [`generate_bibliography`] gives the entry's div).
fn render_citation(
    output: Output,
    link_citations: bool,
    punctuation_in_quote: bool,
    quotes: &QuoteConfig,
) -> Inlines {
    let output = if punctuation_in_quote {
        move_punctuation_inside_quotes(output)
    } else {
        output
    };
    let mut inlines = if link_citations {
        let mut inlines = link_cited_items(output).to_inlines();
        mark_bibliography_links(&mut inlines);
        inlines
    } else {
        output.to_inlines()
    };
    localize_quotes(&mut inlines, quotes, 0);
    merge_adjacent_strs(&mut inlines);
    inlines
}

/// Replace each `Quoted` node in citeproc output with a `Span` holding the
/// locale's quote marks as text, as Pandoc's citeproc does (issue #1110):
/// `‘A page’` in Dutch, `„A page“` in German, `“A Page”` in English. A
/// `Quoted` node would let the writer pick its own (English) marks.
/// Nested quotes alternate outer and inner marks.
fn localize_quotes(inlines: &mut Inlines, quotes: &QuoteConfig, depth: usize) {
    for inline in inlines.iter_mut() {
        match inline {
            Inline::Emph(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::Strong(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::Underline(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::Strikeout(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::Superscript(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::Subscript(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::SmallCaps(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::Span(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::Link(x) => localize_quotes(&mut x.content, quotes, depth),
            Inline::Quoted(q) => {
                let (open, close) = if depth.is_multiple_of(2) {
                    (&quotes.outer_open, &quotes.outer_close)
                } else {
                    (&quotes.inner_open, &quotes.inner_close)
                };
                let mut content = std::mem::take(&mut q.content);
                localize_quotes(&mut content, quotes, depth + 1);
                let mut wrapped = Vec::with_capacity(content.len() + 2);
                wrapped.push(quote_str(open));
                wrapped.extend(content);
                wrapped.push(quote_str(close));
                *inline = Inline::Span(Box::new(crate::pandoc::Span {
                    attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                    content: wrapped,
                    source_info: q.source_info.clone(),
                    attr_source: crate::pandoc::AttrSourceInfo::empty(),
                }));
            }
            _ => {}
        }
    }
}

fn quote_str(text: &str) -> Inline {
    Inline::Str(crate::pandoc::Str {
        text: text.to_string(),
        source_info: quarto_source_map::SourceInfo::generated(quarto_source_map::By::citeproc()),
    })
}

/// [`localize_quotes`] over a bibliography entry's blocks. Unlike citations,
/// bibliography entries keep their `Str` chunks unmerged, as before.
fn localize_quotes_in_blocks(blocks: &mut [Block], quotes: &QuoteConfig) {
    for block in blocks {
        match block {
            Block::Plain(x) => localize_quotes(&mut x.content, quotes, 0),
            Block::Paragraph(x) => localize_quotes(&mut x.content, quotes, 0),
            Block::Div(x) => localize_quotes_in_blocks(&mut x.content, quotes),
            _ => {}
        }
    }
}

/// Merge each run of adjacent `Str` inlines into one, at every level, as
/// Pandoc's builder does for its citeproc output. `to_inlines` emits a
/// `Str` per output fragment, and writers treat each `Str` as a separate
/// chunk: Typst, for one, escapes a `;` delimiter that starts a chunk.
fn merge_adjacent_strs(inlines: &mut Inlines) {
    let mut merged: Inlines = Vec::with_capacity(inlines.len());
    for mut inline in inlines.drain(..) {
        match &mut inline {
            Inline::Emph(x) => merge_adjacent_strs(&mut x.content),
            Inline::Strong(x) => merge_adjacent_strs(&mut x.content),
            Inline::Underline(x) => merge_adjacent_strs(&mut x.content),
            Inline::Strikeout(x) => merge_adjacent_strs(&mut x.content),
            Inline::Superscript(x) => merge_adjacent_strs(&mut x.content),
            Inline::Subscript(x) => merge_adjacent_strs(&mut x.content),
            Inline::SmallCaps(x) => merge_adjacent_strs(&mut x.content),
            Inline::Quoted(x) => merge_adjacent_strs(&mut x.content),
            Inline::Span(x) => merge_adjacent_strs(&mut x.content),
            Inline::Link(x) => merge_adjacent_strs(&mut x.content),
            _ => {}
        }
        match (merged.last_mut(), inline) {
            (Some(Inline::Str(prev)), Inline::Str(next)) => prev.text.push_str(&next.text),
            (_, inline) => merged.push(inline),
        }
    }
    *inlines = merged;
}

/// Wrap each cited item (`Tag::Item`) in a link to its bibliography entry,
/// unless the item already holds a link (a link inside a link is invalid
/// HTML). Prefixes, suffixes and the citation's own delimiters sit outside
/// the items, so they stay unlinked, as in Pandoc.
fn link_cited_items(output: Output) -> Output {
    match output {
        Output::Tagged {
            tag: tag @ Tag::Item { .. },
            child,
        } => {
            let Tag::Item { item_id, .. } = &tag else {
                unreachable!()
            };
            let child = if contains_link(&child) {
                *child
            } else if contains_in_text_rest(&child) {
                link_in_text_rest(*child, &bibliography_anchor(item_id))
            } else {
                link_item_body(*child, &bibliography_anchor(item_id))
            };
            Output::Tagged {
                tag,
                child: Box::new(child),
            }
        }
        Output::Tagged { tag, child } => Output::Tagged {
            tag,
            child: Box::new(link_cited_items(*child)),
        },
        Output::Formatted {
            formatting,
            children,
        } => Output::Formatted {
            formatting,
            children: children.into_iter().map(link_cited_items).collect(),
        },
        Output::InNote(child) => Output::InNote(Box::new(link_cited_items(*child))),
        other => other,
    }
}

/// Link a cited item's own text and leave its prefix and suffix outside
/// the link: `(see <a>Knuth 1984, 97</a>, and elsewhere)`, as Pandoc
/// does. A locator is part of the item, so it stays inside.
fn link_item_body(body: Output, url: &str) -> Output {
    let is_affix = |o: &Output| {
        matches!(
            o,
            Output::Tagged {
                tag: Tag::Prefix | Tag::Suffix,
                ..
            }
        )
    };
    match body {
        Output::Formatted {
            formatting,
            children,
        } if children.iter().any(is_affix) => Output::Formatted {
            formatting,
            children: children
                .into_iter()
                .map(|c| {
                    if is_affix(&c) {
                        c
                    } else {
                        Output::Linked {
                            url: url.to_string(),
                            children: vec![c],
                        }
                    }
                })
                .collect(),
        },
        other => Output::Linked {
            url: url.to_string(),
            children: vec![other],
        },
    }
}

fn contains_in_text_rest(output: &Output) -> bool {
    match output {
        Output::Tagged {
            tag: Tag::InTextRest,
            ..
        } => true,
        Output::Tagged { child, .. } | Output::InNote(child) => contains_in_text_rest(child),
        Output::Formatted { children, .. } | Output::Linked { children, .. } => {
            children.iter().any(contains_in_text_rest)
        }
        Output::Literal(_) | Output::Null => false,
    }
}

/// Link the parenthesized part of an author-in-text cite (`Tag::InTextRest`)
/// and leave the author's name as text: `Knuth (<a>1984</a>)`, as Pandoc
/// does.
fn link_in_text_rest(output: Output, url: &str) -> Output {
    match output {
        Output::Tagged {
            tag: Tag::InTextRest,
            child,
        } => Output::Tagged {
            tag: Tag::InTextRest,
            child: Box::new(link_item_body(*child, url)),
        },
        Output::Tagged { tag, child } => Output::Tagged {
            tag,
            child: Box::new(link_in_text_rest(*child, url)),
        },
        Output::Formatted {
            formatting,
            children,
        } => Output::Formatted {
            formatting,
            children: children
                .into_iter()
                .map(|c| link_in_text_rest(c, url))
                .collect(),
        },
        Output::InNote(child) => Output::InNote(Box::new(link_in_text_rest(*child, url))),
        other => other,
    }
}

fn contains_link(output: &Output) -> bool {
    match output {
        Output::Linked { .. } => true,
        Output::Tagged { child, .. } | Output::InNote(child) => contains_link(child),
        Output::Formatted { children, .. } => children.iter().any(contains_link),
        Output::Literal(_) | Output::Null => false,
    }
}

/// The in-document anchor of a reference's bibliography entry.
fn bibliography_anchor(item_id: &str) -> String {
    format!("#ref-{item_id}")
}

/// Give the links [`link_cited_items`] made `role="doc-biblioref"`, the
/// DPUB-ARIA role Pandoc puts on citation links. CSL-generated links
/// (URLs, DOIs) never target a `#ref-` anchor, so the target identifies
/// ours.
fn mark_bibliography_links(inlines: &mut [Inline]) {
    for inline in inlines.iter_mut() {
        match inline {
            Inline::Link(link) => {
                if link.target.0.starts_with("#ref-") && link.attr.2.get("role").is_none() {
                    link.attr
                        .2
                        .insert("role".to_string(), "doc-biblioref".to_string());
                }
                mark_bibliography_links(&mut link.content);
            }
            Inline::Emph(x) => mark_bibliography_links(&mut x.content),
            Inline::Strong(x) => mark_bibliography_links(&mut x.content),
            Inline::Underline(x) => mark_bibliography_links(&mut x.content),
            Inline::Strikeout(x) => mark_bibliography_links(&mut x.content),
            Inline::Superscript(x) => mark_bibliography_links(&mut x.content),
            Inline::Subscript(x) => mark_bibliography_links(&mut x.content),
            Inline::SmallCaps(x) => mark_bibliography_links(&mut x.content),
            Inline::Quoted(x) => mark_bibliography_links(&mut x.content),
            Inline::Span(x) => mark_bibliography_links(&mut x.content),
            _ => {}
        }
    }
}

/// Transform blocks, replacing Cite inlines with rendered content.
fn transform_blocks(
    blocks: &mut Vec<Block>,
    rendered: &RenderedCitations,
    citation_index: &mut usize,
) {
    for block in blocks.iter_mut() {
        transform_block(block, rendered, citation_index);
    }
}

/// Transform a single block.
fn transform_block(block: &mut Block, rendered: &RenderedCitations, citation_index: &mut usize) {
    match block {
        Block::Paragraph(p) => {
            transform_inlines(&mut p.content, rendered, citation_index);
        }
        Block::Plain(p) => {
            transform_inlines(&mut p.content, rendered, citation_index);
        }
        Block::Header(h) => {
            transform_inlines(&mut h.content, rendered, citation_index);
        }
        Block::BlockQuote(bq) => {
            transform_blocks(&mut bq.content, rendered, citation_index);
        }
        Block::OrderedList(ol) => {
            for item in &mut ol.content {
                transform_blocks(item, rendered, citation_index);
            }
        }
        Block::BulletList(bl) => {
            for item in &mut bl.content {
                transform_blocks(item, rendered, citation_index);
            }
        }
        Block::DefinitionList(dl) => {
            for (term, defs) in &mut dl.content {
                transform_inlines(term, rendered, citation_index);
                for def in defs {
                    transform_blocks(def, rendered, citation_index);
                }
            }
        }
        Block::Div(d) => {
            transform_blocks(&mut d.content, rendered, citation_index);
        }
        Block::Figure(f) => {
            if let Some(ref mut short) = f.caption.short {
                transform_inlines(short, rendered, citation_index);
            }
            if let Some(ref mut long) = f.caption.long {
                transform_blocks(long, rendered, citation_index);
            }
            transform_blocks(&mut f.content, rendered, citation_index);
        }
        Block::Table(t) => {
            if let Some(ref mut short) = t.caption.short {
                transform_inlines(short, rendered, citation_index);
            }
            if let Some(ref mut long) = t.caption.long {
                transform_blocks(long, rendered, citation_index);
            }
            for row in &mut t.head.rows {
                for cell in &mut row.cells {
                    transform_blocks(&mut cell.content, rendered, citation_index);
                }
            }
            for body in &mut t.bodies {
                for row in &mut body.body {
                    for cell in &mut row.cells {
                        transform_blocks(&mut cell.content, rendered, citation_index);
                    }
                }
            }
            for row in &mut t.foot.rows {
                for cell in &mut row.cells {
                    transform_blocks(&mut cell.content, rendered, citation_index);
                }
            }
        }
        Block::LineBlock(lb) => {
            for line in &mut lb.content {
                transform_inlines(line, rendered, citation_index);
            }
        }
        // See the matching arms in `collect_citations_from_block`.
        Block::NoteDefinitionPara(def) => {
            transform_inlines(&mut def.content, rendered, citation_index);
        }
        Block::NoteDefinitionFencedBlock(def) => {
            transform_blocks(&mut def.content, rendered, citation_index);
        }
        // See the matching arm in `collect_citations_from_block` for why
        // this is needed: a Callout/FloatRefTarget/etc. must be descended
        // into or its `Cite` nodes never get replaced with resolved text.
        Block::Custom(node) => {
            for slot in node.slots.values_mut() {
                match slot {
                    Slot::Block(b) => transform_block(b, rendered, citation_index),
                    Slot::Blocks(bs) => transform_blocks(bs, rendered, citation_index),
                    Slot::Inline(i) => transform_inline_slot(i, rendered, citation_index),
                    Slot::Inlines(is) => transform_inlines(is, rendered, citation_index),
                }
            }
        }
        _ => {}
    }
}

/// Transform a custom node's single-inline slot. A resolved `Cite` that
/// does not keep its node may expand to several inlines, which a single
/// slot can hold only inside an attribute-less `Span`.
fn transform_inline_slot(
    inline: &mut Inline,
    rendered: &RenderedCitations,
    citation_index: &mut usize,
) {
    let mut one = vec![inline.clone()];
    transform_inlines(&mut one, rendered, citation_index);
    *inline = if one.len() == 1 {
        one.pop().unwrap()
    } else {
        Inline::Span(Box::new(crate::pandoc::Span {
            attr: quarto_pandoc_types::empty_attr(),
            content: one,
            source_info: quarto_source_map::SourceInfo::generated(quarto_source_map::By::citeproc()),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
        }))
    };
}

/// Transform inlines, replacing Cite with rendered content.
fn transform_inlines(
    inlines: &mut Vec<Inline>,
    rendered: &RenderedCitations,
    citation_index: &mut usize,
) {
    let mut i = 0;
    while i < inlines.len() {
        match &mut inlines[i] {
            Inline::Cite(cite) => {
                let Some(content) = rendered.content.get(*citation_index) else {
                    i += 1;
                    continue;
                };
                *citation_index += 1;
                if rendered.keep_cite_nodes {
                    cite.content = content.clone();
                    i += 1;
                } else {
                    inlines.splice(i..=i, content.iter().cloned());
                    i += content.len();
                }
            }
            Inline::Emph(e) => {
                transform_inlines(&mut e.content, rendered, citation_index);
                i += 1;
            }
            Inline::Strong(s) => {
                transform_inlines(&mut s.content, rendered, citation_index);
                i += 1;
            }
            Inline::Underline(u) => {
                transform_inlines(&mut u.content, rendered, citation_index);
                i += 1;
            }
            Inline::Strikeout(s) => {
                transform_inlines(&mut s.content, rendered, citation_index);
                i += 1;
            }
            Inline::Superscript(s) => {
                transform_inlines(&mut s.content, rendered, citation_index);
                i += 1;
            }
            Inline::Subscript(s) => {
                transform_inlines(&mut s.content, rendered, citation_index);
                i += 1;
            }
            Inline::SmallCaps(s) => {
                transform_inlines(&mut s.content, rendered, citation_index);
                i += 1;
            }
            Inline::Quoted(q) => {
                transform_inlines(&mut q.content, rendered, citation_index);
                i += 1;
            }
            Inline::Link(l) => {
                transform_inlines(&mut l.content, rendered, citation_index);
                i += 1;
            }
            Inline::Span(s) => {
                transform_inlines(&mut s.content, rendered, citation_index);
                i += 1;
            }
            Inline::Note(n) => {
                transform_blocks(&mut n.content, rendered, citation_index);
                i += 1;
            }
            Inline::Custom(node) => {
                for slot in node.slots.values_mut() {
                    match slot {
                        Slot::Block(b) => transform_block(b, rendered, citation_index),
                        Slot::Blocks(bs) => transform_blocks(bs, rendered, citation_index),
                        Slot::Inline(inner) => {
                            transform_inline_slot(inner, rendered, citation_index)
                        }
                        Slot::Inlines(is) => transform_inlines(is, rendered, citation_index),
                    }
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
}

/// Generate bibliography blocks.
///
/// Exposed (book-projects P6) so the project-wide merge can format the
/// merged bibliography through the same `Div`-wrapping shape a chapter's
/// own per-document pass uses.
pub fn generate_bibliography(processor: &mut Processor) -> Result<Vec<Block>, CiteprocFilterError> {
    let entries = processor
        .generate_bibliography_to_outputs()
        .map_err(|e| CiteprocFilterError::ProcessingError(e.to_string()))?;

    if entries.is_empty() {
        return Ok(vec![]);
    }

    // Convert each entry to blocks
    let quotes = processor.get_quote_config();
    // American English puts a period or comma inside a closing quote
    // (the locale's `punctuation-in-quote`): “Literate Programming.”
    let punctuation_in_quote = processor.punctuation_in_quote();
    let mut bib_blocks = Vec::new();
    for (id, output) in entries {
        let output = if punctuation_in_quote {
            move_punctuation_inside_quotes(output)
        } else {
            output
        };
        let mut blocks = output.to_blocks();
        localize_quotes_in_blocks(&mut blocks, &quotes);
        if !blocks.is_empty() {
            // Wrap each entry in a Div with the reference ID
            // Attr is a tuple: (id, classes, attributes)
            let entry_div = Block::Div(Box::new(Div {
                attr: (
                    format!("ref-{}", id),
                    vec!["csl-entry".to_string()],
                    hashlink::LinkedHashMap::new(),
                )
                    .into(),
                content: blocks,
                source_info: quarto_source_map::SourceInfo::generated(
                    quarto_source_map::By::citeproc(),
                ),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            }));
            bib_blocks.push(entry_div);
        }
    }

    Ok(bib_blocks)
}

/// Recursively find a Div with id="refs", searching into nested Div content.
fn find_refs_div(blocks: &mut [Block]) -> Option<&mut Div> {
    for block in blocks.iter_mut() {
        if let Block::Div(d) = block {
            if d.attr.0 == "refs" {
                return Some(d);
            }
            if let Some(found) = find_refs_div(&mut d.content) {
                return Some(found);
            }
        }
    }
    None
}

/// Whether `blocks` hold a Div with id="refs", at any depth of nested Divs.
///
/// A book's references chapter is, as in Quarto 1, a chapter that carries
/// this div; the book orchestrator uses this to find it when
/// `book.references` does not name one.
pub fn contains_refs_div(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| match block {
        Block::Div(d) => d.attr.0 == "refs" || contains_refs_div(&d.content),
        _ => false,
    })
}

/// Insert bibliography into the document.
///
/// If a Div with id="refs" exists, replace its contents.
/// Otherwise, append a new Div at the end of the document.
///
/// Exposed (book-projects P6) so the book orchestrator can replace a
/// designated references chapter's own (unmerged) bibliography div with
/// the project-wide merged one, using the identical find-or-append shape.
pub fn insert_bibliography(blocks: &mut Vec<Block>, bib_blocks: Vec<Block>) {
    // Look for an existing #refs div, searching recursively into nested
    // Divs. A chapter's own citeproc pass runs before AstTransformsStage,
    // so its #refs div is still top-level; but book-projects P6 splices
    // into a paused AST captured after SectionizeTransform has already
    // wrapped headings + content into nested section Divs, so the #refs
    // div may be nested one (or more) levels deep by then.
    if let Some(d) = find_refs_div(blocks) {
        // Replace contents of existing #refs div
        d.content = bib_blocks;
        // Add required classes if not present
        if !d.attr.1.contains(&"references".to_string()) {
            d.attr.1.push("references".to_string());
        }
        if !d.attr.1.contains(&"csl-bib-body".to_string()) {
            d.attr.1.push("csl-bib-body".to_string());
        }
        return;
    }

    // No #refs div found, create one at the end
    let refs_div = Block::Div(Box::new(Div {
        attr: (
            "refs".to_string(),
            vec!["references".to_string(), "csl-bib-body".to_string()],
            hashlink::LinkedHashMap::new(),
        )
            .into(),
        content: bib_blocks,
        source_info: quarto_source_map::SourceInfo::generated(quarto_source_map::By::citeproc()),
        attr_source: crate::pandoc::AttrSourceInfo::empty(),
    }));
    blocks.push(refs_div);
}

/// The `reference-section-title` heading for a bibliography appended to a
/// document without a `#refs` div, with the level, id, and class Pandoc's
/// citeproc gives it (issue #1674). `None` when the title is unset or blank.
///
/// Not for HTML: there the appendix (`quarto-core`'s `appendix.rs`) reads the
/// option and writes the heading.
fn reference_section_heading(meta: &ConfigValue) -> Option<Block> {
    let title = meta.get("reference-section-title")?;
    let text = title.as_plain_text()?;
    if text.trim().is_empty() {
        return None;
    }
    // Front matter is parsed as markdown; a `_quarto.yml` string is literal.
    let content = match &title.value {
        ConfigValueKind::PandocInlines(inlines) => inlines.clone(),
        _ => vec![Inline::Str(crate::pandoc::Str {
            text,
            source_info: title.source_info.clone(),
        })],
    };
    Some(Block::Header(Box::new(Header {
        level: 1,
        attr: (
            "bibliography".to_string(),
            vec!["unnumbered".to_string()],
            hashlink::LinkedHashMap::new(),
        )
            .into(),
        content,
        source_info: quarto_source_map::SourceInfo::generated(quarto_source_map::By::citeproc()),
        attr_source: crate::pandoc::AttrSourceInfo::empty(),
    })))
}

/// Whether the processor's CSL style sets its bibliography with a hanging
/// indent (`<bibliography hanging-indent="true">`).
pub fn style_has_hanging_indent(processor: &Processor) -> bool {
    processor
        .style
        .bibliography
        .as_ref()
        .is_some_and(|layout| layout.hanging_indent)
}

/// Add the `hanging-indent` class to the `#refs` div, as Pandoc does for a
/// style whose bibliography has `hanging-indent="true"`. The HTML styles
/// indent `.hanging-indent div.csl-entry`.
pub fn mark_hanging_indent(blocks: &mut [Block]) {
    if let Some(d) = find_refs_div(blocks)
        && !d.attr.1.iter().any(|c| c == "hanging-indent")
    {
        d.attr.1.push("hanging-indent".to_string());
    }
}

/// Extract citeproc configuration from document metadata.
///
/// Exposed (book-projects P6) so the project-wide bibliography merge can
/// read the references chapter's own `csl`/`bibliography` declarations
/// when building the merged `Processor`.
pub fn extract_config(pandoc: &Pandoc) -> CiteprocConfig {
    let meta = &pandoc.meta;
    let mut config = CiteprocConfig::default();

    // Helper to get a string value from metadata
    fn get_meta_string(meta: &ConfigValue, key: &str) -> Option<String> {
        if let ConfigValueKind::Map(entries) = &meta.value {
            for entry in entries {
                if entry.key == key {
                    // Try as string first
                    if let Some(s) = entry.value.as_str() {
                        return Some(s.to_string());
                    }
                    // Try as inlines
                    if let ConfigValueKind::PandocInlines(content) = &entry.value.value {
                        return Some(inlines_to_text(content));
                    }
                    return None;
                }
            }
        }
        None
    }

    // Helper to get a boolean value from metadata
    fn get_meta_bool(meta: &ConfigValue, key: &str) -> Option<bool> {
        if let ConfigValueKind::Map(entries) = &meta.value {
            for entry in entries {
                if entry.key == key {
                    if let ConfigValueKind::Scalar {
                        yaml: yaml_rust2::Yaml::Boolean(value),
                        ..
                    } = &entry.value.value
                    {
                        return Some(*value);
                    }
                    return None;
                }
            }
        }
        None
    }

    // Helper to get a string list from metadata
    fn get_meta_string_list(meta: &ConfigValue, key: &str) -> Vec<String> {
        if let ConfigValueKind::Map(entries) = &meta.value {
            for entry in entries {
                if entry.key == key {
                    // Try as string first
                    if let Some(s) = entry.value.as_str() {
                        return vec![s.to_string()];
                    }
                    // Try as inlines
                    if let ConfigValueKind::PandocInlines(content) = &entry.value.value {
                        return vec![inlines_to_text(content)];
                    }
                    // Try as array
                    if let ConfigValueKind::Array(items) = &entry.value.value {
                        return items
                            .iter()
                            .filter_map(|item| {
                                if let Some(s) = item.as_str() {
                                    return Some(s.to_string());
                                }
                                if let ConfigValueKind::PandocInlines(content) = &item.value {
                                    return Some(inlines_to_text(content));
                                }
                                None
                            })
                            .collect();
                    }
                    return vec![];
                }
            }
        }
        vec![]
    }

    // Extract configuration values
    config.csl = get_meta_string(meta, "csl");
    config.bibliography = get_meta_string_list(meta, "bibliography");
    config.lang = get_meta_string(meta, "lang");
    config.link_citations = get_meta_bool(meta, "link-citations").unwrap_or(false);
    config.link_bibliography = get_meta_bool(meta, "link-bibliography").unwrap_or(true);
    config.nocite = get_meta_string_list(meta, "nocite");
    config.suppress_bibliography = get_meta_bool(meta, "suppress-bibliography").unwrap_or(false);

    // Extract inline references from metadata
    config.references = extract_references(meta);

    config
}

/// Extract inline references from the 'references' metadata field.
fn extract_references(meta: &ConfigValue) -> Vec<Reference> {
    let ConfigValueKind::Map(entries) = &meta.value else {
        return vec![];
    };

    let references_list = entries
        .iter()
        .find(|e| e.key == "references")
        .and_then(|e| {
            if let ConfigValueKind::Array(items) = &e.value.value {
                Some(items)
            } else {
                None
            }
        });

    let Some(items) = references_list else {
        return vec![];
    };

    items.iter().filter_map(meta_to_reference).collect()
}

/// Convert a metadata map to a Reference.
fn meta_to_reference(meta: &ConfigValue) -> Option<Reference> {
    use quarto_citeproc::reference::StringOrNumber;

    let ConfigValueKind::Map(entries) = &meta.value else {
        return None;
    };

    // Helper to get a string from an entry
    let get_string = |key: &str| -> Option<String> {
        entries.iter().find(|e| e.key == key).and_then(|e| {
            if let Some(s) = e.value.as_str() {
                return Some(s.to_string());
            }
            if let ConfigValueKind::PandocInlines(content) = &e.value.value {
                return Some(inlines_to_text(content));
            }
            None
        })
    };

    // Get the required ID field
    let id = get_string("id")?;

    // Get the type field (defaults to "article")
    let ref_type = get_string("type").unwrap_or_else(|| "article".to_string());

    // Build the reference with direct field assignment
    let reference = Reference {
        id,
        ref_type,
        title: get_string("title"),
        title_short: get_string("title-short"),
        container_title: get_string("container-title"),
        container_title_short: get_string("container-title-short"),
        collection_title: get_string("collection-title"),
        publisher: get_string("publisher"),
        publisher_place: get_string("publisher-place"),
        edition: get_string("edition").map(StringOrNumber::String),
        volume: get_string("volume").map(StringOrNumber::String),
        issue: get_string("issue").map(StringOrNumber::String),
        page: get_string("page"),
        page_first: get_string("page-first"),
        number_of_pages: get_string("number-of-pages").map(StringOrNumber::String),
        chapter: get_string("chapter").map(StringOrNumber::String),
        abstract_: get_string("abstract"),
        doi: get_string("DOI"),
        isbn: get_string("ISBN"),
        issn: get_string("ISSN"),
        url: get_string("URL"),
        note: get_string("note"),
        language: get_string("language"),
        source: get_string("source"),
        author: extract_names(entries, "author"),
        editor: extract_names(entries, "editor"),
        translator: extract_names(entries, "translator"),
        container_author: extract_names(entries, "container-author"),
        collection_editor: extract_names(entries, "collection-editor"),
        director: extract_names(entries, "director"),
        interviewer: extract_names(entries, "interviewer"),
        recipient: extract_names(entries, "recipient"),
        reviewed_author: extract_names(entries, "reviewed-author"),
        composer: extract_names(entries, "composer"),
        issued: extract_date(entries, "issued"),
        accessed: extract_date(entries, "accessed"),
        event_date: extract_date(entries, "event-date"),
        original_date: extract_date(entries, "original-date"),
        submitted: extract_date(entries, "submitted"),
        other: hashlink::LinkedHashMap::new(),
        disambiguation: None,
    };

    Some(reference)
}

/// Extract names from a metadata entry.
fn extract_names(
    entries: &[ConfigMapEntry],
    key: &str,
) -> Option<Vec<quarto_citeproc::reference::Name>> {
    use quarto_citeproc::reference::Name;

    let entry = entries.iter().find(|e| e.key == key)?;

    let ConfigValueKind::Array(names_list) = &entry.value.value else {
        return None;
    };

    let names: Vec<Name> = names_list
        .iter()
        .filter_map(|item| {
            let ConfigValueKind::Map(name_entries) = &item.value else {
                return None;
            };

            let get_name_part = |key: &str| -> Option<String> {
                name_entries.iter().find(|e| e.key == key).and_then(|e| {
                    if let Some(s) = e.value.as_str() {
                        return Some(s.to_string());
                    }
                    if let ConfigValueKind::PandocInlines(content) = &e.value.value {
                        return Some(inlines_to_text(content));
                    }
                    None
                })
            };

            let family = get_name_part("family");
            let given = get_name_part("given");
            let literal = get_name_part("literal");

            if family.is_some() || given.is_some() || literal.is_some() {
                Some(Name {
                    family,
                    given,
                    literal,
                    dropping_particle: get_name_part("dropping-particle"),
                    non_dropping_particle: get_name_part("non-dropping-particle"),
                    suffix: get_name_part("suffix"),
                    comma_suffix: None,
                    static_ordering: None,
                    parse_names: None,
                })
            } else {
                None
            }
        })
        .collect();

    if names.is_empty() { None } else { Some(names) }
}

/// Extract a date from a metadata entry.
fn extract_date(
    entries: &[ConfigMapEntry],
    key: &str,
) -> Option<quarto_citeproc::reference::DateVariable> {
    use quarto_citeproc::reference::DateVariable;

    let entry = entries.iter().find(|e| e.key == key)?;

    let date_entries = match &entry.value.value {
        ConfigValueKind::Map(date_entries) => date_entries,
        // A date written as one value: `issued: 2020`, `issued: 2020-03-05`.
        ConfigValueKind::Scalar {
            yaml: yaml_rust2::Yaml::Integer(year),
            ..
        } => return parse_edtf_date(&year.to_string()),
        _ => return parse_edtf_date(&entry.value.as_plain_text()?),
    };

    // Look for date-parts
    let date_parts_entry = date_entries.iter().find(|e| e.key == "date-parts")?;
    let ConfigValueKind::Array(outer_list) = &date_parts_entry.value.value else {
        return None;
    };

    // date-parts is a list of lists: [[year, month, day], [end_year, end_month, end_day]]
    let date_parts: Vec<Vec<i32>> = outer_list
        .iter()
        .filter_map(|inner| {
            let ConfigValueKind::Array(parts_list) = &inner.value else {
                return None;
            };

            let nums: Vec<i32> = parts_list
                .iter()
                .filter_map(|p| {
                    // Try integer first (years like 2019 are parsed as integers by YAML)
                    if let ConfigValueKind::Scalar {
                        yaml: yaml_rust2::Yaml::Integer(i),
                        ..
                    } = &p.value
                    {
                        return i32::try_from(*i).ok();
                    }
                    if let Some(s) = p.as_str() {
                        return s.parse().ok();
                    }
                    if let ConfigValueKind::PandocInlines(content) = &p.value {
                        return inlines_to_text(content).parse().ok();
                    }
                    None
                })
                .collect();

            if nums.is_empty() { None } else { Some(nums) }
        })
        .collect();

    if date_parts.is_empty() {
        None
    } else {
        Some(DateVariable {
            date_parts: Some(date_parts),
            literal: None,
            raw: None,
            season: None,
            circa: None,
        })
    }
}

/// Parse a date written as text, in the EDTF subset Pandoc accepts for a
/// reference's date (issue #1740): `YYYY`, `YYYY-MM`, or `YYYY-MM-DD` (a time
/// after `T` is dropped), or two of those as a `start/end` range, where an
/// empty end leaves the range open. A trailing `~` marks the date as
/// approximate; a trailing `?` is accepted and ignored. Any other text is no
/// date, so the reference renders as undated, as in Pandoc.
fn parse_edtf_date(text: &str) -> Option<quarto_citeproc::reference::DateVariable> {
    fn number(digits: &str, len: usize) -> Option<i32> {
        (digits.len() == len && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse().ok())?
    }
    fn parts(date: &str) -> Option<Vec<i32>> {
        let date = date.trim_end_matches(['~', '?']);
        let date = date.split_once('T').map_or(date, |(day, _time)| day);
        let mut fields = date.split('-');
        let mut parts = vec![number(fields.next()?, 4)?];
        for field in fields {
            parts.push(number(field, 2)?);
        }
        (parts.len() <= 3).then_some(parts)
    }

    let text = text.trim();
    let date_parts = match text.split_once('/') {
        None => vec![parts(text)?],
        // The processor reads an end year of 0 as an open range.
        Some((start, "")) => vec![parts(start)?, vec![0]],
        Some((start, end)) => vec![parts(start)?, parts(end)?],
    };
    Some(quarto_citeproc::reference::DateVariable {
        date_parts: Some(date_parts),
        literal: None,
        raw: None,
        season: None,
        circa: text.contains('~').then_some(true),
    })
}

/// Convert inlines to plain text (for metadata extraction).
fn inlines_to_text(inlines: &[crate::pandoc::Inline]) -> String {
    use crate::pandoc::Inline;

    let mut result = String::new();
    for inline in inlines {
        match inline {
            Inline::Str(s) => result.push_str(&s.text),
            Inline::Space(_) => result.push(' '),
            Inline::SoftBreak(_) => result.push(' '),
            Inline::LineBreak(_) => result.push('\n'),
            Inline::Emph(e) => result.push_str(&inlines_to_text(&e.content)),
            Inline::Strong(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Underline(u) => result.push_str(&inlines_to_text(&u.content)),
            Inline::Strikeout(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Superscript(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Subscript(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::SmallCaps(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Quoted(q) => result.push_str(&inlines_to_text(&q.content)),
            Inline::Link(l) => result.push_str(&inlines_to_text(&l.content)),
            Inline::Span(s) => result.push_str(&inlines_to_text(&s.content)),
            Inline::Code(c) => result.push_str(&c.text),
            Inline::Math(m) => result.push_str(&m.text),
            Inline::RawInline(r) => result.push_str(&r.text),
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pandoc::{
        Code, CustomNode, Emph, LineBreak, Math, MathType, QuoteType, Quoted, RawInline, SmallCaps,
        SoftBreak, Space, Strikeout, Strong, Subscript, Superscript, Underline,
    };
    use quarto_system_runtime::NativeRuntime;

    // Helper to create a default SourceInfo for tests
    fn si() -> quarto_source_map::SourceInfo {
        quarto_source_map::SourceInfo::for_test()
    }

    // Helper to create a Str inline
    fn str_inline(text: &str) -> Inline {
        Inline::Str(crate::pandoc::Str {
            text: text.to_string(),
            source_info: si(),
        })
    }

    #[test]
    fn test_default_config() {
        let config = CiteprocConfig::default();
        assert!(config.csl.is_none());
        assert!(config.bibliography.is_empty());
        assert!(!config.link_citations);
        assert!(config.link_bibliography);
        assert!(!config.suppress_bibliography);
    }

    #[test]
    fn test_default_csl_style_loads() {
        // Verify the embedded CSL style can be parsed
        let style = parse_csl(DEFAULT_CSL_STYLE);
        assert!(
            style.is_ok(),
            "Failed to parse default CSL style: {:?}",
            style.err()
        );
    }

    // Tests for inlines_to_text function
    #[test]
    fn test_inlines_to_text_str() {
        let inlines = vec![str_inline("Hello World")];
        assert_eq!(inlines_to_text(&inlines), "Hello World");
    }

    #[test]
    fn test_inlines_to_text_space() {
        let inlines = vec![
            str_inline("Hello"),
            Inline::Space(Space { source_info: si() }),
            str_inline("World"),
        ];
        assert_eq!(inlines_to_text(&inlines), "Hello World");
    }

    #[test]
    fn test_inlines_to_text_soft_break() {
        let inlines = vec![
            str_inline("Line1"),
            Inline::SoftBreak(SoftBreak { source_info: si() }),
            str_inline("Line2"),
        ];
        assert_eq!(inlines_to_text(&inlines), "Line1 Line2");
    }

    #[test]
    fn test_inlines_to_text_line_break() {
        let inlines = vec![
            str_inline("Line1"),
            Inline::LineBreak(LineBreak { source_info: si() }),
            str_inline("Line2"),
        ];
        assert_eq!(inlines_to_text(&inlines), "Line1\nLine2");
    }

    #[test]
    fn test_inlines_to_text_emph() {
        let inlines = vec![Inline::Emph(Emph {
            content: vec![str_inline("emphasized")],
            source_info: si(),
        })];
        assert_eq!(inlines_to_text(&inlines), "emphasized");
    }

    #[test]
    fn test_inlines_to_text_strong() {
        let inlines = vec![Inline::Strong(Strong {
            content: vec![str_inline("bold")],
            source_info: si(),
        })];
        assert_eq!(inlines_to_text(&inlines), "bold");
    }

    #[test]
    fn test_inlines_to_text_underline() {
        let inlines = vec![Inline::Underline(Underline {
            content: vec![str_inline("underlined")],
            source_info: si(),
        })];
        assert_eq!(inlines_to_text(&inlines), "underlined");
    }

    #[test]
    fn test_inlines_to_text_strikeout() {
        let inlines = vec![Inline::Strikeout(Strikeout {
            content: vec![str_inline("struck")],
            source_info: si(),
        })];
        assert_eq!(inlines_to_text(&inlines), "struck");
    }

    #[test]
    fn test_inlines_to_text_superscript() {
        let inlines = vec![Inline::Superscript(Superscript {
            content: vec![str_inline("2")],
            source_info: si(),
        })];
        assert_eq!(inlines_to_text(&inlines), "2");
    }

    #[test]
    fn test_inlines_to_text_subscript() {
        let inlines = vec![Inline::Subscript(Subscript {
            content: vec![str_inline("i")],
            source_info: si(),
        })];
        assert_eq!(inlines_to_text(&inlines), "i");
    }

    #[test]
    fn test_inlines_to_text_smallcaps() {
        let inlines = vec![Inline::SmallCaps(SmallCaps {
            content: vec![str_inline("text")],
            source_info: si(),
        })];
        assert_eq!(inlines_to_text(&inlines), "text");
    }

    #[test]
    fn test_inlines_to_text_quoted() {
        let inlines = vec![Inline::Quoted(Box::new(Quoted {
            quote_type: QuoteType::DoubleQuote,
            content: vec![str_inline("quoted")],
            source_info: si(),
        }))];
        assert_eq!(inlines_to_text(&inlines), "quoted");
    }

    #[test]
    fn test_inlines_to_text_code() {
        let inlines = vec![Inline::Code(Box::new(Code {
            attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
            text: "println!".to_string(),
            source_info: si(),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
        }))];
        assert_eq!(inlines_to_text(&inlines), "println!");
    }

    #[test]
    fn test_inlines_to_text_math() {
        let inlines = vec![Inline::Math(Box::new(Math {
            math_type: MathType::InlineMath,
            text: "x^2".to_string(),
            source_info: si(),
            text_source: None,
        }))];
        assert_eq!(inlines_to_text(&inlines), "x^2");
    }

    #[test]
    fn test_inlines_to_text_raw_inline() {
        let inlines = vec![Inline::RawInline(Box::new(RawInline {
            format: "html".to_string(),
            text: "<b>raw</b>".to_string(),
            source_info: si(),
        }))];
        assert_eq!(inlines_to_text(&inlines), "<b>raw</b>");
    }

    #[test]
    fn test_inlines_to_text_link() {
        let inlines = vec![Inline::Link(Box::new(crate::pandoc::Link {
            attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
            content: vec![str_inline("link text")],
            target: ("https://example.com".to_string(), String::new()),
            source_info: si(),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
            target_source: crate::pandoc::TargetSourceInfo::empty(),
        }))];
        assert_eq!(inlines_to_text(&inlines), "link text");
    }

    #[test]
    fn test_inlines_to_text_span() {
        let inlines = vec![Inline::Span(Box::new(crate::pandoc::Span {
            attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
            content: vec![str_inline("span content")],
            source_info: si(),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
        }))];
        assert_eq!(inlines_to_text(&inlines), "span content");
    }

    #[test]
    fn test_inlines_to_text_nested() {
        // Test nested formatting: Strong inside Emph
        let inlines = vec![Inline::Emph(Emph {
            content: vec![
                str_inline("italic "),
                Inline::Strong(Strong {
                    content: vec![str_inline("and bold")],
                    source_info: si(),
                }),
            ],
            source_info: si(),
        })];
        assert_eq!(inlines_to_text(&inlines), "italic and bold");
    }

    #[test]
    fn test_inlines_to_text_complex() {
        // Complex example with multiple inline types
        let inlines = vec![
            str_inline("Hello"),
            Inline::Space(Space { source_info: si() }),
            Inline::Emph(Emph {
                content: vec![str_inline("world")],
                source_info: si(),
            }),
            str_inline("!"),
            Inline::Space(Space { source_info: si() }),
            Inline::Code(Box::new(Code {
                attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                text: "code".to_string(),
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            })),
        ];
        assert_eq!(inlines_to_text(&inlines), "Hello world! code");
    }

    #[test]
    fn test_inlines_to_text_empty() {
        let inlines: Vec<Inline> = vec![];
        assert_eq!(inlines_to_text(&inlines), "");
    }

    // Helper to create a ConfigValue with a Map containing entries
    fn meta_map(entries: Vec<(&str, ConfigValue)>) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::Map(
                entries
                    .into_iter()
                    .map(|(key, value)| ConfigMapEntry {
                        key: key.to_string(),
                        key_source: quarto_source_map::SourceInfo::for_test(),
                        value,
                    })
                    .collect(),
            ),
            source_info: quarto_source_map::SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::config_value::MergeOp::default(),
        }
    }

    // Helper to create a string ConfigValue
    fn meta_string(s: &str) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::scalar(yaml_rust2::Yaml::String(s.to_string())),
            source_info: quarto_source_map::SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::config_value::MergeOp::default(),
        }
    }

    // Helper to create a boolean ConfigValue
    fn meta_bool(b: bool) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::scalar(yaml_rust2::Yaml::Boolean(b)),
            source_info: quarto_source_map::SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::config_value::MergeOp::default(),
        }
    }

    // Helper to create an array ConfigValue
    fn meta_array(items: Vec<ConfigValue>) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::Array(items),
            source_info: quarto_source_map::SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::config_value::MergeOp::default(),
        }
    }

    // Helper to create a Pandoc document with metadata
    fn pandoc_with_meta(meta: ConfigValue) -> Pandoc {
        Pandoc {
            meta,
            blocks: vec![],
        }
    }

    // Tests for extract_config function
    #[test]
    fn test_extract_config_empty() {
        let pandoc = pandoc_with_meta(meta_map(vec![]));
        let config = extract_config(&pandoc);
        assert!(config.csl.is_none());
        assert!(config.bibliography.is_empty());
        assert!(config.lang.is_none());
        assert!(!config.link_citations);
        assert!(config.link_bibliography);
        assert!(!config.suppress_bibliography);
    }

    #[test]
    fn test_extract_config_csl() {
        let pandoc = pandoc_with_meta(meta_map(vec![("csl", meta_string("my-style.csl"))]));
        let config = extract_config(&pandoc);
        assert_eq!(config.csl, Some("my-style.csl".to_string()));
    }

    #[test]
    fn test_extract_config_bibliography_single() {
        let pandoc = pandoc_with_meta(meta_map(vec![("bibliography", meta_string("refs.bib"))]));
        let config = extract_config(&pandoc);
        assert_eq!(config.bibliography, vec!["refs.bib".to_string()]);
    }

    #[test]
    fn test_extract_config_bibliography_array() {
        let pandoc = pandoc_with_meta(meta_map(vec![(
            "bibliography",
            meta_array(vec![meta_string("refs1.bib"), meta_string("refs2.bib")]),
        )]));
        let config = extract_config(&pandoc);
        assert_eq!(
            config.bibliography,
            vec!["refs1.bib".to_string(), "refs2.bib".to_string()]
        );
    }

    #[test]
    fn test_extract_config_lang() {
        let pandoc = pandoc_with_meta(meta_map(vec![("lang", meta_string("en-US"))]));
        let config = extract_config(&pandoc);
        assert_eq!(config.lang, Some("en-US".to_string()));
    }

    #[test]
    fn test_extract_config_link_citations_true() {
        let pandoc = pandoc_with_meta(meta_map(vec![("link-citations", meta_bool(true))]));
        let config = extract_config(&pandoc);
        assert!(config.link_citations);
    }

    #[test]
    fn test_extract_config_link_citations_false() {
        let pandoc = pandoc_with_meta(meta_map(vec![("link-citations", meta_bool(false))]));
        let config = extract_config(&pandoc);
        assert!(!config.link_citations);
    }

    #[test]
    fn test_extract_config_link_bibliography_false() {
        let pandoc = pandoc_with_meta(meta_map(vec![("link-bibliography", meta_bool(false))]));
        let config = extract_config(&pandoc);
        assert!(!config.link_bibliography);
    }

    #[test]
    fn test_extract_config_suppress_bibliography() {
        let pandoc = pandoc_with_meta(meta_map(vec![("suppress-bibliography", meta_bool(true))]));
        let config = extract_config(&pandoc);
        assert!(config.suppress_bibliography);
    }

    #[test]
    fn test_extract_config_nocite_single() {
        let pandoc = pandoc_with_meta(meta_map(vec![("nocite", meta_string("@*"))]));
        let config = extract_config(&pandoc);
        assert_eq!(config.nocite, vec!["@*".to_string()]);
    }

    #[test]
    fn test_extract_config_nocite_array() {
        let pandoc = pandoc_with_meta(meta_map(vec![(
            "nocite",
            meta_array(vec![meta_string("@smith2020"), meta_string("@jones2021")]),
        )]));
        let config = extract_config(&pandoc);
        assert_eq!(
            config.nocite,
            vec!["@smith2020".to_string(), "@jones2021".to_string()]
        );
    }

    #[test]
    fn test_extract_config_complete() {
        let pandoc = pandoc_with_meta(meta_map(vec![
            ("csl", meta_string("apa.csl")),
            (
                "bibliography",
                meta_array(vec![meta_string("main.bib"), meta_string("extra.bib")]),
            ),
            ("lang", meta_string("de-DE")),
            ("link-citations", meta_bool(true)),
            ("link-bibliography", meta_bool(false)),
            ("suppress-bibliography", meta_bool(false)),
            ("nocite", meta_string("@*")),
        ]));
        let config = extract_config(&pandoc);
        assert_eq!(config.csl, Some("apa.csl".to_string()));
        assert_eq!(
            config.bibliography,
            vec!["main.bib".to_string(), "extra.bib".to_string()]
        );
        assert_eq!(config.lang, Some("de-DE".to_string()));
        assert!(config.link_citations);
        assert!(!config.link_bibliography);
        assert!(!config.suppress_bibliography);
        assert_eq!(config.nocite, vec!["@*".to_string()]);
    }

    // Helper to create an integer ConfigValue
    fn meta_int(i: i64) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::scalar(yaml_rust2::Yaml::Integer(i)),
            source_info: quarto_source_map::SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::config_value::MergeOp::default(),
        }
    }

    // Tests for extract_references
    #[test]
    fn test_extract_references_empty_meta() {
        let meta = meta_map(vec![]);
        let refs = extract_references(&meta);
        assert!(refs.is_empty());
    }

    #[test]
    fn test_extract_references_no_references_field() {
        let meta = meta_map(vec![("title", meta_string("My Document"))]);
        let refs = extract_references(&meta);
        assert!(refs.is_empty());
    }

    #[test]
    fn test_extract_references_with_one_reference() {
        let reference = meta_map(vec![
            ("id", meta_string("smith2020")),
            ("type", meta_string("article-journal")),
            ("title", meta_string("A Great Paper")),
        ]);
        let meta = meta_map(vec![("references", meta_array(vec![reference]))]);
        let refs = extract_references(&meta);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].id, "smith2020");
        assert_eq!(refs[0].ref_type, "article-journal");
        assert_eq!(refs[0].title, Some("A Great Paper".to_string()));
    }

    #[test]
    fn test_extract_references_with_multiple_references() {
        let ref1 = meta_map(vec![
            ("id", meta_string("smith2020")),
            ("title", meta_string("First Paper")),
        ]);
        let ref2 = meta_map(vec![
            ("id", meta_string("jones2021")),
            ("title", meta_string("Second Paper")),
        ]);
        let meta = meta_map(vec![("references", meta_array(vec![ref1, ref2]))]);
        let refs = extract_references(&meta);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].id, "smith2020");
        assert_eq!(refs[1].id, "jones2021");
    }

    // Tests for meta_to_reference
    #[test]
    fn test_meta_to_reference_missing_id() {
        let meta = meta_map(vec![("title", meta_string("No ID Paper"))]);
        let reference = meta_to_reference(&meta);
        assert!(reference.is_none());
    }

    #[test]
    fn test_meta_to_reference_minimal() {
        let meta = meta_map(vec![("id", meta_string("test2020"))]);
        let reference = meta_to_reference(&meta).unwrap();
        assert_eq!(reference.id, "test2020");
        assert_eq!(reference.ref_type, "article"); // default type
        assert!(reference.title.is_none());
    }

    #[test]
    fn test_meta_to_reference_with_all_string_fields() {
        let meta = meta_map(vec![
            ("id", meta_string("complete2020")),
            ("type", meta_string("book")),
            ("title", meta_string("Complete Book")),
            ("title-short", meta_string("CB")),
            ("container-title", meta_string("Book Series")),
            ("publisher", meta_string("Academic Press")),
            ("publisher-place", meta_string("New York")),
            ("edition", meta_string("2nd")),
            ("volume", meta_string("3")),
            ("issue", meta_string("4")),
            ("page", meta_string("100-200")),
            ("DOI", meta_string("10.1234/test")),
            ("ISBN", meta_string("978-3-16-148410-0")),
            ("URL", meta_string("https://example.com")),
            ("note", meta_string("A note")),
            ("language", meta_string("en")),
        ]);
        let reference = meta_to_reference(&meta).unwrap();
        assert_eq!(reference.id, "complete2020");
        assert_eq!(reference.ref_type, "book");
        assert_eq!(reference.title, Some("Complete Book".to_string()));
        assert_eq!(reference.title_short, Some("CB".to_string()));
        assert_eq!(reference.publisher, Some("Academic Press".to_string()));
        assert_eq!(reference.doi, Some("10.1234/test".to_string()));
        assert_eq!(reference.isbn, Some("978-3-16-148410-0".to_string()));
        assert_eq!(reference.url, Some("https://example.com".to_string()));
    }

    // Tests for extract_names
    #[test]
    fn test_extract_names_no_author_field() {
        let entries: Vec<ConfigMapEntry> = vec![];
        let names = extract_names(&entries, "author");
        assert!(names.is_none());
    }

    #[test]
    fn test_extract_names_with_single_author() {
        let author = meta_map(vec![
            ("family", meta_string("Smith")),
            ("given", meta_string("John")),
        ]);
        let entries = vec![ConfigMapEntry {
            key: "author".to_string(),
            key_source: quarto_source_map::SourceInfo::for_test(),
            value: meta_array(vec![author]),
        }];
        let names = extract_names(&entries, "author").unwrap();
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].family, Some("Smith".to_string()));
        assert_eq!(names[0].given, Some("John".to_string()));
    }

    #[test]
    fn test_extract_names_with_multiple_authors() {
        let author1 = meta_map(vec![
            ("family", meta_string("Smith")),
            ("given", meta_string("John")),
        ]);
        let author2 = meta_map(vec![
            ("family", meta_string("Jones")),
            ("given", meta_string("Jane")),
        ]);
        let entries = vec![ConfigMapEntry {
            key: "author".to_string(),
            key_source: quarto_source_map::SourceInfo::for_test(),
            value: meta_array(vec![author1, author2]),
        }];
        let names = extract_names(&entries, "author").unwrap();
        assert_eq!(names.len(), 2);
        assert_eq!(names[0].family, Some("Smith".to_string()));
        assert_eq!(names[1].family, Some("Jones".to_string()));
    }

    #[test]
    fn test_extract_names_with_literal_name() {
        let author = meta_map(vec![("literal", meta_string("World Health Organization"))]);
        let entries = vec![ConfigMapEntry {
            key: "author".to_string(),
            key_source: quarto_source_map::SourceInfo::for_test(),
            value: meta_array(vec![author]),
        }];
        let names = extract_names(&entries, "author").unwrap();
        assert_eq!(names.len(), 1);
        assert_eq!(
            names[0].literal,
            Some("World Health Organization".to_string())
        );
        assert!(names[0].family.is_none());
    }

    #[test]
    fn test_extract_names_with_particles() {
        let author = meta_map(vec![
            ("family", meta_string("Beethoven")),
            ("given", meta_string("Ludwig")),
            ("non-dropping-particle", meta_string("van")),
        ]);
        let entries = vec![ConfigMapEntry {
            key: "author".to_string(),
            key_source: quarto_source_map::SourceInfo::for_test(),
            value: meta_array(vec![author]),
        }];
        let names = extract_names(&entries, "author").unwrap();
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].family, Some("Beethoven".to_string()));
        assert_eq!(names[0].given, Some("Ludwig".to_string()));
        assert_eq!(names[0].non_dropping_particle, Some("van".to_string()));
    }

    #[test]
    fn test_extract_names_empty_names_returns_none() {
        // Names with no family, given, or literal should be filtered out
        let author = meta_map(vec![("suffix", meta_string("Jr."))]); // Only suffix, no name
        let entries = vec![ConfigMapEntry {
            key: "author".to_string(),
            key_source: quarto_source_map::SourceInfo::for_test(),
            value: meta_array(vec![author]),
        }];
        let names = extract_names(&entries, "author");
        assert!(names.is_none()); // Empty vec becomes None
    }

    // Tests for extract_date
    #[test]
    fn test_extract_date_no_date_field() {
        let entries: Vec<ConfigMapEntry> = vec![];
        let date = extract_date(&entries, "issued");
        assert!(date.is_none());
    }

    #[test]
    fn test_extract_date_with_year_only() {
        let date_parts = meta_array(vec![meta_array(vec![meta_int(2020)])]);
        let date_map = meta_map(vec![("date-parts", date_parts)]);
        let entries = vec![ConfigMapEntry {
            key: "issued".to_string(),
            key_source: quarto_source_map::SourceInfo::for_test(),
            value: date_map,
        }];
        let date = extract_date(&entries, "issued").unwrap();
        assert!(date.date_parts.is_some());
        let parts = date.date_parts.unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0], vec![2020]);
    }

    #[test]
    fn test_extract_date_with_year_month_day() {
        let date_parts = meta_array(vec![meta_array(vec![
            meta_int(2020),
            meta_int(6),
            meta_int(15),
        ])]);
        let date_map = meta_map(vec![("date-parts", date_parts)]);
        let entries = vec![ConfigMapEntry {
            key: "issued".to_string(),
            key_source: quarto_source_map::SourceInfo::for_test(),
            value: date_map,
        }];
        let date = extract_date(&entries, "issued").unwrap();
        let parts = date.date_parts.unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0], vec![2020, 6, 15]);
    }

    #[test]
    fn test_extract_date_with_date_range() {
        let date_parts = meta_array(vec![
            meta_array(vec![meta_int(2020), meta_int(1)]),
            meta_array(vec![meta_int(2020), meta_int(12)]),
        ]);
        let date_map = meta_map(vec![("date-parts", date_parts)]);
        let entries = vec![ConfigMapEntry {
            key: "issued".to_string(),
            key_source: quarto_source_map::SourceInfo::for_test(),
            value: date_map,
        }];
        let date = extract_date(&entries, "issued").unwrap();
        let parts = date.date_parts.unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0], vec![2020, 1]);
        assert_eq!(parts[1], vec![2020, 12]);
    }

    /// A date written as one value rather than a `date-parts` map, as
    /// Pandoc 3.13 reads it (issue #1740).
    #[test]
    fn test_extract_date_from_scalar() {
        let issued = |value: ConfigValue| {
            let entries = vec![ConfigMapEntry {
                key: "issued".to_string(),
                key_source: quarto_source_map::SourceInfo::for_test(),
                value,
            }];
            extract_date(&entries, "issued").map(|d| (d.date_parts.unwrap(), d.circa))
        };
        assert_eq!(issued(meta_int(2020)), Some((vec![vec![2020]], None)));

        let cases: Vec<(&str, Vec<Vec<i32>>, Option<bool>)> = vec![
            ("2020", vec![vec![2020]], None),
            (" 2020 ", vec![vec![2020]], None),
            ("2020-03", vec![vec![2020, 3]], None),
            ("2020-03-05", vec![vec![2020, 3, 5]], None),
            ("2020-03-05T10:00:00", vec![vec![2020, 3, 5]], None),
            ("2020/2021", vec![vec![2020], vec![2021]], None),
            ("2020-03/2021-04", vec![vec![2020, 3], vec![2021, 4]], None),
            ("2020/", vec![vec![2020], vec![0]], None),
            ("2020~", vec![vec![2020]], Some(true)),
            ("2020?", vec![vec![2020]], None),
        ];
        for (text, parts, circa) in cases {
            assert_eq!(issued(meta_string(text)), Some((parts, circa)), "{text:?}");
        }

        for text in [
            "",
            "forthcoming",
            "March 2020",
            "20",
            "12020",
            "2020-3-5",
            "2020-03-05-07",
            "/2020",
            "2020/2021/2022",
        ] {
            assert_eq!(issued(meta_string(text)), None, "{text:?}");
        }
        assert_eq!(issued(meta_int(20)), None);
        assert_eq!(issued(meta_int(-50)), None);
        assert_eq!(issued(meta_bool(true)), None);
    }

    // Tests for collect_citations
    #[test]
    fn test_collect_citations_empty_document() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![],
        };
        let citations = collect_citations(&pandoc);
        assert!(citations.is_empty());
    }

    #[test]
    fn test_collect_citations_no_citations() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![str_inline("Just plain text")],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert!(citations.is_empty());
    }

    #[test]
    fn test_collect_citations_single_citation() {
        let cite = Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: "smith2020".to_string(),
                prefix: vec![],
                suffix: vec![],
                mode: crate::pandoc::CitationMode::NormalCitation,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![cite],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items.len(), 1);
        assert_eq!(citations[0].items[0].id, "smith2020");
    }

    #[test]
    fn test_collect_citations_in_emphasis() {
        let cite = Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: "jones2021".to_string(),
                prefix: vec![],
                suffix: vec![],
                mode: crate::pandoc::CitationMode::NormalCitation,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }));
        let emph = Inline::Emph(Emph {
            content: vec![cite],
            source_info: si(),
        });
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![emph],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "jones2021");
    }

    #[test]
    fn test_collect_citations_in_block_quote() {
        let cite = Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: "quoted2020".to_string(),
                prefix: vec![],
                suffix: vec![],
                mode: crate::pandoc::CitationMode::NormalCitation,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::BlockQuote(crate::pandoc::BlockQuote {
                content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![cite],
                    source_info: si(),
                })],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "quoted2020");
    }

    #[test]
    fn test_collect_citations_in_div() {
        let cite = Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: "div2020".to_string(),
                prefix: vec![],
                suffix: vec![],
                mode: crate::pandoc::CitationMode::NormalCitation,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Div(Box::new(crate::pandoc::Div {
                attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![cite],
                    source_info: si(),
                })],
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            }))],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "div2020");
    }

    /// Regression test: a `@cite` nested inside a `CustomNode` (the
    /// scaffold shape a Callout, FloatRefTarget, Theorem, etc. is in by the
    /// time citeproc runs) must still be found and resolved. Before this
    /// fix, `Block::Custom`/`Inline::Custom` fell through the catch-all arm
    /// in both `collect_citations_from_block` and `transform_block`, so any
    /// citation living inside e.g. a `.callout-note` or a custom crossref
    /// float silently survived as a raw `Cite` node all the way to the
    /// writer.
    #[test]
    fn test_collect_citations_in_custom_node() {
        let mut node = CustomNode::new(
            "Callout",
            (String::new(), Vec::new(), hashlink::LinkedHashMap::new()).into(),
            si(),
        );
        node.set_slot(
            "content",
            Slot::Blocks(vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![make_cite("callout2020")],
                source_info: si(),
            })]),
        );
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Custom(Box::new(node))],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "callout2020");
    }

    #[test]
    fn test_transform_block_in_custom_node() {
        let mut node = CustomNode::new(
            "Callout",
            (String::new(), Vec::new(), hashlink::LinkedHashMap::new()).into(),
            si(),
        );
        node.set_slot(
            "content",
            Slot::Blocks(vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![make_cite("callout2020")],
                source_info: si(),
            })]),
        );
        let mut block = Block::Custom(Box::new(node));
        let rendered = str_renders(&["(Callout, 2020)"]);
        let mut citation_index = 0;
        transform_block(&mut block, &rendered, &mut citation_index);

        let Block::Custom(node) = &block else {
            panic!("expected Block::Custom");
        };
        let Some(Slot::Blocks(blocks)) = node.get_slot("content") else {
            panic!("expected a Blocks slot named \"content\"");
        };
        let Block::Paragraph(p) = &blocks[0] else {
            panic!("expected a Paragraph");
        };
        assert!(
            resolved_str(&p.content[0]).is_some_and(|s| s.text == "(Callout, 2020)"),
            "citation inside the custom node was not replaced: {:?}",
            p.content
        );
    }

    // Tests for insert_bibliography
    #[test]
    fn test_insert_bibliography_empty_blocks() {
        let mut blocks: Vec<Block> = vec![];
        let bib_blocks = vec![Block::Paragraph(crate::pandoc::Paragraph {
            content: vec![str_inline("Bibliography entry")],
            source_info: si(),
        })];
        insert_bibliography(&mut blocks, bib_blocks);
        // Should add a refs div at the end
        assert_eq!(blocks.len(), 1);
        if let Block::Div(d) = &blocks[0] {
            assert_eq!(d.attr.0, "refs");
            assert!(d.attr.1.contains(&"references".to_string()));
            assert!(d.attr.1.contains(&"csl-bib-body".to_string()));
        } else {
            panic!("Expected Div block");
        }
    }

    #[test]
    fn test_insert_bibliography_replaces_existing_refs_div() {
        let mut blocks = vec![Block::Div(Box::new(crate::pandoc::Div {
            attr: ("refs".to_string(), vec![], hashlink::LinkedHashMap::new()).into(),
            content: vec![], // Empty initially
            source_info: si(),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
        }))];
        let bib_blocks = vec![Block::Paragraph(crate::pandoc::Paragraph {
            content: vec![str_inline("New bibliography")],
            source_info: si(),
        })];
        insert_bibliography(&mut blocks, bib_blocks);
        // Should replace contents of existing refs div
        assert_eq!(blocks.len(), 1);
        if let Block::Div(d) = &blocks[0] {
            assert_eq!(d.attr.0, "refs");
            assert_eq!(d.content.len(), 1); // Now has content
            assert!(d.attr.1.contains(&"references".to_string()));
        } else {
            panic!("Expected Div block");
        }
    }

    // Helper to create a citation inline
    fn make_cite(id: &str) -> Inline {
        Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: id.to_string(),
                prefix: vec![],
                suffix: vec![],
                mode: crate::pandoc::CitationMode::NormalCitation,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }))
    }

    // Tests for collect_citations in various block types
    #[test]
    fn test_collect_citations_in_plain_block() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Plain(crate::pandoc::Plain {
                content: vec![make_cite("plain2020")],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "plain2020");
    }

    #[test]
    fn test_collect_citations_in_header_block() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Header(Box::new(crate::pandoc::Header {
                level: 1,
                attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                content: vec![str_inline("Title "), make_cite("header2020")],
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            }))],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "header2020");
    }

    #[test]
    fn test_collect_citations_in_ordered_list() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::OrderedList(Box::new(crate::pandoc::OrderedList {
                attr: (
                    1,
                    crate::pandoc::ListNumberStyle::Decimal,
                    crate::pandoc::ListNumberDelim::Period,
                ),
                content: vec![vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![make_cite("orderedlist2020")],
                    source_info: si(),
                })]],
                source_info: si(),
            }))],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "orderedlist2020");
    }

    #[test]
    fn test_collect_citations_in_bullet_list() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::BulletList(crate::pandoc::BulletList {
                content: vec![vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![make_cite("bulletlist2020")],
                    source_info: si(),
                })]],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "bulletlist2020");
    }

    #[test]
    fn test_collect_citations_in_definition_list() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::DefinitionList(crate::pandoc::DefinitionList {
                content: vec![(
                    vec![str_inline("Term "), make_cite("defterm2020")],
                    vec![vec![Block::Paragraph(crate::pandoc::Paragraph {
                        content: vec![make_cite("defbody2020")],
                        source_info: si(),
                    })]],
                )],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 2);
        assert_eq!(citations[0].items[0].id, "defterm2020");
        assert_eq!(citations[1].items[0].id, "defbody2020");
    }

    #[test]
    fn test_collect_citations_in_figure() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Figure(Box::new(crate::pandoc::Figure {
                attr: ("fig1".to_string(), vec![], hashlink::LinkedHashMap::new()).into(),
                caption: crate::pandoc::Caption {
                    short: Some(vec![make_cite("figshort2020")]),
                    long: Some(vec![Block::Paragraph(crate::pandoc::Paragraph {
                        content: vec![make_cite("figlong2020")],
                        source_info: si(),
                    })]),
                    source_info: si(),
                },
                content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![make_cite("figcontent2020")],
                    source_info: si(),
                })],
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            }))],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 3);
        assert_eq!(citations[0].items[0].id, "figshort2020");
        assert_eq!(citations[1].items[0].id, "figlong2020");
        assert_eq!(citations[2].items[0].id, "figcontent2020");
    }

    #[test]
    fn test_collect_citations_in_table() {
        use crate::pandoc::{
            Alignment, Caption, Cell, Row, Table, TableBody, TableFoot, TableHead,
        };

        // Create a table with citations in caption and cells
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Table(Box::new(Table {
                attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                caption: Caption {
                    short: Some(vec![make_cite("tableshort2020")]),
                    long: Some(vec![Block::Paragraph(crate::pandoc::Paragraph {
                        content: vec![make_cite("tablelong2020")],
                        source_info: si(),
                    })]),
                    source_info: si(),
                },
                colspec: vec![(Alignment::Default, crate::pandoc::ColWidth::Default)],
                head: TableHead {
                    attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                    rows: vec![Row {
                        attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                        cells: vec![Cell {
                            attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                            alignment: Alignment::Default,
                            row_span: 1,
                            col_span: 1,
                            content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                                content: vec![make_cite("tablehead2020")],
                                source_info: si(),
                            })],
                            source_info: si(),
                            attr_source: crate::pandoc::AttrSourceInfo::empty(),
                        }],
                        source_info: si(),
                        attr_source: crate::pandoc::AttrSourceInfo::empty(),
                    }],
                    source_info: si(),
                    attr_source: crate::pandoc::AttrSourceInfo::empty(),
                },
                bodies: vec![TableBody {
                    attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                    rowhead_columns: 0,
                    head: vec![],
                    body: vec![Row {
                        attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                        cells: vec![Cell {
                            attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                            alignment: Alignment::Default,
                            row_span: 1,
                            col_span: 1,
                            content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                                content: vec![make_cite("tablebody2020")],
                                source_info: si(),
                            })],
                            source_info: si(),
                            attr_source: crate::pandoc::AttrSourceInfo::empty(),
                        }],
                        source_info: si(),
                        attr_source: crate::pandoc::AttrSourceInfo::empty(),
                    }],
                    source_info: si(),
                    attr_source: crate::pandoc::AttrSourceInfo::empty(),
                }],
                foot: TableFoot {
                    attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                    rows: vec![Row {
                        attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                        cells: vec![Cell {
                            attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                            alignment: Alignment::Default,
                            row_span: 1,
                            col_span: 1,
                            content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                                content: vec![make_cite("tablefoot2020")],
                                source_info: si(),
                            })],
                            source_info: si(),
                            attr_source: crate::pandoc::AttrSourceInfo::empty(),
                        }],
                        source_info: si(),
                        attr_source: crate::pandoc::AttrSourceInfo::empty(),
                    }],
                    source_info: si(),
                    attr_source: crate::pandoc::AttrSourceInfo::empty(),
                },
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            }))],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 5);
        assert_eq!(citations[0].items[0].id, "tableshort2020");
        assert_eq!(citations[1].items[0].id, "tablelong2020");
        assert_eq!(citations[2].items[0].id, "tablehead2020");
        assert_eq!(citations[3].items[0].id, "tablebody2020");
        assert_eq!(citations[4].items[0].id, "tablefoot2020");
    }

    #[test]
    fn test_collect_citations_in_line_block() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::LineBlock(crate::pandoc::LineBlock {
                content: vec![vec![str_inline("Line 1 "), make_cite("lineblock2020")]],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "lineblock2020");
    }

    // Tests for collect_citations in various inline types
    #[test]
    fn test_collect_citations_in_strong() {
        let cite = make_cite("strong2020");
        let strong = Inline::Strong(Strong {
            content: vec![cite],
            source_info: si(),
        });
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![strong],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "strong2020");
    }

    #[test]
    fn test_collect_citations_in_underline() {
        let cite = make_cite("underline2020");
        let underline = Inline::Underline(Underline {
            content: vec![cite],
            source_info: si(),
        });
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![underline],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "underline2020");
    }

    #[test]
    fn test_collect_citations_in_strikeout() {
        let cite = make_cite("strikeout2020");
        let strikeout = Inline::Strikeout(Strikeout {
            content: vec![cite],
            source_info: si(),
        });
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![strikeout],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "strikeout2020");
    }

    #[test]
    fn test_collect_citations_in_superscript() {
        let cite = make_cite("superscript2020");
        let superscript = Inline::Superscript(Superscript {
            content: vec![cite],
            source_info: si(),
        });
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![superscript],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "superscript2020");
    }

    #[test]
    fn test_collect_citations_in_subscript() {
        let cite = make_cite("subscript2020");
        let subscript = Inline::Subscript(Subscript {
            content: vec![cite],
            source_info: si(),
        });
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![subscript],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "subscript2020");
    }

    #[test]
    fn test_collect_citations_in_smallcaps() {
        let cite = make_cite("smallcaps2020");
        let smallcaps = Inline::SmallCaps(SmallCaps {
            content: vec![cite],
            source_info: si(),
        });
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![smallcaps],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "smallcaps2020");
    }

    #[test]
    fn test_collect_citations_in_quoted() {
        let cite = make_cite("quoted2020");
        let quoted = Inline::Quoted(Box::new(Quoted {
            quote_type: QuoteType::DoubleQuote,
            content: vec![cite],
            source_info: si(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![quoted],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "quoted2020");
    }

    #[test]
    fn test_collect_citations_in_link() {
        let cite = make_cite("link2020");
        let link = Inline::Link(Box::new(crate::pandoc::Link {
            attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
            content: vec![cite],
            target: ("https://example.com".to_string(), String::new()),
            source_info: si(),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
            target_source: crate::pandoc::TargetSourceInfo::empty(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![link],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "link2020");
    }

    #[test]
    fn test_collect_citations_in_span() {
        let cite = make_cite("span2020");
        let span = Inline::Span(Box::new(crate::pandoc::Span {
            attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
            content: vec![cite],
            source_info: si(),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![span],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "span2020");
    }

    #[test]
    fn test_collect_citations_in_note() {
        let cite = make_cite("note2020");
        let note = Inline::Note(crate::pandoc::Note {
            content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![cite],
                source_info: si(),
            })],
            source_info: si(),
        });
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![note],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].id, "note2020");
    }

    // Test citation with prefix and suffix
    #[test]
    fn test_collect_citations_with_prefix_suffix() {
        let cite = Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: "prefixsuffix2020".to_string(),
                prefix: vec![str_inline("see ")],
                suffix: vec![str_inline(", p. 42")],
                mode: crate::pandoc::CitationMode::NormalCitation,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![cite],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].prefix, Some("see ".to_string()));
        assert_eq!(citations[0].items[0].suffix, Some(", p. 42".to_string()));
    }

    // Test citation modes
    #[test]
    fn test_collect_citations_suppress_author_mode() {
        let cite = Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: "suppress2020".to_string(),
                prefix: vec![],
                suffix: vec![],
                mode: crate::pandoc::CitationMode::SuppressAuthor,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![cite],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].suppress_author, Some(true));
        assert_eq!(citations[0].items[0].author_only, Some(false));
    }

    #[test]
    fn test_collect_citations_author_in_text_mode() {
        let cite = Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: "authoronly2020".to_string(),
                prefix: vec![],
                suffix: vec![],
                mode: crate::pandoc::CitationMode::AuthorInText,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }));
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![cite],
                source_info: si(),
            })],
        };
        let citations = collect_citations(&pandoc);
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].items[0].suppress_author, Some(false));
        assert_eq!(citations[0].items[0].author_only, Some(true));
    }

    // Tests for transform functions
    #[test]
    fn test_transform_blocks_basic() {
        let cite = make_cite("smith2020");
        let mut blocks = vec![Block::Paragraph(crate::pandoc::Paragraph {
            content: vec![cite],
            source_info: si(),
        })];

        // Create a mock citation output
        let rendered = str_renders(&["(Smith 2020)"]);

        let mut citation_index = 0;
        transform_blocks(&mut blocks, &rendered, &mut citation_index);

        // After transformation, the cite should be replaced with a Str
        assert_eq!(blocks.len(), 1);
        if let Block::Paragraph(p) = &blocks[0] {
            assert_eq!(p.content.len(), 1);
            if let Some(s) = resolved_str(&p.content[0]) {
                assert_eq!(s.text, "(Smith 2020)");
            } else {
                panic!("Expected Str inline");
            }
        } else {
            panic!("Expected Paragraph block");
        }
    }

    #[test]
    fn test_transform_inlines_with_nested_cite() {
        let cite = make_cite("nested2020");
        let mut inlines = vec![Inline::Emph(Emph {
            content: vec![cite],
            source_info: si(),
        })];

        let rendered = str_renders(&["(Nested 2020)"]);

        let mut citation_index = 0;
        transform_inlines(&mut inlines, &rendered, &mut citation_index);

        // The Emph should now contain a Str instead of Cite
        if let Inline::Emph(e) = &inlines[0] {
            if let Some(s) = resolved_str(&e.content[0]) {
                assert_eq!(s.text, "(Nested 2020)");
            } else {
                panic!("Expected Str inside Emph");
            }
        } else {
            panic!("Expected Emph");
        }
    }

    #[test]
    fn test_transform_blocks_in_various_containers() {
        let cite = make_cite("container2020");
        let mut blocks = vec![
            // Test in BlockQuote
            Block::BlockQuote(crate::pandoc::BlockQuote {
                content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![cite.clone()],
                    source_info: si(),
                })],
                source_info: si(),
            }),
            // Test in Div
            Block::Div(Box::new(crate::pandoc::Div {
                attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![make_cite("div2020")],
                    source_info: si(),
                })],
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            })),
        ];

        let rendered = str_renders(&["(Container 2020)", "(Div 2020)"]);

        let mut citation_index = 0;
        transform_blocks(&mut blocks, &rendered, &mut citation_index);

        // Check BlockQuote
        if let Block::BlockQuote(bq) = &blocks[0]
            && let Block::Paragraph(p) = &bq.content[0]
            && let Some(s) = resolved_str(&p.content[0])
        {
            assert_eq!(s.text, "(Container 2020)");
        }

        // Check Div
        if let Block::Div(d) = &blocks[1]
            && let Block::Paragraph(p) = &d.content[0]
            && let Some(s) = resolved_str(&p.content[0])
        {
            assert_eq!(s.text, "(Div 2020)");
        }
    }

    #[test]
    fn test_transform_blocks_in_lists() {
        let mut blocks = vec![
            // Test in OrderedList
            Block::OrderedList(Box::new(crate::pandoc::OrderedList {
                attr: (
                    1,
                    crate::pandoc::ListNumberStyle::Decimal,
                    crate::pandoc::ListNumberDelim::Period,
                ),
                content: vec![vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![make_cite("ordered2020")],
                    source_info: si(),
                })]],
                source_info: si(),
            })),
            // Test in BulletList
            Block::BulletList(crate::pandoc::BulletList {
                content: vec![vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![make_cite("bullet2020")],
                    source_info: si(),
                })]],
                source_info: si(),
            }),
        ];

        let rendered = str_renders(&["(Ordered 2020)", "(Bullet 2020)"]);

        let mut citation_index = 0;
        transform_blocks(&mut blocks, &rendered, &mut citation_index);

        // Check OrderedList
        if let Block::OrderedList(ol) = &blocks[0]
            && let Block::Paragraph(p) = &ol.content[0][0]
            && let Some(s) = resolved_str(&p.content[0])
        {
            assert_eq!(s.text, "(Ordered 2020)");
        }

        // Check BulletList
        if let Block::BulletList(bl) = &blocks[1]
            && let Block::Paragraph(p) = &bl.content[0][0]
            && let Some(s) = resolved_str(&p.content[0])
        {
            assert_eq!(s.text, "(Bullet 2020)");
        }
    }

    #[test]
    fn test_transform_inlines_various_types() {
        let mut inlines = vec![
            // Strong
            Inline::Strong(Strong {
                content: vec![make_cite("strong2020")],
                source_info: si(),
            }),
            // Underline
            Inline::Underline(Underline {
                content: vec![make_cite("underline2020")],
                source_info: si(),
            }),
            // Strikeout
            Inline::Strikeout(Strikeout {
                content: vec![make_cite("strikeout2020")],
                source_info: si(),
            }),
            // Superscript
            Inline::Superscript(Superscript {
                content: vec![make_cite("super2020")],
                source_info: si(),
            }),
            // Subscript
            Inline::Subscript(Subscript {
                content: vec![make_cite("sub2020")],
                source_info: si(),
            }),
            // SmallCaps
            Inline::SmallCaps(SmallCaps {
                content: vec![make_cite("small2020")],
                source_info: si(),
            }),
            // Quoted
            Inline::Quoted(Box::new(Quoted {
                quote_type: QuoteType::DoubleQuote,
                content: vec![make_cite("quoted2020")],
                source_info: si(),
            })),
            // Link
            Inline::Link(Box::new(crate::pandoc::Link {
                attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                content: vec![make_cite("link2020")],
                target: ("https://example.com".to_string(), String::new()),
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
                target_source: crate::pandoc::TargetSourceInfo::empty(),
            })),
            // Span
            Inline::Span(Box::new(crate::pandoc::Span {
                attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                content: vec![make_cite("span2020")],
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            })),
        ];

        let ids = [
            "strong2020",
            "underline2020",
            "strikeout2020",
            "super2020",
            "sub2020",
            "small2020",
            "quoted2020",
            "link2020",
            "span2020",
        ];
        let rendered: Vec<String> = ids.iter().map(|id| format!("({})", id)).collect();
        let rendered = str_renders(&rendered);

        let mut citation_index = 0;
        transform_inlines(&mut inlines, &rendered, &mut citation_index);

        // Check that all citations were transformed
        assert_eq!(citation_index, 9);

        // Verify Strong transformation
        if let Inline::Strong(s) = &inlines[0]
            && let Some(str) = resolved_str(&s.content[0])
        {
            assert_eq!(str.text, "(strong2020)");
        }
    }

    #[test]
    fn test_transform_blocks_in_note() {
        let mut inlines = vec![Inline::Note(crate::pandoc::Note {
            content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![make_cite("note2020")],
                source_info: si(),
            })],
            source_info: si(),
        })];

        let rendered = str_renders(&["(Note 2020)"]);

        let mut citation_index = 0;
        transform_inlines(&mut inlines, &rendered, &mut citation_index);

        // Check Note transformation
        if let Inline::Note(n) = &inlines[0]
            && let Block::Paragraph(p) = &n.content[0]
            && let Some(s) = resolved_str(&p.content[0])
        {
            assert_eq!(s.text, "(Note 2020)");
        }
    }

    /// A `[^id]: ...` footnote stays a `NoteDefinitionPara` /
    /// `NoteDefinitionFencedBlock` until the footnotes transform. Citeproc
    /// running before it (`filters: [citeproc]` puts it in `.pre`) must still
    /// resolve the citations inside, as it does for body text (issue #1225).
    fn note_definition_blocks() -> Vec<Block> {
        vec![
            Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![make_cite("body2020")],
                source_info: si(),
            }),
            Block::NoteDefinitionPara(Box::new(crate::pandoc::NoteDefinitionPara {
                id: "1".to_string(),
                content: vec![make_cite("para2020")],
                source_info: si(),
            })),
            Block::NoteDefinitionFencedBlock(Box::new(crate::pandoc::NoteDefinitionFencedBlock {
                id: "2".to_string(),
                content: vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![make_cite("fenced2020")],
                    source_info: si(),
                })],
                source_info: si(),
            })),
        ]
    }

    #[test]
    fn test_collect_citations_in_note_definitions() {
        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: note_definition_blocks(),
        };
        let ids: Vec<String> = collect_citations(&pandoc)
            .into_iter()
            .map(|c| c.items[0].id.clone())
            .collect();
        assert_eq!(ids, ["body2020", "para2020", "fenced2020"]);
    }

    #[test]
    fn test_transform_note_definitions() {
        let mut blocks = note_definition_blocks();
        let rendered = str_renders(&["(Body 2020)", "(Para 2020)", "(Fenced 2020)"]);

        let mut citation_index = 0;
        transform_blocks(&mut blocks, &rendered, &mut citation_index);
        assert_eq!(citation_index, 3);

        let Block::NoteDefinitionPara(def) = &blocks[1] else {
            panic!("expected NoteDefinitionPara");
        };
        assert_eq!(resolved_str(&def.content[0]).unwrap().text, "(Para 2020)");
        let Block::NoteDefinitionFencedBlock(def) = &blocks[2] else {
            panic!("expected NoteDefinitionFencedBlock");
        };
        let Block::Paragraph(p) = &def.content[0] else {
            panic!("expected Paragraph");
        };
        assert_eq!(resolved_str(&p.content[0]).unwrap().text, "(Fenced 2020)");
    }

    #[test]
    fn test_transform_blocks_plain_and_header() {
        let mut blocks = vec![
            Block::Plain(crate::pandoc::Plain {
                content: vec![make_cite("plain2020")],
                source_info: si(),
            }),
            Block::Header(Box::new(crate::pandoc::Header {
                level: 1,
                attr: (String::new(), vec![], hashlink::LinkedHashMap::new()).into(),
                content: vec![make_cite("header2020")],
                source_info: si(),
                attr_source: crate::pandoc::AttrSourceInfo::empty(),
            })),
        ];

        let rendered = str_renders(&["(Plain 2020)", "(Header 2020)"]);

        let mut citation_index = 0;
        transform_blocks(&mut blocks, &rendered, &mut citation_index);

        // Check Plain
        if let Block::Plain(p) = &blocks[0]
            && let Some(s) = resolved_str(&p.content[0])
        {
            assert_eq!(s.text, "(Plain 2020)");
        }

        // Check Header
        if let Block::Header(h) = &blocks[1]
            && let Some(s) = resolved_str(&h.content[0])
        {
            assert_eq!(s.text, "(Header 2020)");
        }
    }

    #[test]
    fn test_transform_blocks_definition_list() {
        let mut blocks = vec![Block::DefinitionList(crate::pandoc::DefinitionList {
            content: vec![(
                vec![make_cite("term2020")],
                vec![vec![Block::Paragraph(crate::pandoc::Paragraph {
                    content: vec![make_cite("def2020")],
                    source_info: si(),
                })]],
            )],
            source_info: si(),
        })];

        let rendered = str_renders(&["(Term 2020)", "(Def 2020)"]);

        let mut citation_index = 0;
        transform_blocks(&mut blocks, &rendered, &mut citation_index);

        // Check DefinitionList
        if let Block::DefinitionList(dl) = &blocks[0] {
            let (term, defs) = &dl.content[0];
            if let Some(s) = resolved_str(&term[0]) {
                assert_eq!(s.text, "(Term 2020)");
            }
            if let Block::Paragraph(p) = &defs[0][0]
                && let Some(s) = resolved_str(&p.content[0])
            {
                assert_eq!(s.text, "(Def 2020)");
            }
        }
    }

    #[test]
    fn test_transform_blocks_line_block() {
        let mut blocks = vec![Block::LineBlock(crate::pandoc::LineBlock {
            content: vec![vec![make_cite("line2020")]],
            source_info: si(),
        })];

        let rendered = str_renders(&["(Line 2020)"]);

        let mut citation_index = 0;
        transform_blocks(&mut blocks, &rendered, &mut citation_index);

        // Check LineBlock
        if let Block::LineBlock(lb) = &blocks[0]
            && let Some(s) = resolved_str(&lb.content[0][0])
        {
            assert_eq!(s.text, "(Line 2020)");
        }
    }

    // Test apply_citeproc_filter with inline references
    #[test]
    fn test_apply_citeproc_filter_no_bibliography() {
        use crate::pandoc::ast_context::ASTContext;

        let pandoc = Pandoc {
            meta: meta_map(vec![]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![str_inline("No citations here")],
                source_info: si(),
            })],
        };
        let context = ASTContext::new();

        let result = apply_citeproc_filter(
            pandoc.clone(),
            context,
            "html",
            Path::new("."),
            &NativeRuntime::new(),
        );
        assert!(result.is_ok());
        let (result_pandoc, _, _, _manifest) = result.unwrap();
        // Should pass through unchanged since no bibliography
        assert_eq!(result_pandoc.blocks.len(), 1);
    }

    #[test]
    fn test_apply_citeproc_filter_with_inline_references() {
        use crate::pandoc::ast_context::ASTContext;

        // Create a reference in metadata
        let _reference = meta_map(vec![
            ("id", meta_string("test2020")),
            ("type", meta_string("book")),
            ("title", meta_string("Test Book")),
        ]);
        let _author = meta_map(vec![
            ("family", meta_string("Author")),
            ("given", meta_string("Test")),
        ]);
        let date_parts = meta_array(vec![meta_array(vec![meta_int(2020)])]);
        let date_map = meta_map(vec![("date-parts", date_parts)]);
        let full_ref = meta_map(vec![
            ("id", meta_string("test2020")),
            ("type", meta_string("book")),
            ("title", meta_string("Test Book")),
            (
                "author",
                meta_array(vec![meta_map(vec![
                    ("family", meta_string("Author")),
                    ("given", meta_string("Test")),
                ])]),
            ),
            ("issued", date_map),
        ]);

        // Create a citation
        let cite = Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: vec![crate::pandoc::Citation {
                id: "test2020".to_string(),
                prefix: vec![],
                suffix: vec![],
                mode: crate::pandoc::CitationMode::NormalCitation,
                note_num: 0,
                hash: 0,
                id_source: None,
            }],
            content: vec![],
            source_info: si(),
        }));

        let pandoc = Pandoc {
            meta: meta_map(vec![("references", meta_array(vec![full_ref]))]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![cite],
                source_info: si(),
            })],
        };
        let context = ASTContext::new();

        let result = apply_citeproc_filter(
            pandoc,
            context,
            "html",
            Path::new("."),
            &NativeRuntime::new(),
        );
        assert!(result.is_ok());
        let (result_pandoc, _, _, _manifest) = result.unwrap();

        // Should have bibliography at the end (refs div)
        assert!(!result_pandoc.blocks.is_empty());
        // The citation should be replaced
        if let Block::Paragraph(p) = &result_pandoc.blocks[0] {
            // Citation should be replaced with rendered text
            assert!(!p.content.is_empty());
        }
    }

    /// Pre-rendered citation content, one plain `Str` per citation, for
    /// driving the `transform_*` walkers directly.
    fn str_renders<S: AsRef<str>>(texts: &[S]) -> RenderedCitations {
        RenderedCitations {
            content: texts.iter().map(|t| vec![str_inline(t.as_ref())]).collect(),
            keep_cite_nodes: true,
        }
    }

    /// The rendered `Str` a resolved `Cite` holds as its content.
    fn resolved_str(inline: &Inline) -> Option<&crate::pandoc::Str> {
        match inline {
            Inline::Cite(cite) => match cite.content.as_slice() {
                [Inline::Str(s)] => Some(s),
                _ => None,
            },
            _ => None,
        }
    }

    /// An inline CSL reference `{id, author: Family, issued: year}`.
    fn inline_reference(id: &str, family: &str, year: i64) -> ConfigValue {
        meta_map(vec![
            ("id", meta_string(id)),
            ("type", meta_string("book")),
            ("title", meta_string("A Title")),
            (
                "author",
                meta_array(vec![meta_map(vec![
                    ("family", meta_string(family)),
                    ("given", meta_string("Jane")),
                ])]),
            ),
            (
                "issued",
                meta_map(vec![(
                    "date-parts",
                    meta_array(vec![meta_array(vec![meta_int(year)])]),
                )]),
            ),
        ])
    }

    fn cite_of(ids: &[&str]) -> Inline {
        Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: ids
                .iter()
                .map(|id| crate::pandoc::Citation {
                    id: id.to_string(),
                    prefix: vec![],
                    suffix: vec![],
                    mode: crate::pandoc::CitationMode::NormalCitation,
                    note_num: 0,
                    hash: 0,
                    id_source: None,
                })
                .collect(),
            content: vec![],
            source_info: si(),
        }))
    }

    /// Run the filter over one paragraph holding `cite`, with the two
    /// inline references `doe2020` and `roe2021`, and return the
    /// paragraph's inlines.
    fn run_on_cite(cite: Inline, link_citations: Option<bool>) -> Vec<Inline> {
        run_on_cite_for("html", cite, link_citations)
    }

    /// [`run_on_cite`] for the given target format.
    fn run_on_cite_for(target: &str, cite: Inline, link_citations: Option<bool>) -> Vec<Inline> {
        run_on_cite_keeping(target, false, cite, link_citations)
    }

    /// [`run_on_cite_for`] with the caller's `keep_cite_nodes` override.
    fn run_on_cite_keeping(
        target: &str,
        keep_cite_nodes: bool,
        cite: Inline,
        link_citations: Option<bool>,
    ) -> Vec<Inline> {
        use crate::pandoc::ast_context::ASTContext;

        let mut meta = vec![(
            "references",
            meta_array(vec![
                inline_reference("doe2020", "Doe", 2020),
                inline_reference("roe2021", "Roe", 2021),
            ]),
        )];
        if let Some(link) = link_citations {
            meta.push(("link-citations", meta_bool(link)));
        }
        let pandoc = Pandoc {
            meta: meta_map(meta),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![cite],
                source_info: si(),
            })],
        };
        let (out, _, _, _) = apply_citeproc_filter_with(
            pandoc,
            ASTContext::new(),
            target,
            keep_cite_nodes,
            Path::new("."),
            &NativeRuntime::new(),
        )
        .expect("citeproc filter");
        match &out.blocks[0] {
            Block::Paragraph(p) => p.content.clone(),
            other => panic!("expected the paragraph first, got {other:?}"),
        }
    }

    /// The text of `inlines`, looking through every container.
    fn plain(inlines: &[Inline]) -> String {
        inlines
            .iter()
            .map(|i| match i {
                Inline::Str(s) => s.text.clone(),
                Inline::Space(_) => " ".to_string(),
                Inline::Cite(c) => plain(&c.content),
                Inline::Link(l) => plain(&l.content),
                Inline::Span(s) => plain(&s.content),
                Inline::Emph(e) => plain(&e.content),
                _ => String::new(),
            })
            .collect()
    }

    /// Every link under `inlines`, as (target, attributes, text).
    fn links(inlines: &[Inline]) -> Vec<(String, Vec<(String, String)>, String)> {
        let mut found = Vec::new();
        for i in inlines {
            match i {
                Inline::Link(l) => found.push((
                    l.target.0.clone(),
                    l.attr
                        .2
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                    plain(&l.content),
                )),
                Inline::Cite(c) => found.extend(links(&c.content)),
                Inline::Span(s) => found.extend(links(&s.content)),
                _ => {}
            }
        }
        found
    }

    /// A resolved citation stays a `Cite` node whose content is the
    /// rendered text, as Pandoc's citeproc leaves it, so writers keep the
    /// `<span class="citation" data-cites="...">` wrapper (GH #1026).
    #[test]
    fn resolved_citation_keeps_its_cite_node() {
        let inlines = run_on_cite(cite_of(&["doe2020"]), None);
        assert_eq!(inlines.len(), 1, "{inlines:?}");
        let Inline::Cite(cite) = &inlines[0] else {
            panic!("expected the Cite node to survive, got {inlines:?}")
        };
        assert_eq!(cite.citations[0].id, "doe2020");
        assert_eq!(plain(&cite.content), "(Doe 2020)");
    }

    /// `link-citations: true` links each cited item to its bibliography
    /// entry (`#ref-<id>`, `role="doc-biblioref"`), leaving the citation's
    /// own delimiters outside the links, as Pandoc does.
    #[test]
    fn link_citations_links_each_item_to_its_entry() {
        let inlines = run_on_cite(cite_of(&["doe2020", "roe2021"]), Some(true));
        assert_eq!(plain(&inlines), "(Doe 2020; Roe 2021)");
        let role = vec![("role".to_string(), "doc-biblioref".to_string())];
        assert_eq!(
            links(&inlines),
            vec![
                (
                    "#ref-doe2020".to_string(),
                    role.clone(),
                    "Doe 2020".to_string()
                ),
                ("#ref-roe2021".to_string(), role, "Roe 2021".to_string()),
            ]
        );
    }

    /// A Pandoc writer would re-emit a surviving `Cite` as native `@key`
    /// syntax (the `citations` extension), so Pandoc-writer targets get
    /// the rendered inlines spliced in place of the `Cite` node, with no
    /// wrapper (an empty `Span` would print as `<span>` in EPUB).
    #[test]
    fn pandoc_writer_targets_get_the_text_in_place_of_the_cite_node() {
        for target in ["gfm", "typst", "epub"] {
            let inlines = run_on_cite_for(target, cite_of(&["doe2020"]), Some(true));
            assert!(
                !inlines
                    .iter()
                    .any(|i| matches!(i, Inline::Cite(_) | Inline::Span(_))),
                "{target}: {inlines:?}"
            );
            assert_eq!(plain(&inlines), "(Doe 2020)", "{target}");
            assert_eq!(links(&inlines).len(), 1, "{target}: link kept");
        }
    }

    /// Plan 3.1: the host can force the `Cite` node to survive for a target that would
    /// otherwise splice the text in (the TeX family's margin citations, whose vendored
    /// `cites.lua` marks the node). Without the override, TeX, Typst, and docx targets
    /// are unchanged.
    #[test]
    fn keep_cite_nodes_override_keeps_the_cite_for_any_target() {
        for target in ["latex", "pdf", "beamer", "acm-pdf", "typst", "docx"] {
            let kept = run_on_cite_keeping(target, true, cite_of(&["doe2020"]), None);
            let [Inline::Cite(cite)] = kept.as_slice() else {
                panic!("{target}: expected one Cite, got {kept:?}")
            };
            assert_eq!(plain(&cite.content), "(Doe 2020)", "{target}");
            let spliced = run_on_cite_keeping(target, false, cite_of(&["doe2020"]), None);
            assert!(
                !spliced.iter().any(|i| matches!(i, Inline::Cite(_))),
                "{target}: {spliced:?}"
            );
            assert_eq!(plain(&spliced), "(Doe 2020)", "{target}");
        }
    }

    /// Rendered citation text arrives as merged `Str` runs, as Pandoc's
    /// builder produces them. Split runs make writers escape the start of
    /// each chunk: Typst wrote `2020\;` for the `;` delimiter.
    #[test]
    fn rendered_citation_merges_adjacent_strs() {
        fn assert_no_adjacent_strs(inlines: &[Inline]) {
            for pair in inlines.windows(2) {
                assert!(
                    !matches!(pair, [Inline::Str(_), Inline::Str(_)]),
                    "adjacent Strs in {inlines:?}"
                );
            }
            for i in inlines {
                match i {
                    Inline::Cite(c) => assert_no_adjacent_strs(&c.content),
                    Inline::Link(l) => assert_no_adjacent_strs(&l.content),
                    _ => {}
                }
            }
        }
        for target in ["html", "typst"] {
            for link in [None, Some(true)] {
                let inlines = run_on_cite_for(target, cite_of(&["doe2020", "roe2021"]), link);
                assert_no_adjacent_strs(&inlines);
                assert_eq!(plain(&inlines), "(Doe 2020; Roe 2021)");
            }
        }
    }

    /// Without `link-citations` (or with it false) nothing is linked.
    #[test]
    fn citations_are_not_linked_by_default() {
        for setting in [None, Some(false)] {
            let inlines = run_on_cite(cite_of(&["doe2020"]), setting);
            assert!(links(&inlines).is_empty(), "{setting:?}: {inlines:?}");
            assert_eq!(plain(&inlines), "(Doe 2020)");
        }
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_bibtex_bibliography() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("references.bib"),
            r#"@article{knuth84,
  author = {Knuth, Donald E.},
  title = {{Literate Programming}},
  year = {1984},
  journal = {{Computer Journal}},
  volume = {27},
  number = {2},
  pages = {97--111},
  doi = {10.1093/comjnl/27.2.97}
}"#,
        )
        .unwrap();

        let references =
            load_bibliography("references.bib", dir.path(), &NativeRuntime::new(), None).unwrap();
        assert_eq!(references.len(), 1);

        let reference = &references[0];
        assert_eq!(reference.id, "knuth84");
        assert_eq!(reference.ref_type, "article-journal");
        assert_eq!(
            reference.title.as_deref(),
            Some("<span class=\"nocase\">Literate Programming</span>")
        );
        assert_eq!(
            reference.container_title.as_deref(),
            Some("<span class=\"nocase\">Computer Journal</span>")
        );
        assert_eq!(
            reference.volume.as_ref().map(|value| value.as_str()),
            Some("27".to_string())
        );
        assert_eq!(
            reference.issue.as_ref().map(|value| value.as_str()),
            Some("2".to_string())
        );
        assert_eq!(reference.page.as_deref(), Some("97-111"));
        assert_eq!(reference.doi.as_deref(), Some("10.1093/comjnl/27.2.97"));
        assert_eq!(
            reference.author.as_ref().unwrap()[0].family.as_deref(),
            Some("Knuth")
        );
        assert_eq!(
            reference.author.as_ref().unwrap()[0].given.as_deref(),
            Some("Donald E.")
        );
        assert_eq!(
            reference.issued.as_ref().unwrap().date_parts,
            Some(vec![vec![1984]])
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_bibtex_von_part_particle_follows_useprefix() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("references.bib"),
            r#"@article{default,
  author = {de Vries, Anna and van der Berg, Klaas},
  title = {Default},
  year = {2019}
}
@article{useprefix,
  author = {de Vries, Anna},
  title = {Useprefix},
  year = {2019},
  options = {useprefix}
}
@article{useprefixtrue,
  author = {de Vries, Anna},
  title = {Useprefix true},
  year = {2019},
  options = {maxnames=3, useprefix = true}
}
@article{useprefixfalse,
  author = {de Vries, Anna},
  title = {Useprefix false},
  year = {2019},
  options = {useprefix=false}
}"#,
        )
        .unwrap();

        let references =
            load_bibliography("references.bib", dir.path(), &NativeRuntime::new(), None).unwrap();
        let particles = |id: &str| -> Vec<(Option<String>, Option<String>, Option<String>)> {
            references
                .iter()
                .find(|reference| reference.id == id)
                .unwrap()
                .author
                .as_ref()
                .unwrap()
                .iter()
                .map(|name| {
                    (
                        name.family.clone(),
                        name.dropping_particle.clone(),
                        name.non_dropping_particle.clone(),
                    )
                })
                .collect()
        };
        let s = |value: &str| Some(value.to_string());

        // biblatex's default (useprefix=false): the von-part drops.
        assert_eq!(
            particles("default"),
            vec![(s("Vries"), s("de"), None), (s("Berg"), s("van der"), None),]
        );
        assert_eq!(
            particles("useprefixfalse"),
            vec![(s("Vries"), s("de"), None)]
        );
        // useprefix: the von-part is kept with the family name.
        assert_eq!(particles("useprefix"), vec![(s("Vries"), None, s("de"))]);
        assert_eq!(
            particles("useprefixtrue"),
            vec![(s("Vries"), None, s("de"))]
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_bibtex_macros_crossrefs_and_types() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("references.bib"),
            r#"@string{journalname = {Journal of Testing}}
@proceedings{conf2024,
  title = {Proceedings of the Systems Conference},
  publisher = {Conference Press},
  year = {2024},
  journal = {Proceedings of the Systems Conference},
  editor = {Editor, Eve}
}
@inproceedings{paper2024,
  author = {Author, Ada},
  title = {A Paper},
  crossref = {conf2024},
  pages = {10--20}
}
@book{book2022,
  author = {Doe, Jane},
  title = {A Book},
  year = {2022}
}
@phdthesis{phd2020,
  author = {Graduate, Pat},
  title = {A Dissertation},
  school = {Example University},
  year = {2020}
}
@mastersthesis{masters2021,
  author = {Graduate, Max},
  title = {A Thesis},
  school = {Example College},
  year = {2021}
}
@techreport{report2023,
  author = {Reporter, Rita},
  title = {A Report},
  institution = {Example Institute},
  year = {2023}
}
@misc{misc2025,
  author = {{World Health Organization}},
  title = {A Report},
  year = {2025}
}
@unknownkind{unknown2026,
  author = {Doe, John},
  title = {An Unknown Item},
  year = {2026}
}
@article{macro2025,
  author = {Macro, Mary},
  title = {An Article},
  journal = journalname,
  year = {2025}
}"#,
        )
        .unwrap();

        let references =
            load_bibliography("references.bib", dir.path(), &NativeRuntime::new(), None).unwrap();
        let by_id = |id: &str| {
            references
                .iter()
                .find(|reference| reference.id == id)
                .unwrap()
        };

        assert_eq!(
            by_id("paper2024").container_title.as_deref(),
            Some("Proceedings of the systems conference")
        );
        assert_eq!(
            by_id("paper2024").editor.as_ref().unwrap()[0]
                .family
                .as_deref(),
            Some("Editor")
        );
        assert_eq!(by_id("paper2024").page.as_deref(), Some("10-20"));
        assert_eq!(
            by_id("paper2024").publisher.as_deref(),
            Some("Conference Press")
        );
        assert_eq!(by_id("book2022").ref_type, "book");
        assert_eq!(by_id("phd2020").ref_type, "thesis");
        assert_eq!(
            by_id("phd2020")
                .other
                .get("genre")
                .and_then(serde_json::Value::as_str),
            Some("PhD thesis")
        );
        assert_eq!(
            by_id("phd2020").get_variable("genre").as_deref(),
            Some("PhD thesis")
        );
        assert_eq!(
            by_id("masters2021")
                .other
                .get("genre")
                .and_then(serde_json::Value::as_str),
            Some("Master’s thesis")
        );
        assert_eq!(by_id("report2023").ref_type, "report");
        // BibTeX `institution` and `school` become the CSL publisher,
        // as in pandoc's citeproc (GH #1305).
        assert_eq!(
            by_id("report2023").publisher.as_deref(),
            Some("Example Institute")
        );
        assert_eq!(
            by_id("phd2020").publisher.as_deref(),
            Some("Example University")
        );
        assert_eq!(
            by_id("masters2021").publisher.as_deref(),
            Some("Example College")
        );
        assert_eq!(by_id("misc2025").ref_type, "");
        assert_eq!(
            by_id("misc2025").author.as_ref().unwrap()[0]
                .literal
                .as_deref(),
            Some("World Health Organization")
        );
        assert_eq!(by_id("unknown2026").ref_type, "");
        assert_eq!(
            by_id("macro2025").container_title.as_deref(),
            Some("Journal of Testing")
        );
        assert_eq!(
            by_id("paper2024").container_title.as_deref(),
            Some("Proceedings of the systems conference")
        );
    }

    /// `howpublished` joins the CSL publisher and `type` sets the genre, as
    /// in Pandoc's reader; a report's `number` is the CSL `number` (issue
    /// #1758).
    #[test]
    fn bibtex_howpublished_type_and_report_number() {
        let bib = r#"
@misc{news, title={T}, howpublished={Leidsch Dagblad}}
@misc{weblink, title={T}, howpublished={Online: \url{https://example.org/a_b}}}
@misc{both, title={T}, howpublished={How}, publisher={Pub}, type={Leaflet}}
@techreport{white, title={T}, institution={I}, type={White paper}, number={12}}
@report{term, title={T}, institution={I}, type={techreport}, issue={7}}
@techreport{untyped, title={T}, institution={I}}
@phdthesis{habil, title={T}, school={S}, type={Habilitation}}
@phdthesis{phd, title={T}, school={S}, type={}}
@thesis{master, title={T}, institution={S}, type={mathesis}}
@article{letter, title={T}, journal={J}, type={Letter}, number={5}}
"#;
        let rt = MemRuntime::new(&[("/mem/types.bib", bib)]);
        let references = load_bibliography("types.bib", Path::new("/mem"), &rt, None).unwrap();
        let fields: Vec<[Option<String>; 4]> = references
            .iter()
            .map(|r| ["publisher", "genre", "number", "issue"].map(|name| r.get_variable(name)))
            .collect();
        let expected = [
            [Some("Leidsch Dagblad"), None, None, None],
            [Some("Online: https://example.org/a_b"), None, None, None],
            [Some("How; Pub"), Some("Leaflet"), None, None],
            [Some("I"), Some("White paper"), Some("12"), None],
            [Some("I"), Some("technical report"), Some("7"), None],
            [Some("I"), None, None, None],
            [Some("S"), Some("Habilitation"), None, None],
            [Some("S"), Some("PhD thesis"), None, None],
            [Some("S"), Some("Master’s thesis"), None, None],
            [None, Some("Letter"), None, Some("5")],
        ]
        .map(|row| row.map(|value| value.map(str::to_string)));
        assert_eq!(fields, expected);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_bibtex_title_case_and_protected_spans() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("references.bib"),
            r#"@article{case,
  title = {Proceedings of NASA Systems: a {lowercase} Work with iPhone. Another Study}
}"#,
        )
        .unwrap();

        let references =
            load_bibliography("references.bib", dir.path(), &NativeRuntime::new(), None).unwrap();
        assert_eq!(
            references[0].title.as_deref(),
            Some(
                "Proceedings of NASA systems: a <span class=\"nocase\">lowercase</span> work with iPhone. Another study"
            )
        );

        let csl_text_case_title =
            quarto_citeproc::output::parse_csl_rich_text(references[0].title.as_deref().unwrap());
        let rendered =
            quarto_citeproc::output::inlines_to_markdown_string(&csl_text_case_title.to_inlines());
        assert_eq!(
            rendered,
            "Proceedings of NASA systems: a lowercase work with iPhone. Another study"
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_bibtex_journal_name_keeps_case() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("references.bib"),
            r#"@article{journal,
  title = {Mobility in Cities},
  journal = {Transportation Research Part A: Policy and Practice}
}
@article{journaltitle,
  journaltitle = {the Journal of {NASA} Things},
  shortjournal = {Transp. Res. Part A}
}
@misc{misc,
  journal = {AP News}
}
@inproceedings{paper,
  booktitle = {Proceedings of the Systems Conference}
}"#,
        )
        .unwrap();
        let references =
            load_bibliography("references.bib", dir.path(), &NativeRuntime::new(), None).unwrap();
        let by_id = |id: &str| references.iter().find(|r| r.id == id).unwrap();

        // A journal name is a proper name (issue #1759).
        let journal = by_id("journal");
        assert_eq!(
            journal.container_title.as_deref(),
            Some("Transportation Research Part A: Policy and Practice")
        );
        assert_eq!(journal.title.as_deref(), Some("Mobility in cities"));
        let journaltitle = by_id("journaltitle");
        assert_eq!(
            journaltitle.container_title.as_deref(),
            Some("the Journal of <span class=\"nocase\">NASA</span> Things")
        );
        assert_eq!(
            journaltitle.container_title_short.as_deref(),
            Some("Transp. Res. Part A")
        );
        assert_eq!(by_id("misc").container_title.as_deref(), Some("AP News"));
        // `booktitle` is still converted to sentence case, as in Pandoc.
        assert_eq!(
            by_id("paper").container_title.as_deref(),
            Some("Proceedings of the systems conference")
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_bibtex_non_english_keeps_title_case() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("references.bib"),
            r#"@article{nl,
  title = {Onderweg in Nederland {CBS} 2025},
  journal = {Tijdschrift voor Vervoerswetenschap}
}
@article{langid,
  title = {Onderweg in Nederland},
  langid = {dutch}
}
@article{english,
  title = {Travel in The Netherlands},
  langid = {british}
}"#,
        )
        .unwrap();
        let by_id = |references: &[Reference], id: &str| {
            references.iter().find(|r| r.id == id).cloned().unwrap()
        };

        // The document `lang` applies to entries without their own language.
        let references = load_bibliography(
            "references.bib",
            dir.path(),
            &NativeRuntime::new(),
            Some("nl"),
        )
        .unwrap();
        let nl = by_id(&references, "nl");
        assert_eq!(
            nl.title.as_deref(),
            Some("Onderweg in Nederland <span class=\"nocase\">CBS</span> 2025")
        );
        assert_eq!(
            nl.container_title.as_deref(),
            Some("Tijdschrift voor Vervoerswetenschap")
        );
        // An entry's own `langid` wins over the document `lang`.
        assert_eq!(
            by_id(&references, "english").title.as_deref(),
            Some("Travel in the netherlands")
        );

        // Without a document `lang`, English is assumed unless `langid` says
        // otherwise.
        let references =
            load_bibliography("references.bib", dir.path(), &NativeRuntime::new(), None).unwrap();
        assert_eq!(
            by_id(&references, "nl").title.as_deref(),
            Some("Onderweg in nederland <span class=\"nocase\">CBS</span> 2025")
        );
        assert_eq!(
            by_id(&references, "langid").title.as_deref(),
            Some("Onderweg in Nederland")
        );
    }

    #[test]
    fn test_is_english_language() {
        for lang in ["en", "en-US", "EN-gb", "english", "British", "american"] {
            assert!(is_english_language(lang), "{lang}");
        }
        for lang in ["nl", "nl-NL", "dutch", "de", "german", "fr-CA"] {
            assert!(!is_english_language(lang), "{lang}");
        }
    }

    // ---- CSL YAML bibliography files (bd-lr7ehdp9, issue #1407) ----

    #[cfg(not(target_arch = "wasm32"))]
    fn load_yaml_bibliography(
        name: &str,
        content: &str,
    ) -> Result<Vec<Reference>, CiteprocFilterError> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(name), content).unwrap();
        load_bibliography(name, dir.path(), &NativeRuntime::new(), None)
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_csl_yaml_references_key() {
        // Pandoc's CSL YAML: a `references:` list, optionally inside
        // `---` / `...` document markers. Numbers, date-parts, and
        // fields Reference has no slot for all survive.
        let references = load_yaml_bibliography(
            "refs.yaml",
            "---\nreferences:\n- id: lamport94\n  type: book\n  title: A Document Preparation System\n  volume: 3\n  author:\n  - family: Lamport\n    given: Leslie\n  issued:\n    date-parts: [[1994, 2]]\n  custom-thing: kept\n...\n",
        )
        .unwrap();
        assert_eq!(references.len(), 1);
        let reference = &references[0];
        assert_eq!(reference.id, "lamport94");
        assert_eq!(reference.ref_type, "book");
        assert_eq!(
            reference.title.as_deref(),
            Some("A Document Preparation System")
        );
        assert_eq!(
            reference.volume.as_ref().map(|value| value.as_str()),
            Some("3".to_string())
        );
        assert_eq!(
            reference.author.as_ref().unwrap()[0].family.as_deref(),
            Some("Lamport")
        );
        assert_eq!(
            reference.issued.as_ref().unwrap().date_parts,
            Some(vec![vec![1994, 2]])
        );
        assert!(reference.other.contains_key("custom-thing"));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_csl_yaml_bare_list_and_yml_extension() {
        // Pandoc also accepts a bare top-level list.
        let references =
            load_yaml_bibliography("refs.yml", "- id: a\n  type: book\n- id: b\n  type: book\n")
                .unwrap();
        let ids: Vec<_> = references.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_csl_yaml_without_references_is_empty() {
        // Pandoc reads a YAML file with no `references:` as no references.
        assert!(
            load_yaml_bibliography("refs.yaml", "title: nothing here\n")
                .unwrap()
                .is_empty()
        );
        assert!(load_yaml_bibliography("refs.yaml", "").unwrap().is_empty());
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_csl_yaml_malformed_returns_parse_error() {
        assert!(matches!(
            load_yaml_bibliography("refs.yaml", "references: [unclosed\n"),
            Err(CiteprocFilterError::BibliographyParseError(_, _))
        ));
        assert!(matches!(
            load_yaml_bibliography("refs.yaml", "references: not-a-list\n"),
            Err(CiteprocFilterError::BibliographyParseError(_, _))
        ));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn test_load_bibtex_malformed_file_returns_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("malformed.bib"),
            "@article{broken, title = {",
        )
        .unwrap();

        assert!(matches!(
            load_bibliography("malformed.bib", dir.path(), &NativeRuntime::new(), None),
            Err(CiteprocFilterError::BibliographyParseError(_, _))
        ));
    }

    #[test]
    fn test_load_csl_style_default() {
        let config = CiteprocConfig::default();
        let result = load_csl_style(&config, Path::new("."), &NativeRuntime::new());
        assert!(result.is_ok());
    }

    #[test]
    fn test_load_csl_style_invalid_path() {
        let config = CiteprocConfig {
            csl: Some("/nonexistent/path/style.csl".to_string()),
            ..Default::default()
        };
        let result = load_csl_style(&config, Path::new("."), &NativeRuntime::new());
        assert!(result.is_err());
    }

    #[test]
    fn test_insert_bibliography_appends_when_no_refs_div() {
        let mut blocks = vec![Block::Paragraph(crate::pandoc::Paragraph {
            content: vec![str_inline("Content")],
            source_info: si(),
        })];
        let bib_blocks = vec![Block::Paragraph(crate::pandoc::Paragraph {
            content: vec![str_inline("Ref 1")],
            source_info: si(),
        })];

        insert_bibliography(&mut blocks, bib_blocks);

        assert_eq!(blocks.len(), 2);
        if let Block::Div(d) = &blocks[1] {
            assert_eq!(d.attr.0, "refs");
            assert!(d.attr.1.contains(&"references".to_string()));
            assert!(d.attr.1.contains(&"csl-bib-body".to_string()));
        } else {
            panic!("Expected Div at end");
        }
    }

    #[test]
    fn test_insert_bibliography_adds_classes_to_existing_refs_div() {
        let mut blocks = vec![Block::Div(Box::new(crate::pandoc::Div {
            attr: (
                "refs".to_string(),
                vec![], // No classes initially
                hashlink::LinkedHashMap::new(),
            )
                .into(),
            content: vec![],
            source_info: si(),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
        }))];
        let bib_blocks = vec![Block::Paragraph(crate::pandoc::Paragraph {
            content: vec![str_inline("Ref 1")],
            source_info: si(),
        })];

        insert_bibliography(&mut blocks, bib_blocks);

        assert_eq!(blocks.len(), 1);
        if let Block::Div(d) = &blocks[0] {
            // Should have added the classes
            assert!(d.attr.1.contains(&"references".to_string()));
            assert!(d.attr.1.contains(&"csl-bib-body".to_string()));
        }
    }

    // ── Reads go through the runtime, never `std::fs` (R9 task 1) ─────────
    //
    // `MemRuntime` serves a few files that exist nowhere on disk and fails
    // every other operation: a citeproc pass that still touched `std::fs`
    // would not find `/mem/refs.bib` and the tests below would fail. (On
    // `wasm32-unknown-unknown` `std::fs` is an unsupported stub, which is the
    // bug these tests pin from the native side.)

    struct MemRuntime {
        files: std::collections::HashMap<PathBuf, String>,
    }

    impl MemRuntime {
        fn new(files: &[(&str, &str)]) -> Self {
            Self {
                files: files
                    .iter()
                    .map(|(p, c)| (PathBuf::from(p), c.to_string()))
                    .collect(),
            }
        }
    }

    fn unsupported<T>() -> quarto_system_runtime::RuntimeResult<T> {
        Err(quarto_system_runtime::RuntimeError::NotSupported(
            "MemRuntime".to_string(),
        ))
    }

    #[async_trait::async_trait]
    impl SystemRuntime for MemRuntime {
        fn file_read(&self, path: &Path) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            self.files
                .get(path)
                .map(|c| c.as_bytes().to_vec())
                .ok_or_else(|| {
                    quarto_system_runtime::RuntimeError::Io(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "No such file or directory (in memory)",
                    ))
                })
        }
        fn file_write(&self, _: &Path, _: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            unsupported()
        }
        fn path_exists(
            &self,
            path: &Path,
            _: Option<quarto_system_runtime::PathKind>,
        ) -> quarto_system_runtime::RuntimeResult<bool> {
            Ok(self.files.contains_key(path))
        }
        fn canonicalize(&self, path: &Path) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(path.to_path_buf())
        }
        fn path_metadata(
            &self,
            _: &Path,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::PathMetadata> {
            unsupported()
        }
        fn file_copy(&self, _: &Path, _: &Path) -> quarto_system_runtime::RuntimeResult<()> {
            unsupported()
        }
        fn path_rename(&self, _: &Path, _: &Path) -> quarto_system_runtime::RuntimeResult<()> {
            unsupported()
        }
        fn file_remove(&self, _: &Path) -> quarto_system_runtime::RuntimeResult<()> {
            unsupported()
        }
        fn dir_create(&self, _: &Path, _: bool) -> quarto_system_runtime::RuntimeResult<()> {
            unsupported()
        }
        fn dir_remove(&self, _: &Path, _: bool) -> quarto_system_runtime::RuntimeResult<()> {
            unsupported()
        }
        fn dir_list(&self, _: &Path) -> quarto_system_runtime::RuntimeResult<Vec<PathBuf>> {
            unsupported()
        }
        fn cwd(&self) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            Ok(PathBuf::from("/mem"))
        }
        fn temp_dir(
            &self,
            _: &str,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::TempDir> {
            unsupported()
        }
        fn exec_pipe(
            &self,
            _: &str,
            _: &[&str],
            _: &[u8],
        ) -> quarto_system_runtime::RuntimeResult<Vec<u8>> {
            unsupported()
        }
        fn exec_command(
            &self,
            _: &str,
            _: &[&str],
            _: Option<&[u8]>,
        ) -> quarto_system_runtime::RuntimeResult<quarto_system_runtime::CommandOutput> {
            unsupported()
        }
        fn env_get(&self, _: &str) -> quarto_system_runtime::RuntimeResult<Option<String>> {
            Ok(None)
        }
        fn env_all(
            &self,
        ) -> quarto_system_runtime::RuntimeResult<std::collections::HashMap<String, String>>
        {
            Ok(Default::default())
        }
        async fn fetch_url(
            &self,
            _: &str,
        ) -> quarto_system_runtime::RuntimeResult<(Vec<u8>, String)> {
            unsupported()
        }
        fn os_name(&self) -> &'static str {
            "mem"
        }
        fn arch(&self) -> &'static str {
            "mem"
        }
        fn cpu_time(&self) -> quarto_system_runtime::RuntimeResult<u64> {
            unsupported()
        }
        fn xdg_dir(
            &self,
            _: quarto_system_runtime::XdgDirKind,
            _: Option<&Path>,
        ) -> quarto_system_runtime::RuntimeResult<PathBuf> {
            unsupported()
        }
        fn stdout_write(&self, _: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            unsupported()
        }
        fn stderr_write(&self, _: &[u8]) -> quarto_system_runtime::RuntimeResult<()> {
            unsupported()
        }
    }

    const MEM_BIB: &str = "@book{knuth1984,\n  author = {Knuth, Donald E.},\n  title = {The TeXbook},\n  year = {1984}\n}\n";

    fn cite_pandoc(meta: ConfigValue) -> Pandoc {
        Pandoc {
            meta,
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: vec![make_cite("knuth1984")],
                source_info: si(),
            })],
        }
    }

    #[test]
    fn localize_quotes_uses_locale_marks_and_alternates_when_nested() {
        // Issue #1110: Pandoc's citeproc writes the locale's quote marks as
        // text in a Span; nested quotes take the inner marks.
        let quotes = QuoteConfig {
            outer_open: "„".to_string(),
            outer_close: "“".to_string(),
            inner_open: "‚".to_string(),
            inner_close: "‘".to_string(),
        };
        let quoted = |content: Inlines| {
            Inline::Quoted(Box::new(Quoted {
                quote_type: QuoteType::DoubleQuote,
                content,
                source_info: si(),
            }))
        };
        let mut inlines = vec![quoted(vec![
            str_inline("a "),
            quoted(vec![str_inline("b")]),
        ])];
        localize_quotes(&mut inlines, &quotes, 0);
        merge_adjacent_strs(&mut inlines);
        assert_eq!(inlines_to_text(&inlines), "„a ‚b‘“");
        assert!(matches!(&inlines[0], Inline::Span(_)));
    }

    #[test]
    fn bibliography_is_read_through_the_runtime() {
        let rt = MemRuntime::new(&[("/mem/refs.bib", MEM_BIB)]);
        let refs = load_bibliography("refs.bib", Path::new("/mem"), &rt, None).unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].id, "knuth1984");
    }

    #[test]
    fn csl_style_is_read_through_the_runtime() {
        // A one-entry CSL that is not the default style, only in memory.
        let csl = r#"<?xml version="1.0" encoding="utf-8"?>
<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text" default-locale="en-US">
  <info><title>Mem</title><id>mem</id><updated>2026-01-01T00:00:00+00:00</updated></info>
  <citation><layout><text variable="citation-number" prefix="[" suffix="]"/></layout></citation>
  <bibliography><layout><text variable="title"/></layout></bibliography>
</style>
"#;
        let rt = MemRuntime::new(&[("/mem/style.csl", csl)]);
        let config = CiteprocConfig {
            csl: Some("style.csl".to_string()),
            ..Default::default()
        };
        assert!(load_csl_style(&config, Path::new("/mem"), &rt).is_ok());
    }

    #[test]
    fn apply_citeproc_filter_resolves_a_cite_from_an_in_memory_bibliography() {
        let rt = MemRuntime::new(&[("/mem/refs.bib", MEM_BIB)]);
        let pandoc = cite_pandoc(meta_map(vec![("bibliography", meta_string("refs.bib"))]));
        let (out, _, _, manifest) =
            apply_citeproc_filter(pandoc, ASTContext::new(), "typst", Path::new("/mem"), &rt)
                .unwrap();
        assert!(manifest.is_some(), "the citation must have resolved");
        // The `Cite` node is gone from the body and a bibliography block follows.
        assert!(
            out.blocks.len() >= 2,
            "no bibliography block: {:?}",
            out.blocks.len()
        );
        if let Block::Paragraph(p) = &out.blocks[0] {
            assert!(!p.content.iter().any(|i| matches!(i, Inline::Cite(_))));
        }
    }

    #[test]
    fn missing_bibliography_names_the_file_not_a_platform_error() {
        let rt = MemRuntime::new(&[]);
        let pandoc = cite_pandoc(meta_map(vec![("bibliography", meta_string("refs.bib"))]));
        let err = apply_citeproc_filter(pandoc, ASTContext::new(), "typst", Path::new("/mem"), &rt)
            .expect_err("a missing bibliography must fail");
        let msg = err.to_string();
        let expected = Path::new("/mem").join("refs.bib");
        assert!(msg.contains(&expected.display().to_string()), "{msg}");
        assert!(!msg.contains("not supported on this platform"), "{msg}");
    }

    #[test]
    fn missing_csl_names_the_file() {
        let rt = MemRuntime::new(&[("/mem/refs.bib", MEM_BIB)]);
        let pandoc = cite_pandoc(meta_map(vec![
            ("bibliography", meta_string("refs.bib")),
            ("csl", meta_string("absent.csl")),
        ]));
        let err = apply_citeproc_filter(pandoc, ASTContext::new(), "typst", Path::new("/mem"), &rt)
            .expect_err("a missing CSL must fail");
        let msg = err.to_string();
        let expected = Path::new("/mem").join("absent.csl");
        assert!(msg.contains(&expected.display().to_string()), "{msg}");
    }

    // ---- Bibliography scope: cited + nocite only (issue #1109, bd-o5zfde39) ----
    //
    // Pandoc / Quarto 1 list only references the document cites (anywhere,
    // metadata included) plus those named in `nocite`; `nocite: "@*"` lists
    // all of them. See Pandoc's `getReferences` in Text/Pandoc/Citeproc.hs.

    const SCOPE_BIB: &str = "@book{uncited,\n  author = {Doe, John},\n  title = {Uncited Work},\n  year = {2021}\n}\n\n\
@book{cited,\n  author = {Smith, Jane},\n  title = {Cited Work},\n  year = {2020}\n}\n\n\
@book{extra,\n  author = {Brown, Bob},\n  title = {Nocite Work},\n  year = {2018}\n}\n";

    /// A numeric style whose bibliography has no `<sort>`: entries print
    /// `[n]` then the title, in citation-number order of registration.
    const NUMERIC_CSL: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text" default-locale="en-US">
  <info><title>Numeric</title><id>numeric</id><updated>2026-01-01T00:00:00+00:00</updated></info>
  <citation><layout><text variable="citation-number" prefix="[" suffix="]"/></layout></citation>
  <bibliography><layout><text variable="citation-number" prefix="[" suffix="] "/><text variable="title"/></layout></bibliography>
</style>
"#;

    fn meta_inlines(inlines: Vec<Inline>) -> ConfigValue {
        ConfigValue {
            value: ConfigValueKind::PandocInlines(inlines),
            source_info: quarto_source_map::SourceInfo::for_test(),
            merge_op: quarto_pandoc_types::config_value::MergeOp::default(),
        }
    }

    /// Run the filter on a document citing `cited` against `SCOPE_BIB`, with
    /// `extra_meta` added to the metadata.
    fn render_scoped(extra_meta: Vec<(&str, ConfigValue)>, files: &[(&str, &str)]) -> Pandoc {
        render_citing(&["cited"], extra_meta, files)
    }

    /// Like [`render_scoped`], but the body cites `cited_ids`, one
    /// citation each, in order.
    fn render_citing(
        cited_ids: &[&str],
        extra_meta: Vec<(&str, ConfigValue)>,
        files: &[(&str, &str)],
    ) -> Pandoc {
        let mut all_files = vec![("/mem/refs.bib", SCOPE_BIB)];
        all_files.extend_from_slice(files);
        let rt = MemRuntime::new(&all_files);
        let mut meta = vec![("bibliography", meta_string("refs.bib"))];
        meta.extend(extra_meta);
        let pandoc = Pandoc {
            meta: meta_map(meta),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content: cited_ids.iter().map(|id| make_cite(id)).collect(),
                source_info: si(),
            })],
        };
        let (out, _, _, _) =
            apply_citeproc_filter(pandoc, ASTContext::new(), "html", Path::new("/mem"), &rt)
                .unwrap();
        out
    }

    /// Run the filter for `target_format` on a citing paragraph followed by
    /// `tail`, with `reference-section-title: title`, and describe each
    /// output block after the paragraph.
    fn blocks_after_citation(
        target_format: &str,
        title: ConfigValue,
        extra_meta: Vec<(&str, ConfigValue)>,
        tail: Vec<Block>,
    ) -> Vec<String> {
        let rt = MemRuntime::new(&[("/mem/refs.bib", MEM_BIB)]);
        let mut meta = vec![
            ("bibliography", meta_string("refs.bib")),
            ("reference-section-title", title),
        ];
        meta.extend(extra_meta);
        let mut pandoc = cite_pandoc(meta_map(meta));
        pandoc.blocks.extend(tail);
        let (out, _, _, _) = apply_citeproc_filter(
            pandoc,
            ASTContext::new(),
            target_format,
            Path::new("/mem"),
            &rt,
        )
        .unwrap();
        out.blocks[1..]
            .iter()
            .map(|block| match block {
                Block::Header(h) => format!(
                    "h{} #{} .{} {}",
                    h.level,
                    h.attr.0,
                    h.attr.1.join("."),
                    inlines_to_text(&h.content)
                ),
                Block::Div(d) => format!("div #{} ({})", d.attr.0, d.content.len()),
                other => format!("{other:?}"),
            })
            .collect()
    }

    /// `reference-section-title` heads the bibliography citeproc appends, as
    /// in Pandoc (issue #1674).
    #[test]
    fn reference_section_title_heads_an_appended_bibliography() {
        for format in ["docx", "typst", "latex", "epub"] {
            assert_eq!(
                blocks_after_citation(format, meta_string("Sources"), vec![], vec![]),
                ["h1 #bibliography .unnumbered Sources", "div #refs (1)"],
                "{format}"
            );
        }
    }

    /// A title from front matter keeps its markup, as in Pandoc.
    #[test]
    fn reference_section_title_keeps_inline_markup() {
        let emph = Inline::Emph(crate::pandoc::Emph {
            content: vec![str_inline("Sources")],
            source_info: si(),
        });
        let meta = meta_map(vec![(
            "reference-section-title",
            meta_inlines(vec![emph.clone()]),
        )]);
        let Some(Block::Header(header)) = reference_section_heading(&meta) else {
            panic!("expected a heading");
        };
        assert_eq!(header.content, vec![emph]);
    }

    /// Q2's HTML appendix writes this heading itself.
    #[test]
    fn reference_section_title_adds_no_heading_for_html() {
        for format in ["html", "revealjs"] {
            assert_eq!(
                blocks_after_citation(format, meta_string("Sources"), vec![], vec![]),
                ["div #refs (1)"],
                "{format}"
            );
        }
    }

    /// The author who places `#refs` writes the heading too.
    #[test]
    fn reference_section_title_adds_no_heading_to_an_authored_refs_div() {
        let refs = Block::Div(Box::new(crate::pandoc::Div {
            attr: ("refs".to_string(), vec![], hashlink::LinkedHashMap::new()).into(),
            content: vec![],
            source_info: si(),
            attr_source: crate::pandoc::AttrSourceInfo::empty(),
        }));
        assert_eq!(
            blocks_after_citation("docx", meta_string("Sources"), vec![], vec![refs]),
            ["div #refs (1)"]
        );
    }

    #[test]
    fn reference_section_title_adds_no_heading_without_a_bibliography() {
        let suppress = vec![(
            "suppress-bibliography",
            ConfigValue::new_bool(true, quarto_source_map::SourceInfo::for_test()),
        )];
        assert!(blocks_after_citation("docx", meta_string("Sources"), suppress, vec![]).is_empty());
    }

    /// A blank title counts as unset, as it does in the HTML appendix.
    #[test]
    fn blank_reference_section_title_adds_no_heading() {
        assert_eq!(
            blocks_after_citation("docx", meta_string("  "), vec![], vec![]),
            ["div #refs (1)"]
        );
    }

    /// The bibliography entries (`ref-<id>` Divs) in output order, with
    /// each entry's plain text.
    fn bibliography_entries(pandoc: &Pandoc) -> Vec<(String, String)> {
        fn walk(blocks: &[Block], out: &mut Vec<(String, String)>) {
            for block in blocks {
                if let Block::Div(d) = block {
                    if let Some(id) = d.attr.0.strip_prefix("ref-") {
                        let mut text = String::new();
                        for b in &d.content {
                            match b {
                                Block::Paragraph(p) => text.push_str(&inlines_to_text(&p.content)),
                                Block::Plain(p) => text.push_str(&inlines_to_text(&p.content)),
                                _ => {}
                            }
                        }
                        out.push((id.to_string(), text));
                    } else {
                        walk(&d.content, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(&pandoc.blocks, &mut out);
        out
    }

    /// A BibTeX `@misc` entry has no CSL type, as in Pandoc, so the
    /// default style renders it as a generic document: no quoted title,
    /// no "Preprint" (issue #1311).
    #[test]
    fn bibtex_misc_renders_as_generic_document() {
        let bib = "@misc{m, author={Doe, Jane}, title={A web page}, year={2023}, \
                   url={https://example.org}}";
        let rt = MemRuntime::new(&[("/mem/misc.bib", bib)]);
        let pandoc = Pandoc {
            meta: meta_map(vec![
                ("bibliography", meta_string("misc.bib")),
                ("nocite", meta_string("@m")),
            ]),
            blocks: vec![],
        };
        let (out, _, _, _) =
            apply_citeproc_filter(pandoc, ASTContext::new(), "html", Path::new("/mem"), &rt)
                .unwrap();
        let entries = bibliography_entries(&out);
        assert_eq!(entries.len(), 1, "{entries:?}");
        let text = &entries[0].1;
        assert!(!text.contains("Preprint"), "{text}");
        assert!(!text.contains('\u{201C}'), "{text}");
        assert!(text.contains("A Web Page"), "{text}");
    }

    /// The default style prints a `@misc` entry's `howpublished` and a
    /// report's `type` with its number (issue #1758).
    #[test]
    fn bibtex_howpublished_and_report_type_are_rendered() {
        let bib = "@misc{news, author={Jansen, Piet}, title={A news item}, \
                   howpublished={Leidsch Dagblad}, year={2025}}\n\
                   @techreport{report, author={Smith, Ann}, title={A report}, \
                   institution={Example Institute}, type={White paper}, number={12}, year={2024}}";
        let rt = MemRuntime::new(&[("/mem/refs.bib", bib)]);
        let pandoc = Pandoc {
            meta: meta_map(vec![
                ("bibliography", meta_string("refs.bib")),
                ("nocite", meta_string("@*")),
            ]),
            blocks: vec![],
        };
        let (out, _, _, _) =
            apply_citeproc_filter(pandoc, ASTContext::new(), "html", Path::new("/mem"), &rt)
                .unwrap();
        let entries: Vec<String> = bibliography_entries(&out)
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        assert_eq!(
            entries,
            [
                "Jansen, Piet. 2025. A News Item. Leidsch Dagblad.",
                "Smith, Ann. 2024. A Report. White Paper No. 12. Example Institute.",
            ]
        );
    }

    fn entry_ids(pandoc: &Pandoc) -> Vec<String> {
        let mut ids: Vec<String> = bibliography_entries(pandoc)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        ids.sort();
        ids
    }

    #[test]
    fn bibliography_lists_only_cited_references() {
        let out = render_scoped(vec![], &[]);
        assert_eq!(entry_ids(&out), vec!["cited"]);
    }

    #[test]
    fn nocite_citation_adds_its_reference() {
        let out = render_scoped(
            vec![("nocite", meta_inlines(vec![make_cite("extra")]))],
            &[],
        );
        assert_eq!(entry_ids(&out), vec!["cited", "extra"]);
    }

    #[test]
    fn nocite_wildcard_citation_lists_every_reference() {
        let out = render_scoped(vec![("nocite", meta_inlines(vec![make_cite("*")]))], &[]);
        assert_eq!(entry_ids(&out), vec!["cited", "extra", "uncited"]);
    }

    #[test]
    fn nocite_plain_string_ids_add_their_references() {
        // `nocite: !str "@extra, @uncited"` stays a plain string.
        let out = render_scoped(vec![("nocite", meta_string("@extra, @uncited"))], &[]);
        assert_eq!(entry_ids(&out), vec!["cited", "extra", "uncited"]);
    }

    #[test]
    fn nocite_plain_string_wildcard_lists_every_reference() {
        // `nocite: !str "@*"`, the workaround until `@*` parses (bd-ae2i9ei1).
        let out = render_scoped(vec![("nocite", meta_string("@*"))], &[]);
        assert_eq!(entry_ids(&out), vec!["cited", "extra", "uncited"]);
    }

    #[test]
    fn citation_in_other_metadata_counts_as_cited() {
        // Pandoc collects citation ids from the whole document, metadata
        // included.
        let out = render_scoped(
            vec![("abstract", meta_inlines(vec![make_cite("extra")]))],
            &[],
        );
        assert_eq!(entry_ids(&out), vec!["cited", "extra"]);
    }

    #[test]
    fn inline_references_are_scoped_too() {
        let reference = |id: &str| {
            meta_map(vec![
                ("id", meta_string(id)),
                ("type", meta_string("book")),
                ("title", meta_string(id)),
            ])
        };
        let out = render_scoped(
            vec![
                (
                    "references",
                    meta_array(vec![reference("inline-uncited"), reference("inline-extra")]),
                ),
                ("nocite", meta_inlines(vec![make_cite("inline-extra")])),
            ],
            &[],
        );
        assert_eq!(entry_ids(&out), vec!["cited", "inline-extra"]);
    }

    #[test]
    fn nocite_entries_are_numbered_after_cited_ones() {
        let out = render_scoped(
            vec![
                ("csl", meta_string("numeric.csl")),
                ("nocite", meta_inlines(vec![make_cite("extra")])),
            ],
            &[("/mem/numeric.csl", NUMERIC_CSL)],
        );
        let entries = bibliography_entries(&out);
        assert_eq!(
            entries,
            vec![
                ("cited".to_string(), "[1] Cited work".to_string()),
                ("extra".to_string(), "[2] Nocite work".to_string()),
            ]
        );
    }

    #[test]
    fn nocite_only_work_takes_part_in_year_suffixes() {
        // Issue #1763; expected strings are Pandoc's.
        const SAME_YEAR_BIB: &str = "@book{a,\n  author = {Smith, Jane},\n  title = {First Book},\n  year = {2026}\n}\n\n\
@book{b,\n  author = {Smith, Jane},\n  title = {Second Book},\n  year = {2026}\n}\n";
        for nocite in ["b", "*"] {
            let out = render_citing(
                &["a"],
                vec![("nocite", meta_inlines(vec![make_cite(nocite)]))],
                // Replaces `SCOPE_BIB`.
                &[("/mem/refs.bib", SAME_YEAR_BIB)],
            );
            let [Inline::Cite(cite)] = first_paragraph(&out) else {
                panic!("expected one Cite: {:?}", out.blocks[0]);
            };
            assert_eq!(inlines_to_text(&cite.content), "(Smith 2026a)");
            assert_eq!(
                bibliography_entries(&out),
                vec![
                    (
                        "a".to_string(),
                        "Smith, Jane. 2026a. First Book.".to_string()
                    ),
                    (
                        "b".to_string(),
                        "Smith, Jane. 2026b. Second Book.".to_string()
                    ),
                ]
            );
        }
    }

    // ---- Unsorted styles list by citation number (bd-mumobar8) ----
    //
    // `NUMERIC_CSL` has no bibliography `<sort>`. Pandoc lists cited entries
    // by citation number, then uncited (`nocite`) entries in load order,
    // whatever order `nocite` names them in. `SCOPE_BIB` load order is
    // `uncited`, `cited`, `extra`.

    #[test]
    fn unsorted_style_lists_cited_entries_in_citation_order() {
        let out = render_citing(
            &["extra", "cited"],
            vec![("csl", meta_string("numeric.csl"))],
            &[("/mem/numeric.csl", NUMERIC_CSL)],
        );
        assert_eq!(
            bibliography_entries(&out),
            vec![
                ("extra".to_string(), "[1] Nocite work".to_string()),
                ("cited".to_string(), "[2] Cited work".to_string()),
            ]
        );
    }

    #[test]
    fn unsorted_style_lists_nocite_entries_in_load_order() {
        let out = render_scoped(
            vec![
                ("csl", meta_string("numeric.csl")),
                (
                    "nocite",
                    meta_inlines(vec![make_cite("extra"), make_cite("uncited")]),
                ),
            ],
            &[("/mem/numeric.csl", NUMERIC_CSL)],
        );
        assert_eq!(
            bibliography_entries(&out),
            vec![
                ("cited".to_string(), "[1] Cited work".to_string()),
                ("uncited".to_string(), "[2] Uncited work".to_string()),
                ("extra".to_string(), "[3] Nocite work".to_string()),
            ]
        );
    }

    // ---- Unknown citation keys (issue #1111, bd-s1kn2w1r) ----
    //
    // Pandoc's citeproc warns `citation X not found` and renders the item
    // as bold `X?`, keeping the citation's own affixes and delimiters,
    // the item's prefix, and dropping its suffix. The item gets no
    // citation number. Q2 matches that, and the warning carries code
    // Q-23-2 and the key's span in the source.

    /// A span in a made-up source file, distinct from `si()`, so a test
    /// can tell the key's location apart from every other node's.
    fn key_span(start: usize) -> quarto_source_map::SourceInfo {
        quarto_source_map::SourceInfo::original(quarto_source_map::FileId(7), start, start + 12)
    }

    /// One `Cite` holding `items` (id, prefix, suffix, id_source).
    fn cite_items(items: &[(&str, &str, &str, Option<quarto_source_map::SourceInfo>)]) -> Inline {
        let words = |text: &str| -> Vec<Inline> {
            if text.is_empty() {
                vec![]
            } else {
                vec![str_inline(text)]
            }
        };
        Inline::Cite(Box::new(crate::pandoc::Cite {
            citations: items
                .iter()
                .map(|(id, prefix, suffix, id_source)| crate::pandoc::Citation {
                    id: id.to_string(),
                    prefix: words(prefix),
                    suffix: words(suffix),
                    mode: crate::pandoc::CitationMode::NormalCitation,
                    note_num: 0,
                    hash: 0,
                    id_source: id_source.clone(),
                })
                .collect(),
            content: vec![],
            source_info: si(),
        }))
    }

    /// Run the filter on one paragraph of `content` against `SCOPE_BIB`.
    fn render_paragraph(
        content: Vec<Inline>,
        extra_meta: Vec<(&str, ConfigValue)>,
        files: &[(&str, &str)],
    ) -> (Pandoc, Vec<DiagnosticMessage>) {
        let mut all_files = vec![("/mem/refs.bib", SCOPE_BIB)];
        all_files.extend_from_slice(files);
        let rt = MemRuntime::new(&all_files);
        let mut meta = vec![("bibliography", meta_string("refs.bib"))];
        meta.extend(extra_meta);
        let pandoc = Pandoc {
            meta: meta_map(meta),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content,
                source_info: si(),
            })],
        };
        let (out, _, diagnostics, _) =
            apply_citeproc_filter(pandoc, ASTContext::new(), "typst", Path::new("/mem"), &rt)
                .expect("an unknown citation key must not fail the render");
        (out, diagnostics)
    }

    fn first_paragraph(pandoc: &Pandoc) -> &[Inline] {
        match &pandoc.blocks[0] {
            Block::Paragraph(p) => &p.content,
            other => panic!("expected a paragraph first, got {other:?}"),
        }
    }

    fn has_strong(inlines: &[Inline], text: &str) -> bool {
        inlines.iter().any(|i| match i {
            Inline::Strong(s) => inlines_to_text(&s.content) == text,
            Inline::Cite(c) => has_strong(&c.content, text),
            Inline::Span(s) => has_strong(&s.content, text),
            _ => false,
        })
    }

    fn assert_missing_key_warning(
        d: &DiagnosticMessage,
        key: &str,
        location: &quarto_source_map::SourceInfo,
    ) {
        assert_eq!(d.code.as_deref(), Some("Q-23-2"), "{d:?}");
        assert_eq!(
            d.kind,
            quarto_error_reporting::DiagnosticKind::Warning,
            "{d:?}"
        );
        assert_eq!(d.location.as_ref(), Some(location), "{d:?}");
        let text = d.to_text(None);
        assert!(text.contains(key), "the message must name the key: {text}");
    }

    #[test]
    fn unknown_key_renders_as_bold_marker_and_warns_at_its_source() {
        let (out, diagnostics) = render_paragraph(
            vec![cite_items(&[
                ("cited", "", "", None),
                ("missing2020", "", "", Some(key_span(40))),
            ])],
            vec![],
            &[],
        );
        let para = first_paragraph(&out);
        assert_eq!(inlines_to_text(para), "(Smith 2020; missing2020?)");
        assert!(has_strong(para, "missing2020?"), "{para:?}");
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_missing_key_warning(&diagnostics[0], "missing2020", &key_span(40));
    }

    #[test]
    fn unknown_key_keeps_its_prefix_and_drops_its_suffix() {
        let (out, _) = render_paragraph(
            vec![cite_items(&[("missing2020", "see", ", p. 3", None)])],
            vec![],
            &[],
        );
        assert_eq!(inlines_to_text(first_paragraph(&out)), "(see missing2020?)");
    }

    #[test]
    fn each_unknown_key_warns_once_at_its_first_citation() {
        let (_, diagnostics) = render_paragraph(
            vec![
                cite_items(&[("missing2020", "", "", Some(key_span(10)))]),
                cite_items(&[("alsomissing", "", "", Some(key_span(30)))]),
                cite_items(&[("missing2020", "", "", Some(key_span(50)))]),
            ],
            vec![],
            &[],
        );
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
        assert_missing_key_warning(&diagnostics[0], "missing2020", &key_span(10));
        assert_missing_key_warning(&diagnostics[1], "alsomissing", &key_span(30));
    }

    #[test]
    fn unknown_key_takes_no_citation_number() {
        let (out, _) = render_paragraph(
            vec![
                cite_items(&[("missing2020", "", "", None)]),
                Inline::Space(Space { source_info: si() }),
                cite_items(&[("cited", "", "", None)]),
            ],
            vec![("csl", meta_string("numeric.csl"))],
            &[("/mem/numeric.csl", NUMERIC_CSL)],
        );
        assert_eq!(inlines_to_text(first_paragraph(&out)), "missing2020? [1]");
        assert_eq!(
            bibliography_entries(&out),
            vec![("cited".to_string(), "[1] Cited work".to_string())]
        );
    }

    // ---- The same check where Typst resolves citations itself ----
    //
    // With `citeproc: false` (Typst's default) the `Cite` nodes reach
    // Typst, which fails the whole compile on an unknown key and points
    // at the generated `.typ`. `check_citation_keys` runs the same lookup
    // first: it warns at the key's source and replaces just that item
    // with the bold marker, leaving known items as `Cite`s for Typst.

    fn check_paragraph(
        content: Vec<Inline>,
        files: &[(&str, &str)],
    ) -> (Pandoc, Vec<DiagnosticMessage>) {
        let rt = MemRuntime::new(files);
        let pandoc = Pandoc {
            meta: meta_map(vec![("bibliography", meta_string("refs.bib"))]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content,
                source_info: si(),
            })],
        };
        check_citation_keys(pandoc, Path::new("/mem"), &rt)
    }

    fn cite_ids(inlines: &[Inline]) -> Vec<Vec<String>> {
        inlines
            .iter()
            .filter_map(|i| match i {
                Inline::Cite(c) => Some(c.citations.iter().map(|c| c.id.clone()).collect()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn key_check_replaces_only_unknown_items_and_warns() {
        let (out, diagnostics) = check_paragraph(
            vec![cite_items(&[
                ("cited", "", "", None),
                ("missing2020", "", "", Some(key_span(20))),
            ])],
            &[("/mem/refs.bib", SCOPE_BIB)],
        );
        let para = first_paragraph(&out);
        assert_eq!(cite_ids(para), vec![vec!["cited".to_string()]], "{para:?}");
        assert!(has_strong(para, "missing2020?"), "{para:?}");
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_missing_key_warning(&diagnostics[0], "missing2020", &key_span(20));
    }

    #[test]
    fn key_check_replaces_a_wholly_unknown_cite() {
        let (out, diagnostics) = check_paragraph(
            vec![cite_items(&[("missing2020", "", "", Some(key_span(5)))])],
            &[("/mem/refs.bib", SCOPE_BIB)],
        );
        let para = first_paragraph(&out);
        assert!(cite_ids(para).is_empty(), "{para:?}");
        assert!(has_strong(para, "missing2020?"), "{para:?}");
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    }

    #[test]
    fn key_check_separates_markers_like_citation_items() {
        let (out, diagnostics) = check_paragraph(
            vec![cite_items(&[
                ("cited", "", "", None),
                ("missing2020", "", "", None),
                ("alsomissing", "", "", None),
            ])],
            &[("/mem/refs.bib", SCOPE_BIB)],
        );
        let para = first_paragraph(&out);
        assert_eq!(cite_ids(para), vec![vec!["cited".to_string()]], "{para:?}");
        // The `Cite` keeps no text of its own; Typst renders it.
        assert_eq!(inlines_to_text(para), " missing2020?; alsomissing?");
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    }

    #[test]
    fn key_check_leaves_the_document_alone_when_a_bibliography_cannot_be_read() {
        // Typst reads formats Q2 doesn't (Hayagriva YAML), and reports its
        // own read errors; the check must not guess.
        let (out, diagnostics) = check_paragraph(
            vec![cite_items(&[("missing2020", "", "", Some(key_span(5)))])],
            &[],
        );
        assert_eq!(
            cite_ids(first_paragraph(&out)),
            vec![vec!["missing2020".to_string()]]
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }

    // Typst reads a `.yml`/`.yaml` bibliography as Hayagriva (entries keyed
    // by id), not CSL YAML, so the check reads it that way too
    // (bd-lr7ehdp9: CSL YAML support must not turn Hayagriva keys into
    // unknown-key markers).
    const HAYAGRIVA_YML: &str = "harry:\n  type: Book\n  title: Harry Potter\n";

    fn check_with_bibliography(
        bibliography: &str,
        content: Vec<Inline>,
        files: &[(&str, &str)],
    ) -> (Pandoc, Vec<DiagnosticMessage>) {
        let rt = MemRuntime::new(files);
        let pandoc = Pandoc {
            meta: meta_map(vec![("bibliography", meta_string(bibliography))]),
            blocks: vec![Block::Paragraph(crate::pandoc::Paragraph {
                content,
                source_info: si(),
            })],
        };
        check_citation_keys(pandoc, Path::new("/mem"), &rt)
    }

    #[test]
    fn key_check_reads_hayagriva_yaml_keys() {
        let (out, diagnostics) = check_with_bibliography(
            "refs.yml",
            vec![cite_items(&[("harry", "", "", None)])],
            &[("/mem/refs.yml", HAYAGRIVA_YML)],
        );
        assert_eq!(
            cite_ids(first_paragraph(&out)),
            vec![vec!["harry".to_string()]]
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");

        let (_, diagnostics) = check_with_bibliography(
            "refs.yml",
            vec![cite_items(&[("missing2020", "", "", None)])],
            &[("/mem/refs.yml", HAYAGRIVA_YML)],
        );
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    }

    #[test]
    fn key_check_leaves_csl_yaml_to_typst() {
        // Typst cannot read CSL YAML and reports that itself.
        let (out, diagnostics) = check_with_bibliography(
            "refs.yaml",
            vec![cite_items(&[("missing2020", "", "", None)])],
            &[("/mem/refs.yaml", "references:\n- id: a\n  type: book\n")],
        );
        assert_eq!(
            cite_ids(first_paragraph(&out)),
            vec![vec!["missing2020".to_string()]]
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }
    /// English locator terms, as `locator_terms` builds them.
    fn english_terms() -> Vec<(String, &'static str)> {
        let mut terms: Vec<(String, &'static str)> = [
            ("page", "page"),
            ("pages", "page"),
            ("p.", "page"),
            ("pp.", "page"),
            ("chapter", "chapter"),
            ("chap.", "chapter"),
            ("chaps.", "chapter"),
            ("sec.", "section"),
            ("§", "section"),
            ("vol.", "volume"),
        ]
        .into_iter()
        .map(|(t, l)| (t.to_string(), l))
        .collect();
        terms.sort_by_key(|t| std::cmp::Reverse(t.0.chars().count()));
        terms
    }

    fn locator(suffix: &str) -> Option<(&'static str, String, String)> {
        parse_locator(suffix, &english_terms())
    }

    #[test]
    fn parse_locator_reads_a_term_and_its_numbers() {
        let got = |label: &'static str, loc: &str, rest: &str| {
            Some((label, loc.to_string(), rest.to_string()))
        };
        assert_eq!(locator(", p. 33"), got("page", "33", ""));
        assert_eq!(locator(", pp. 97-99"), got("page", "97-99", ""));
        assert_eq!(locator(" p. 7"), got("page", "7", ""));
        assert_eq!(locator(", P. 7"), got("page", "7", ""));
        assert_eq!(locator(", chap. 2"), got("chapter", "2", ""));
        assert_eq!(locator(", sec. 3.1"), got("section", "3.1", ""));
        assert_eq!(locator(", §3"), got("section", "3", ""));
        assert_eq!(locator(", pp. iv-vi"), got("page", "iv-vi", ""));
        assert_eq!(
            locator(", pp. 33, 35-37, and nowhere else"),
            got("page", "33, 35-37", ", and nowhere else")
        );
        assert_eq!(locator(", vol. 2, p. 5"), got("volume", "2", ", p. 5"));
    }

    #[test]
    fn parse_locator_reads_a_bare_number_as_a_page() {
        let got = |loc: &str, rest: &str| Some(("page", loc.to_string(), rest.to_string()));
        assert_eq!(locator(", 33"), got("33", ""));
        assert_eq!(locator(", 33 more"), got("33", " more"));
        assert_eq!(locator(", 3rd ed."), got("3rd", " ed."));
        assert_eq!(locator(", 33ff."), got("33ff", "."));
    }

    #[test]
    fn parse_locator_reads_a_braced_locator() {
        // Cases and expected splits checked against Pandoc 3.13 citeproc.
        let got = |label: &'static str, loc: &str, rest: &str| {
            Some((label, loc.to_string(), rest.to_string()))
        };
        assert_eq!(locator(", {pp. iv, vi}"), got("page", "iv, vi", ""));
        assert_eq!(
            locator(", {a dubious locator}"),
            got("page", "a dubious locator", "")
        );
        assert_eq!(locator(", {chap. xii}"), got("chapter", "xii", ""));
        assert_eq!(locator(", {Chap. 3}"), got("chapter", "3", ""));
        assert_eq!(locator(", {chap.xii}"), got("chapter", "xii", ""));
        assert_eq!(locator(", {§ 3}"), got("section", "3", ""));
        assert_eq!(locator(", {xii}"), got("page", "xii", ""));
        assert_eq!(locator(",{iv}"), got("page", "iv", ""));
        assert_eq!(locator(" {iv}"), got("page", "iv", ""));
        assert_eq!(locator(", {  p. 3 }"), got("page", "3", ""));
        // A word term needs a break after it, even in braces.
        assert_eq!(locator(", {pagexii}"), got("page", "pagexii", ""));
        assert_eq!(locator(", {p 3}"), got("page", "p 3", ""));
        // Braces and brackets nest; the text after the closing brace is
        // the suffix.
        assert_eq!(locator(", {nested {x} y}"), got("page", "nested {x} y", ""));
        assert_eq!(locator(", {[x]}"), got("page", "[x]", ""));
        assert_eq!(
            locator(", {pp. iv, vi} and more"),
            got("page", "iv, vi", " and more")
        );
        assert_eq!(
            locator(", {p. 3}, emphasis added"),
            got("page", "3", ", emphasis added")
        );
        // Empty locators: `split_locators` drops them.
        assert_eq!(locator(", {}"), got("page", "", ""));
        assert_eq!(locator(", {pp.}"), got("page", "", ""));
    }

    #[test]
    fn parse_locator_leaves_unopened_or_unclosed_braces_alone() {
        // Braces count only right after the comma.
        assert_eq!(locator(", p. {iv, vi}"), None);
        assert_eq!(locator(", see {iv}"), None);
        assert_eq!(locator(", {iv"), None);
    }

    #[test]
    fn parse_locator_leaves_other_suffixes_alone() {
        assert_eq!(locator(", emphasis added"), None);
        assert_eq!(locator(", passim"), None);
        // A roman numeral with no term is not a locator, as in Pandoc.
        assert_eq!(locator(", xii"), None);
        assert_eq!(locator(" see also"), None);
        assert_eq!(locator(""), None);
    }
}
